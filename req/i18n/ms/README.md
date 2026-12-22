# hio_req

Klien HTTP tempatan bebenang bagi hio.

Ia menyusun URL dan kolam sambungan, pemesejan HTTP/1.1, pelbagai aliran HTTP/2, HPACK, DNS, TLS serta JSON pada lapisan yang sama, tetapi setiap komponen berdiri sendiri: setiap sambungan hanya dimiliki oleh satu teras, keadaan diuruskan oleh `Rc`, `RefCell`, `Cell`, dan laluan panas tiada kunci serta operasi atomik.

Lapisan atas boleh menulis `get`, `post` dan `.await` seperti klien biasa, manakala lapisan bawah masih mengguna semula kolam sambungan satu teras dan sambungan pelbagai aliran; middleware digabungkan menggunakan `AsyncFn` Rust 2024, keseluruhan rantai disatukan secara monomorfik pada masa kompila, tiada `Box<dyn ...>` dijana.

## Penilaian prestasi

${ ./bench.md }

## Ciri-ciri Inti

- Satu teras tanpa kunci: kolam sambungan, jadual aliran dan tetingkap trafik dipemodelkan mengikut pemilikan kaitan, tidak dikongsi merentas teras.
- Pemakaian semula sambungan: sambungan santai HTTP/1.1 dikutip mengikut laman dan automatik dikembalikan ke kolam selepas respons `keep-alive` dikosongkan; sambungan HTTP/2 kekal dan digunakan semula mengikut laman.
- Perundingan protokol automatik: TLS menyediakan `h2` dan `http/1.1` mengikut `AlpnPolicy`, selepas pertukaran kunci protokol dipilih berdasarkan `alpn_protocol` sama ada pelbagai aliran atau sambungan pemesejan; teks biasa boleh terus menggunakan pengetahuan prasebelum HTTP/2.
- Muat naik tanpa salinan: `.body_file(file, offset, len)` menggunakan `send_file` pada sambungan teks biasa atau yang dicampakkan ke teras; pada TLS pengguna, ia secara automatik berpatah balik ke baca/tulis terenkripsi, tidak sekali pun melangkau pelindung rekod.
- Penerimaan tanpa salinan: `chunk_managed` HTTP/2 terus mengembalikan blok berbingkai berkolam; HTTP/1.1 menyalin satu salinan dari tetingkap baca sambungan lalu terus memulangkannya.
- Middleware monomorfik: `AsyncFn`, `Next`, `pipe` dan `Middleware` membentuk saluran tanpa kotak; percubaan semula, tamat masa dan pengepal pengesahan semuanya diinline pada masa kompila.
- Pertahanan pemesejan ketat: risiko penyamaran permintaan seperti `Content-Length` yang konflik, `Transfer-Encoding` dan `Content-Length` sedia serentak, serta lipatan obs semuanya ditolak.
- JSON pilihan: `sonic-rs` hanya dimasukkan apabila ciri `json` diaktifkan; pembinaan lalai tiada sebarang kebergantungan JSON.
- Rundingan kandungan lalai dan nyahmampatan penstriman: apabila pemanggil tidak menyatakan `accept-encoding` secara eksplisit dan tidak menggunakan `Range`/`HEAD`, penghantaran `zstd, br, gzip` dibuat secara automatik; badan respons dinyahkod secara berperingkat dalam `chunk_managed`, `into_buf` dan `json`; `auto_decompress(false)` mengekalkan bait mampat asal, dan kegagalan nyahmampatan akan merosakkan sambungan tanpa mengembalikannya ke kolam. Ciri `compress` diaktifkan secara lalai.

## Penggunaan dan antara muka

Contoh berikut sepadan dengan `examples/req_basic.rs`, memulakan pelayan simpan hidup pada backend simulasi deterministik, dan memperagakan berturutan middleware percubaan semula, middleware pengepal pengesahan, `get`/`post` berlokaliti kaitan serta `into_buf`.

```rust
//! Demo HTTP/1.1 yang dijalankan di atas backend simulasi deterministik.
//!
//! Program memulakan pelayan simpan hidup dalam proses terlebih dahulu, sengaja memotong respons pertama agar middleware percubaan semula mempunyai tugas,
//! kemudian menghantar permintaan masing-masing melalui klien berjenis dan fungsi mudah guna berlokaliti kaitan.
//! Tiada soket sebenar disentuh sepanjang proses, jadi ia boleh selesai serta-merta di mana-mana platform.

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// Bilangan maksimum bait yang dibaca pelayan demo pada satu kali bacaan.
const READ_CHUNK: usize = 4096;

/// Badan respons yang dikembalikan pelayan selepas sambungan normal.
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // Permintaan pertama menemui respons terpotong; middleware percubaan semula membuka sambungan baharu dan berjaya.
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // Middleware pengepal menyuntik satu medan ke dalam permintaan biasa.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Laluan mudah guna menggunakan klien lalai berlokaliti kaitan.
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // Pembina middleware hanyalah nilai biasa; baris ini hanya memperagakan pembina nilai bantu pengepal tanpa memegang klien.
    let _mid = header_mid("x-example", "value");
  });
}

/// Terus membaca lebih banyak bait ke dalam `buf`, kembalikan `false` apabila input habis.
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// Baca satu pengepal permintaan dan kembalikan panjangnya.
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// Layan permintaan simpan hidup; respons pertama sengaja dipotong.
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## Kawalan ciri

Lalai tiada kebergantungan pilihan diaktifkan.

- `json`: mengaktifkan penyandian/pemecodan `sonic-rs`, menambah `.json_body()`, `Response::json()` serta `DefaultResponse::json()`.
- `tls`: Mengaktifkan `hio_tls`, `rustls` dan `webpki-roots`, serta menambah HTTPS, sijil akar Mozilla terbina dalam, rundingan ALPN, `ClientBuilder::with_tls_cfg` dan `with_root_cert`.

kTLS tidak mempunyai ciri `hio_req` yang berasingan: ia ditentukan oleh `hio_tls/ktls` dalam graf kebergantungan. `Client::ktls_conn_cnt()` dan `user_tls_size()` melaporkan keadaan pembebanan sambungan lengang.

Nyalakan mengikut keperluan di bahagian kebergantungan `Cargo.toml`, misalnya mengaktifkan JSON dan TLS serentak: `features = ["json", "tls"]`.

## Klien

`ClientBuilder::new(driver)` menerima satu pemacu, selepas pembinaan menghasilkan `Client` yang boleh diklon; pengklonan hanya meningkatkan kiraan rujukan sekali, semua pemegang perkongsi kolam sambungan, peresol dan konfigurasi TLS.

Jam bagi `Client<D, C = SystemClock>` dan `ClientBuilder<D, C = SystemClock>` ialah parameter generik, dan jam sistem digunakan secara lalai.

Konfigurasi biasa:

- `with_timeout(Duration)`: tempoh lalai untuk keseluruhan permintaan, `.timeout()` boleh menimpa mengikut permintaan.
- `with_read_timeout(Duration)`: Had masa lengang bagi setiap bacaan, secara lalai `None`; ia mengatasi sambungan TLS, pengepala respons dan penerimaan berketul badan respons. Pemasa diset semula secara automatik setiap kali data diterima, sambungan mati senyap HTTP/2 ditutup dan disingkirkan secara automatik, manakala `.read_timeout()` boleh mengatasinya mengikut permintaan.
- `with_pool_cfg(PoolCfg)`: had sambungan santai setiap laman dan jumlah keseluruhan, serta tempoh hidup santai.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` atau `H2PriorKnowledge`.
- `with_max_redirect(u32)`: lalai 5; tetapkan 0 untuk tidak mengikut alih.
- `with_resolver(Resolver)`: Menggantikan penyelesai DNS lalai (secara lalai memuatkan konfigurasi DNS sistem melalui `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Menggantikan jam yang digunakan untuk cap masa lengang dan menukar parameter jam pembina kepada `C2`; dalam ujian, pemacu simulasi yang dihantar akan menentukan jam tersebut.
- `with_tls_cfg(ClientConfig)`: Menggunakan konfigurasi rustls lengkap yang dibina oleh pemanggil (menggantikan sijil akar terbina dalam); semasa pembinaan, `alpn_protocols` masih akan diatasi dan pengekstrakan kunci trafik akan diaktifkan.
- `with_root_cert(der)`: Menambah satu sauh kepercayaan DER di atas sijil akar Mozilla terbina dalam (`webpki-roots`).

Sijil akar Mozilla terbina dalam (`webpki-roots`) diaktifkan secara lalai, jadi permintaan terus ke tapak HTTPS biasa tidak memerlukan konfigurasi tambahan. Jika sijil tandatangan sendiri atau CA swasta diperlukan, panggil `.with_root_cert(der)` untuk menambah sauh kepercayaan, atau gunakan `.with_tls_cfg(cfg)` untuk menyesuaikan konfigurasi sepenuhnya.

```rust
// Akses HTTPS awam terus menggunakan sijil akar terbina dalam; untuk CA swasta, panggil .with_root_cert(der) untuk menambah sauh kepercayaan
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

`Client` menyediakan `get`, `post`, `put`, `delete`, `head`, `patch`, `options` dan `request(method, url)`. Kaedah `RequestBuilder<'a, D, C>` semuanya boleh dirantai, manakala URL dan medan menggunakan `Cow` untuk meminjam input pemanggil:

- `header(name, value)`: Menambah medan; nama ditukar kepada huruf kecil secara seragam. Nama dan nilai boleh meminjam `&str`, dan jika terdapat tidak lebih daripada 8 medan, ia disimpan secara dalam talian.
- `body_buf(impl IoBuf)`: menyalin awan yang boleh dilihat sebagai badan memori.
- `body_local(LocalBuf)`: terus menyerahkan badan memori, tiada salinan.
- `body_file(file, offset, len)`: menggunakan selang fail sebagai badan permintaan.
- `timeout(Duration)`: menimpa tempoh permintaan ini.
- `read_timeout(Duration)`: Mengatasi had masa lengang bacaan bagi permintaan ini.
- `json_body(&T)`: menterjemahkan ke badan JSON dan menetapkan jenis kandungan.
- `send()`: menghantar melalui saluran lalai.
- `send_with(mid)`: melapisi satu lapisan middleware tambahan di luar `Client::execute`.
- `into_request()`: hanya menguraikan URL dan mengembalikan `Request`, memudahkan percampuran perkhidmatan khusus.

`Response` pendedahan:

- `status()`: `StatusCode`, yang boleh dibaca melalui `as_u16()` dan `reason()`, serta ditentukan kategorinya menggunakan `is_success()` / `is_bodyless()`.
- `header(name)`: mencari medan pertama mengikut nama, tidak peka huruf besar/kecil.
- `header_li()`: Mengembalikan lelaran tanpa peruntukan yang menelusuri semua medan mengikut urutan baris.
- `chunk_managed()`: mengembalikan kepingan `LocalBuf` seterusnya, mengembalikan `None` apabila habis.
- `into_buf()`: Mengumpulkan baki badan respons ke dalam satu `LocalBuf`. Secara lalai, klien yang menerima respons sudah memegang keseluruhan badan respons, jadi `into_buf()`nya mengembalikan penimbal secara segerak tanpa lagi dibalut dengan `Result`.
- `json::<T>()`: memecodkan baki badan respons sebagai JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Membaca atau melaraskan secara dinamik had masa lengang bagi penerimaan badan respons yang berikutnya.

Jenis badan permintaan, kaedah, kod status dan pasangan pengepala masing-masing ialah `Body`, `Method`, `StatusCode` dan `HeaderPair`. `Method` dan `StatusCode` berasal daripada `hio_http_base::vocab` dan dikongsi dengan bahagian pelayan. Kaedah lanjutan menggunakan `custom_method(name)` untuk disemak mengikut sintaks token RFC 9110, lalu mengembalikan varian kaedah dan token asal; `method(name)` pada pembina pula menggantikan kaedah secara terus.

## Middleware

Middleware berasaskan `AsyncFn`: perkhidmatan ialah sebarang `AsyncFn(Request) -> Result<Response>`, middleware ialah `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` menggabungkan kedua-duanya, `Middleware` terus membungkus hasil gabungan, keseluruhan rantai tiada pengagihan dinamik.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware yang perlu menyimpan konfigurasi dilaksanakan melalui `Mid`: kaedah `run`-nya menjadikan perkhidmatan dalaman sebagai parameter generik, jadi fungsi bantu tidak perlu menamakan jenis perkhidmatan khusus, kekal sepenuhnya monomorfik.

- `retry_mid(RetryCfg)`: Hanya mengulang semula kaedah berkuasa; secara lalai ia mengulang semula sebanyak dua kali. `RetryCfg` menyokong `with_max_retry`, `with_delay` dan `with_backoff`, dengan pemeriksaan terbina dalam yang meliputi `UnexpectedEof`, penetapan semula sambungan, paip terputus dan tamat masa. Permintaan yang badan responsnya tidak boleh dimainkan semula (seperti fail yang sedang dibuka) tidak akan diulang semula.
- `timeout_mid(Duration)`: tempoh untuk satu percubaan, tamat masa mengembalikan `ReqError::Timeout`.
- `header_mid(name, value)`: disuntik apabila medan tersebut tiada.
- `bearer_auth_mid(token)`: menyuntik `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` menyambung middleware `AsyncFn` asal, `Middleware::with_mid` menyambung pembina `Mid`, kedua-duanya boleh digabungkan secara berantai bergiliran.

## Klien Lalai Berlokaliti Kaitan

`install_default_client(client)` memasang klien khusus ke kaitan semasa, `clear_default_client()` menghapusnya. Selepas itu, fungsi bebas boleh dipanggil terus tanpa perlu memegang klien secara eksplisit:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Fungsi bebas termasuk `get`, `post`, `put`, `delete`, `head`, `patch`, `options` dan `request(method, url)`, yang mengembalikan `DefaultRequestBuilder` dan menghasilkan `DefaultResponse` selepas dihantar. Slot lalai menggunakan `thread_local! { LazyCell<RefCell<Option<...>>> }` untuk menyimpan data, dan tiada peruntukan dibuat apabila tidak digunakan.

Laluan mudah guna ini perlu menghapus jenis pemacu khusus, jadi setiap panggilan mengotak-kotakkan satu future lokal; `Client` berjenis dan keseluruhan saluran middleware kekal tanpa kotak. Hantaran tanpa klien dipasang mengembalikan `ReqError::NoDefaultClient`.

## Pemakaian Semula Sambungan dan Perundingan Protokol

Sambungan HTTP/1.1 disimpan dalam `ConnPool` mengikut tapak. Apabila badan respons telah dikosongkan sepenuhnya dan `keep-alive` masih sah, tempaan akan dikembalikan ke kolam menggunakan `mark_reusable`. Jika pengepala permintaan mengandungi `Connection: close`, sambungan tidak akan dikembalikan ke kolam walaupun respons menyatakan sambungan berterusan; ia akan dibuang lebih awal. Sambungan yang mengalami ralat protokol atau tamat masa akan ditutup terus. Cangkuk pemulihan 1 Hz pada pelaksana akan membersihkan sambungan lengang yang telah luput. `Client::idle_conn_cnt()` dan `idle_site_cnt()` boleh digunakan untuk memerhatikan keadaan kolam; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` dan `driver` ialah titik pemerhatian yang lain.

Sambungan HTTP/2 disimpan mengikut tapak dalam pemetaan satu teras, dan pelbagai permintaan pada sambungan yang sama masing-masing memegang `H2Stream` yang berasingan. Apabila sambungan menerima `GOAWAY`, gagal dalam penghantaran, atau ditutup, carian seterusnya akan mengalih keluar sambungan tersebut dan mencipta sambungan baharu mengikut keperluan; pemetaan ini mempunyai had maksimum bagi setiap tapak, dan apabila had tersebut dilampaui, sambungan yang tidak tersedia akan disingkirkan terlebih dahulu. Bilangan aliran serentak dikira mengikut aliran yang didaftarkan dalam RFC 9113 §5.1.2: aliran yang telah menghantar `END_STREAM` dari pihak tempatan masih dikira sebagai separuh tertutup (half-closed) dan menggunakan slot pihak lawan sehingga arah respons juga tamat. Respons perantaraan `1xx` dibuang dan tidak dikira dalam had serentak; `1xx` yang membawa `END_STREAM` serta `1xx` yang melebihi 8 akan menyebabkan penetapan semula akibat ralat aliran; `te` hanya diteruskan apabila nilainya `trailers`, manakala medan lain yang berkaitan dengan sambungan tidak dihantar. `DATA` yang lewat pada aliran yang telah ditutup masih dikira dalam tetingkap sambungan, dan kuotanya dikembalikan secara berkelompok mengikut separuh tetingkap seperti laluan penerimaan biasa, tanpa meningkatkan `WINDOW_UPDATE` bagi setiap bingkai.

Semasa memilih protokol:

- Teks biasa dengan `H2PriorKnowledge`: terus memecahkan `TcpStream`, menghantar pengetahuan prasebelum HTTP/2.
- Teks biasa dengan strategi lain: gunakan HTTP/1.1.
- TLS: selepas jabat tangan, baca ALPN; jika `h2` berjaya dirundingkan, pisahkan aliran TLS dan masuk ke HTTP/2; jika `H2PriorKnowledge` tidak berjaya merundingkan `h2`, kembalikan ralat protokol secara terus, manakala strategi lain akan beralih kepada HTTP/1.1.

Apabila hos URL ialah litaral IPv4 atau IPv6, sambung terus tanpa pertanyaan DNS; hos lain diproses mengikut Happy Eyeballs v2 RFC 8305: pertanya AAAA dan A secara selari, gandingkan mengikut keluarga, mulakan sambungan seterusnya setiap 250 milisaat, yang pertama berjaya menang dan baki percubaan dibatalkan. Kegagalan atau kekosongan satu keluarga tidak akan melewatkan keluarga lain.

Alih lalai maksimum 5 lompatan, menyokong 301, 302, 303, 307, 308. Permintaan bukan idempoten untuk 303 dan 301/302 ditukar ke `GET` dan badan permintaan dibuang, pada masa yang sama medan yang menerangkan badan tersebut dipadam; 307/308 mengekalkan kaedah dan badan yang boleh dimain semula, jika tidak boleh dimain semula, respons dikembalikan apa adanya. `Location` relatif digabungkan mengikut RFC 3986, rujukan fragment `#fragment` mengekalkan laluan dan jujukan carian semasa, lompatan merentas sumber membuang medan `authorization`, `cookie`, `proxy-authorization` dan `host` lama. Apabila lompatan habis, kembalikan `ReqError::TooManyRedirect`; tetapkan `with_max_redirect` kepada 0 untuk tidak mengikut, terus kembalikan respons `3xx`.

## Susun Atur Fail

- `src/client/`: Klien, pembina, permintaan dan respons, klien lalai serta pengagihan protokol. Dikongsi mengikut tanggungjawab kepada `mod.rs` (teras klien dan pengagihan protokol), `builder.rs` (polisi klien dan konfigurasi TLS), `h2_pool.rs` (jadual sambungan multiplexer dan pembersihan lapang), `request.rs` (model permintaan dan pembina), `response.rs` (kepala respons dan badan respons beralir), `conn.rs` (penghantaran dan sewaan sambungan), `redirect.rs` (ulangi pengalihan), `default.rs` (klien lalai tempatan per benang).
- `src/mid.rs`: middleware `AsyncFn`, `Next`, `pipe`, `Middleware` serta percubaan semula, tamat masa, penyuntikan pengepal.
- `src/auth.rs`: penguraian URL dan otoriti 24 bait selari.
- `src/pool/`: Kolam sambungan lapang yang dikawal mengikut tapak dan jumlah keseluruhan, serta hook pengambilan semula, dibahagikan kepada `mod.rs` (polisi), `inner.rs` (jadual tapak dan timbunan LRU), `lease.rs` (pemegang kolam dan sewaan), `reclaim.rs` (hook pengambilan semula).
- `src/h1/`: Paparan kepala HTTP/1.1, bacaan berpotong dan pengkodan permintaan, dibahagikan kepada `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; tata bahasa umum dan tetingkap bacaan berasal dari `hio_http1`, `scan.rs` hanya mengekalkan pembungkusan nipis yang dikhususkan untuk HTTP/1.1.
- `src/h2/`: Multiplexer klien HTTP/2, kawalan aliran dua hala, mesin keadaan aliran dan pintu masuk sambungan, dibahagikan kepada `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; pengkodan-pemecahan bingkai serta pemalar berasal dari `hio_h2::frame`.
- `src/error.rs`: `ReqError` terseragam, ralat kebergantungan diteruskan secara lutsinar.
- `tests/client.rs`: kes hujung-ke-hujung HTTP/1.1, HTTP/2, muat naik fail, alih, JSON, middleware, klien lalai serta TLS.
- `tests/read_timeout.rs`: Kes uji masa tamat bacaan lapang, reset aliran perlahan, pemotongan badan besar, pewarisan pengalihan, dan pengusiran sambungan zombie dalam multiplexer HTTP/2.
- `tests/h1.rs`: Kes uji pengimbasan dan penguraian kepala mesej HTTP/1.1.
- `tests/h2.rs`: kes regresi penyandian/pemecodan HPACK, mesin keadaan bingkai, kawalan trafik, pembatalan serta pembangungan.
- `tests/pool.rs`: Kes uji sewaan kolam sambungan, had tapak, dan pengambilan semula.
- `tests/miri_mem.rs`: pembatalan, percubaan semula separuh paket, pembatalan seratus aliran, kitaran ke sifar serta audit ketumpatan seribu sambungan.

## Ujian

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Bahagian simulasi `tests/miri_mem.rs` dijalankan di bawah Tree Borrows dan semakan sumber ketat Miri; bahagian gelung sebenar membina seribu sambungan simpan hidup pada Linux dan macOS, memaparkan `ktls_cnt`, `user_tls_size`, `rss_delta_kb` dan `kb_per_conn`, serta mengesahkan bilangan penterang kembali ke permulaan. Apabila Linux mengaktifkan `ktls` dan teras telah memuatkan modul `tls`, `ktls_cnt` patut 1000, `user_tls_size` patut 0; jika tidak, berpatah balik ke TLS pengguna, setiap sambungan menempati kurang daripada 2 KB.

## Butiran Penilaian Prestasi

${ ./bench/detail.md }
