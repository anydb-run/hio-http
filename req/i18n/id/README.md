# hio_req

Klien HTTP thread-local milik hio.

Menyatukan URL, connection pool, pesan HTTP/1.1, multiplexing HTTP/2, HPACK, DNS, TLS, dan JSON di lapisan yang sama, tetapi setiap komponen berdiri sendiri: setiap koneksi hanya milik satu core, status dikelola oleh `Rc`, `RefCell`, dan `Cell`; jalur panas bebas lock dan operasi atomik.

Lapisan atas dapat menulis `get`, `post`, dan `.await` seperti klien umum; lapisan bawah tetap memakai connection pool single-core dan koneksi multiplex. Middleware dikomposisi dengan `AsyncFn` Rust 2024, seluruh rantai dimonomorfisasikan saat kompilasi tanpa menghasilkan `Box<dyn ...>`.

## Penilaian Kinerja

${ ./bench.md }

## Fitur Inti

- Single-core tanpa lock: connection pool, tabel stream, dan window flow dimodelkan berdasarkan kepemilikan thread, tidak dibagikan lintas core.
- Pemakaian ulang koneksi: koneksi idle HTTP/1.1 didaur ulang per situs, respons `keep-alive` otomatis dikembalikan ke pool setelah dikuras; koneksi HTTP/2 tetap dan dipakai ulang per situs.
- Negosiasi protokol otomatis: TLS menyediakan `h2` dan `http/1.1` sesuai `AlpnPolicy`, setelah handshake memilih koneksi multiplex atau pesan berdasarkan `alpn_protocol`; plaintext dapat langsung memakai prior knowledge HTTP/2.
- Unggahan zero-copy: `.body_file(file, offset, len)` memakai `send_file` pada koneksi plaintext atau kernel-offload; di TLS user-space otomatis mundur ke baca/tulis terenkripsi, tidak pernah melewati perlindungan record.
- Penerimaan zero-copy: `chunk_managed` HTTP/2 langsung mengembalikan blok frame ter-pool; HTTP/1.1 menyalin dari window baca koneksi lalu segera mengembalikan window.
- Middleware monomorfis: `AsyncFn`, `Next`, `pipe`, dan `Middleware` membentuk pipeline tanpa boxing; retry, timeout, dan header autentikasi semuanya di-inline saat kompilasi.
- Perlindungan pesan ketat: konflik `Content-Length`, keberadaan simultan `Transfer-Encoding` dan `Content-Length`, obs-fold, dan risiko request smuggling lainnya ditolak.
- JSON opsional: `sonic-rs` hanya dimasukkan saat fitur `json` diaktifkan; build default tidak punya dependensi JSON.
- Negosiasi konten default dan dekompresi streaming: jika pemanggil tidak secara eksplisit mendeklarasikan `accept-encoding` dan tidak menggunakan `Range`/`HEAD`, maka `zstd, br, gzip` dikirim secara otomatis; badan respons didekode secara inkremental di dalam `chunk_managed`, `into_buf`, dan `json`; `auto_decompress(false)` mempertahankan byte kompresi asli, dan kegagalan dekompresi akan merusak koneksi tanpa mengembalikannya ke pool. Fitur `compress` diaktifkan secara default.

## Penggunaan dan Antarmuka

Contoh berikut sesuai `examples/req_basic.rs`, memulai server keep-alive di atas backend simulasi deterministik, secara berurutan mendemonstrasikan middleware retry, middleware header autentikasi, `get`/`post` thread-local, dan `into_buf`.

```rust
//! Demo HTTP/1.1 yang berjalan di atas backend simulasi deterministik.
//!
//! Program memulai server keep-alive secara in-process terlebih dahulu, sengaja memotong respons pertama agar middleware retry punya pekerjaan,
//! kemudian mengirim permintaan melalui klien bertipe dan fungsi praktis thread-local secara terpisah.
//! Tidak menyentuh socket sungguhan sama sekali, sehingga dapat langsung selesai di platform mana pun.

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

/// Jumlah byte maksimum yang dibaca server demo dalam satu kali baca.
const READ_CHUNK: usize = 4096;

/// Body respons yang dikembalikan server setelah koneksi normal.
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

    // Permintaan pertama menemui respons terpotong, middleware retry membuka koneksi baru lalu berhasil.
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

    // Middleware header menyisipkan satu field ke permintaan biasa.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Jalur praktis menggunakan klien default thread-local.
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

    // Konstruktor middleware hanyalah nilai biasa; baris ini hanya mendemonstrasikan pembuatan nilai bantu header tanpa memegang klien.
    let _mid = header_mid("x-example", "value");
  });
}

/// Membaca byte lebih lanjut dan menulis ke `buf`, mengembalikan `false` saat input berakhir.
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

/// Membaca satu header permintaan dan mengembalikan panjangnya.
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

/// Melayani permintaan keep-alive; respons pertama sengaja dipotong.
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

## Gerbang Fitur

Tidak mengaktifkan dependensi opsional apa pun secara default.

- `json`: mengaktifkan encode/decode `sonic-rs`, menambah `.json_body()`, `Response::json()`, dan `DefaultResponse::json()`.
- `tls`: Mengaktifkan `hio_tls`, `rustls`, dan `webpki-roots`, serta menambahkan HTTPS, sertifikat root Mozilla bawaan, negosiasi ALPN, `ClientBuilder::with_tls_cfg`, dan `with_root_cert`.

kTLS tidak memiliki fitur `hio_req` yang terpisah: fitur ini ditentukan oleh `hio_tls/ktls` dalam graf dependensi. `Client::ktls_conn_cnt()` dan `user_tls_size()` melaporkan status offloading koneksi yang menganggur.

Nyalakan sesuai kebutuhan di dependensi `Cargo.toml`, misalnya mengaktifkan JSON dan TLS sekaligus: `features = ["json", "tls"]`.

## Klien

`ClientBuilder::new(driver)` menerima satu driver, setelah dibangun menghasilkan `Client` yang dapat diklon. Clone hanya menambah satu hitung referensi, semua handle berbagi connection pool, parser, dan konfigurasi TLS.

Jam pada `Client<D, C = SystemClock>` dan `ClientBuilder<D, C = SystemClock>` merupakan parameter generik, dengan jam sistem sebagai default.

Konfigurasi umum:

- `with_timeout(Duration)`: tenggat default untuk keseluruhan permintaan, `.timeout()` dapat menimpa per permintaan.
- `with_read_timeout(Duration)`: Batas waktu menganggur untuk satu kali pembacaan, default `None`; mencakup handshake TLS, penerimaan header respons, dan penerimaan body respons secara bertahap. Setiap kali data diterima, penghitung waktu diatur ulang secara otomatis. Koneksi mati yang tidak aktif pada HTTP/2 akan ditutup dan disingkirkan secara otomatis. `.read_timeout()` dapat menimpa pengaturan ini per permintaan.
- `with_pool_cfg(PoolCfg)`: batas koneksi idle per situs dan global, waktu hidup koneksi idle.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto`, atau `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; jika diatur 0, tidak mengikuti redirect.
- `with_resolver(Resolver)`: Mengganti resolver DNS default (defaultnya memuat konfigurasi DNS sistem melalui `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Mengganti jam yang digunakan untuk stempel waktu menganggur dan mengubah parameter jam pada builder menjadi `C2`; dalam pengujian deterministik, driver simulasi dapat diteruskan.
- `with_tls_cfg(ClientConfig)`: Menggunakan konfigurasi rustls lengkap yang dibuat oleh pemanggil (menggantikan sertifikat root bawaan); saat dibuat, `alpn_protocols` tetap akan ditimpa dan ekstraksi kunci lalu lintas akan diaktifkan.
- `with_root_cert(der)`: Menambahkan satu jangkar kepercayaan DER di atas sertifikat root Mozilla bawaan (`webpki-roots`).

Sertifikat root Mozilla bawaan (`webpki-roots`) diaktifkan secara default, sehingga permintaan langsung ke situs HTTPS umum tidak memerlukan konfigurasi tambahan. Jika memerlukan sertifikat self-signed atau CA privat, panggil `.with_root_cert(der)` untuk menambahkan jangkar kepercayaan, atau gunakan `.with_tls_cfg(cfg)` untuk menyesuaikan konfigurasi sepenuhnya.

```rust
// Gunakan sertifikat root bawaan untuk mengakses HTTPS publik; untuk CA privat, panggil .with_root_cert(der) untuk menambahkan jangkar kepercayaan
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

`Client` menyediakan `get`, `post`, `put`, `delete`, `head`, `patch`, `options`, dan `request(method, url)`. Semua metode pada `RequestBuilder<'a, D, C>` bersifat berantai. URL dan field menggunakan `Cow` untuk meminjam input dari pemanggil:

- `header(name, value)`: Menambahkan field; nama selalu diubah menjadi huruf kecil. Nama dan nilai dapat berupa `&str`. Jika jumlah field tidak lebih dari 8, field akan disimpan secara inline.
- `body_buf(impl IoBuf)`: menyalin prefix yang terlihat ke body memori.
- `body_local(LocalBuf)`: menyerahkan body memori langsung tanpa salinan lagi.
- `body_file(file, offset, len)`: memakai rentang file sebagai body permintaan.
- `timeout(Duration)`: menimpa tenggat permintaan ini.
- `read_timeout(Duration)`: Menimpa batas waktu menganggur untuk pembacaan pada permintaan ini.
- `json_body(&T)`: memserialisasi ke body JSON dan mengatur tipe konten.
- `send()`: mengirim melalui pipeline default.
- `send_with(mid)`: membungkus satu lapisan middleware di luar `Client::execute`.
- `into_request()`: hanya mem-parsing URL dan mengembalikan `Request`, memudahkan komposisi layanan kustom.

`Response` membuka:

- `status()`: Berupa `StatusCode`, yang dapat dibaca melalui `as_u16()` dan `reason()`, serta ditentukan kategorinya dengan `is_success()` / `is_bodyless()`.
- `header(name)`: mencari field pertama berdasarkan nama, tidak peka huruf besar/kecil.
- `header_li()`: Mengembalikan iterator tanpa alokasi yang menelusuri semua field sesuai urutan wire.
- `chunk_managed()`: mengembalikan potongan `LocalBuf` berikutnya, mengembalikan `None` saat berakhir.
- `into_buf()`: Mengumpulkan sisa body respons ke dalam satu `LocalBuf`. Secara default, respons klien sudah memegang seluruh body respons, sehingga `into_buf()`-nya mengembalikan buffer secara sinkron tanpa lagi dibungkus `Result`.
- `json::<T>()`: mendekode sisa body respons menjadi JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Membaca atau menyesuaikan secara dinamis batas waktu menganggur untuk penerimaan body respons berikutnya.

Tipe body permintaan, metode, kode status, dan pasangan header masing-masing adalah `Body`, `Method`, `StatusCode`, dan `HeaderPair`. `Method` dan `StatusCode` berasal dari `hio_http_base::vocab` dan digunakan bersama dengan sisi server. Metode kustom dibuat dengan `custom_method(name)` yang memvalidasi sesuai sintaks token RFC 9110, lalu mengembalikan varian metode dan token aslinya; `method(name)` pada builder langsung mengganti metode.

## Middleware

Middleware berbasis `AsyncFn`: service adalah `AsyncFn(Request) -> Result<Response>` arbitrer, middleware adalah `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` mengomposisi keduanya, `Middleware` membungkus hasil komposisi, seluruh rantai bebas dispatch dinamis.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware yang perlu menyimpan konfigurasi memakai `Mid`: metode `run`-nya memakai service internal sebagai parameter generik, sehingga fungsi bantu tidak perlu menamai tipe service spesifik, tetap sepenuhnya monomorfis.

- `retry_mid(RetryCfg)`: Hanya mencoba ulang metode yang bersifat idempoten; defaultnya mencoba ulang dua kali. `RetryCfg` mendukung `with_max_retry`, `with_delay`, dan `with_backoff`. Penentuan bawaan mencakup `UnexpectedEof`, reset koneksi, broken pipe, dan timeout. Permintaan dengan body respons yang tidak dapat diputar ulang (seperti file yang terbuka) tidak akan dicoba ulang.
- `timeout_mid(Duration)`: tenggat per percobaan; timeout mengembalikan `ReqError::Timeout`.
- `header_mid(name, value)`: disisipkan saat field tersebut tidak ada.
- `bearer_auth_mid(token)`: menyisipkan `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` menerima middleware `AsyncFn` mentah, `Middleware::with_mid` menerima konstruktor `Mid`, keduanya dapat dikombinasikan secara berantai selang-seling.

## Klien Default Thread-Local

`install_default_client(client)` memasang satu klien spesifik ke thread saat ini, `clear_default_client()` menghapusnya. Setelah itu dapat langsung memanggil fungsi bebas tanpa memegang klien secara eksplisit:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Fungsi bebas mencakup `get`, `post`, `put`, `delete`, `head`, `patch`, `options`, dan `request(method, url)`, yang mengembalikan `DefaultRequestBuilder` dan menghasilkan `DefaultResponse` setelah dikirim. Slot default disimpan menggunakan `thread_local! { LazyCell<RefCell<Option<...>>> }` dan tidak mengalokasikan memori jika tidak digunakan.

Jalur praktis ini perlu menghapus tipe driver spesifik, sehingga setiap panggilan mem-box satu future lokal; `Client` bertipe dan seluruh pipeline middleware tetap bebas boxing. Jika klien tidak terpasang, pengiriman mengembalikan `ReqError::NoDefaultClient`.

## Pemakaian Ulang Koneksi & Negosiasi Protokol

Koneksi HTTP/1.1 ditempatkan ke dalam `ConnPool` berdasarkan situs. Setelah body respons dikosongkan sepenuhnya dan `keep-alive` masih aktif, sewa koneksi dikembalikan ke pool dengan `mark_reusable`. Jika header permintaan menyertakan `Connection: close`, koneksi tidak akan dikembalikan ke pool meskipun respons menyatakan koneksi persisten; koneksi yang dibuang lebih awal, mengalami kesalahan protokol, atau timeout akan langsung ditutup. Hook pembersihan 1 Hz pada eksekutor akan membersihkan koneksi menganggur yang sudah kedaluwarsa. `Client::idle_conn_cnt()` dan `idle_site_cnt()` dapat digunakan untuk memantau status pool; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool`, dan `driver` merupakan titik pengamatan lainnya.

Koneksi HTTP/2 disimpan per situs dalam pemetaan single-core; beberapa permintaan pada koneksi yang sama masing-masing memiliki `H2Stream` independen. Setelah koneksi menerima `GOAWAY`, mengalami kegagalan transmisi, atau ditutup, pencarian berikutnya akan menghapusnya dan membuat koneksi baru sesuai kebutuhan; pemetaan memiliki batas jumlah situs, dan jika terlampaui, koneksi yang tidak tersedia didahulukan untuk eliminasi. Jumlah aliran konkuren dihitung berdasarkan aliran terdaftar sesuai RFC 9113 §5.1.2: aliran yang sudah mengirimkan `END_STREAM` dari sisi lokal masih dianggap half-closed dan menempati slot di sisi seberang hingga arah respons juga selesai. Respons perantara `1xx` dibuang dan tidak dihitung dalam batas konkurensi; `1xx` yang membawa `END_STREAM` serta lebih dari 8 respons `1xx` akan memicu reset karena kesalahan aliran; `te` hanya diteruskan jika nilainya `trailers`, sedangkan bidang lain yang terkait koneksi tidak dikirimkan. `DATA` yang datang terlambat pada aliran yang sudah ditutup tetap dihitung dalam jendela koneksi, dan kuotanya dikembalikan secara berkelompok sesuai setengah jendela, sama seperti jalur penerimaan normal, tanpa memperbesar `WINDOW_UPDATE` per frame.

Pemilihan protokol:

- Plaintext plus `H2PriorKnowledge`: langsung memecah `TcpStream`, mengirim prior knowledge HTTP/2.
- Plaintext plus kebijakan lain: memakai HTTP/1.1.
- TLS: setelah handshake, baca ALPN; jika `h2` berhasil dinegosiasikan, pisah aliran TLS dan masuk ke HTTP/2. Jika `H2PriorKnowledge` tidak berhasil menegosiasikan `h2`, langsung kembalikan kesalahan protokol; kebijakan lain akan mundur ke HTTP/1.1.

Jika host URL adalah literal IPv4 atau IPv6, langsung koneksi tanpa query DNS; host lain ditangani sesuai Happy Eyeballs v2 RFC 8305: query AAAA dan A paralel, diinterleave per family, setiap 250 ms memulai koneksi berikutnya, yang pertama berhasil menang dan membatalkan sisa percobaan. Kegagalan atau kosong pada satu family tidak menahan family lainnya.

Redirect default maksimum 5 lompatan, mendukung 301, 302, 303, 307, 308. 303 dan permintaan non-idempoten 301/302 dikonversi ke `GET` dan membuang body permintaan, sekaligus menghapus field yang mendeskripsikan body tersebut; 307/308 mempertahankan metode dan body yang dapat di-replay, jika tidak bisa di-replay, respons dikembalikan apa adanya. `Location` relatif digabungkan sesuai RFC 3986, referensi fragment saja seperti `#fragment` mempertahankan path dan query saat ini, lompatan lintas sumber menghapus field `authorization`, `cookie`, `proxy-authorization`, dan `host` lama. Saat lompatan habis, mengembalikan `ReqError::TooManyRedirect`; dengan mengatur `with_max_redirect` ke 0, tidak mengikuti, langsung mengembalikan respons `3xx`.

## Tata letak berkas

- `src/client/`: klien, builder, permintaan dan respons, klien default, serta penyalur protokol. Dipecah berdasarkan tanggung jawab menjadi `mod.rs` (inti klien dan penyalur protokol), `builder.rs` (strategi klien dan konfigurasi TLS), `h2_pool.rs` (tabel koneksi multipleks dan pembersihan koneksi menganggur), `request.rs` (model permintaan dan builder), `response.rs` (header respons dan badan respons streaming), `conn.rs` (transmisi dan sewa koneksi), `redirect.rs` (pengulangan pengalihan), dan `default.rs` (klien default lokal-thread).
- `src/mid.rs`: middleware `AsyncFn`, `Next`, `pipe`, `Middleware`, dan retry, timeout, injeksi header.
- `src/auth.rs`: parsing URL dan authority inline 24 byte.
- `src/pool/`: kumpulan koneksi menganggur dan hook pemulihan yang dikontrol per situs maupun secara total, terdiri dari `mod.rs` (strategi), `inner.rs` (tabel situs dan heap LRU), `lease.rs` (handle kumpulan dan sewa), serta `reclaim.rs` (hook pemulihan).
- `src/h1/`: tampilan header HTTP/1.1, pembacaan chunked, dan pengodean permintaan, terdiri dari `scan.rs`, `head.rs`, `conn.rs`, dan `encode.rs`; tata bahasa umum dan jendela pembacaan berasal dari `hio_http1`, sedangkan `scan.rs` hanya mempertahankan enkapsulasi tipis yang dikhususkan untuk HTTP/1.1.
- `src/h2/`: multipleks klien HTTP/2, kontrol aliran dua arah, mesin status aliran, dan antarmuka koneksi, terdiri dari `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, dan `stream.rs`; pengodean-dekode frame dan konstanta berasal dari `hio_h2::frame`.
- `src/error.rs`: `ReqError` terpadu, error dependensi diteruskan transparan.
- `tests/client.rs`: kasus end-to-end HTTP/1.1, HTTP/2, unggah file, redirect, JSON, middleware, klien default, dan TLS.
- `tests/read_timeout.rs`: kasus uji untuk timeout menganggur saat membaca, reset aliran lambat, pemotongan badan besar, pewarisan pengalihan, dan penyingkiran koneksi zombi multipleks HTTP/2.
- `tests/h1.rs`: kasus uji pemindaian pesan dan penguraian header HTTP/1.1.
- `tests/h2.rs`: kasus regresi encode/decode HPACK, state machine frame, kontrol flow, pembatalan, dan wake.
- `tests/pool.rs`: kasus uji sewa kumpulan koneksi, batas per situs, dan pemulihan.
- `tests/miri_mem.rs`: audit pembatalan, retry setengah paket, pembatalan seratus stream, recycle ke nol, dan kepadatan seribu koneksi.

## Test

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Bagian simulasi `tests/miri_mem.rs` dijalankan di bawah Tree Borrows dan pengecekan sumber ketat Miri; bagian loopback nyata membangun seribu koneksi keep-alive di Linux dan macOS, mencetak `ktls_cnt`, `user_tls_size`, `rss_delta_kb`, dan `kb_per_conn`, serta memverifikasi jumlah deskriptor kembali ke titik awal. Di Linux dengan `ktls` diaktifkan dan modul `tls` sudah dimuat kernel, `ktls_cnt` seharusnya 1000 dan `user_tls_size` seharusnya 0; selain itu mundur ke TLS user-space, tiap koneksi menempati di bawah 2 KB.

## Rincian evaluasi kinerja

${ ./bench/detail.md }
