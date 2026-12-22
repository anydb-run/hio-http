# hio_req

hio’ning tog‘-yoki-dasturiga xos HTTP mijoz klasi.

U URL va ulanish havuzi, HTTP/1.1 xabarlar, HTTP/2 koʻp yoʻllama, HPACK, DNS, TLS hamda JSONni bir xil qatlamga joylashtiradi, lekin har bir qism mustaqil: har bir ulanish faqat bitta yadroga tegishli, holat `Rc`, `RefCell`, `Cell` orqali boshqariladi, issiq yoʻlda qulf va atom operatsiyalar yoʻq.

Yuqori qatlam odatdagi mijozlar kabi `get`, `post` va `.await` yozish imkoniga ega, pastki qatlam hali ham yadro ulanish havuzi va koʻp yoʻllama ulanishlarini qayta ishlatadi; oʻrtacha qatlam Rust 2024 `AsyncFn` orqali tuziladi, butun zanjir kompilyatsiya davrida monomorf qilinadi, `Box<dyn ...>` hosil qilinmaydi.

## Ishlash samaradorligini baholash

${ ./bench.md }

## Asosiy xususiyatlar

- Yadro boʻyicha qulflarsiz: ulanish havuzi, oqim jadvali, trafik oynasi barcha yadro egasligi asosida modellashtirilgan, yadrolar orasida ulashilmaydi.
- Ulanishlarni qayta ishlash: HTTP/1.1 boʻsh ulanishlar sayt boʻyicha qaytariladi, `keep-alive` javobi toʻliq boʻshatilgach avtomatik havuzga qaytadi; HTTP/2 ulanishlari sayt boʻyicha doimiy saqlanadi va qayta ishlatiladi.
- Protokolni avtomatik moslash: TLS `AlpnPolicy` asosida `h2` va `http/1.1` taklif qiladi, qoʻl silkitishdan keyin `alpn_protocol` boʻyicha koʻp yoʻllama yoki xabar ulanishini tanlaydi; ochiq matnda HTTP/2 old bilimini toʻgʻridan-toʻgʻri ishlatish mumkin.
- Nul-copy yuklash: `.body_file(file, offset, len)` ochiq matn yoki yadro yuklamasidan ozod qilingan ulanishlarda `send_file` orqali amalga oshiriladi; foydalanuvchi holati TLS da avtomatik shifrlangan oʻqish/yozishga qaytadi, yozuv himoyasini hech qachon atlashmaydi.
- Nul-copy qabul qilish: HTTP/2 `chunk_managed` havuzdagi kadr bloklarini toʻgʻridan-toʻgʻri qaytaradi; HTTP/1.1 ulanish oʻqish oynasidan bir nusxani koʻchirib darhol oynani qaytaradi.
- Monomorf oʻrtacha qatlam: `AsyncFn`, `Next`, `pipe` va `Middleware` nol qutulasi quyuvi tizimini tashkil qiladi, qayta urinish, muddat oʻtishi va autentifikatsiya sarlavhalari barchasi kompilyatsiya davrida ichkariga joylashtiriladi.
- Qatʼiy xabar himoyasi: toʻqnashuvchi `Content-Length`, `Transfer-Encoding` va `Content-Length` birga mavjudligi, obs-fold kabi soʻrov qamoq xavrlari rad etiladi.
- Ixtiyoriy JSON: `sonic-rs` faqat `json` xususiyati yoqilganda kiritiladi, standart build da JSON bogʻliqlik yoʻq.
- Standart kontent moslashuvi va oqimli dekompressiya: chaqiruvchi tomon `accept-encoding` ni ochiq qilib bildirib qoymagan va `Range`/`HEAD` dan foydalanmagan bo'lsa, avtomatik ravishda `zstd, br, gzip` yuboriladi; javob tanasi `chunk_managed`, `into_buf` va `json` da bosqichma-bosqich dekodlanadi; `auto_decompress(false)` asl siqilgan baytlarni saqlab qoladi, dekompressiya muvaffaqiyatsiz bo'lsa, ulanish zaharlanadi va havuzga qaytarilmaydi. `compress` xususiyati standart holatda yoqilgan.

## Ishlatish va interfeyslar

Quyidagi misol `examples/req_basic.rs` ga mos keladi, aniqsimulyatsion orqa qismda keep-alive serverni ishga tushiradi, ketma-ket qayta urinish oʻrtacha qatlamini, autentifikatsiya sarlavha oʻrtacha qatlamini, yadro lokal `get`/`post` va `into_buf` ni koʻrsatadi.

```rust
//! Aniqsimulyatsion orqa qismda ishlaydigan HTTP/1.1 namoyishi.
//!
//! Dast avval jarayon ichida keep-alive serverni ishga tushiradi, birinchi javobni umuman qisqartirib qayta urinish oʻrtacha qatlamiga ishlash imkonini beradi,
//! soʻng tiplashgan mijoz va yadro lokal qulay funksiyalar orqali alohida-soʻrov yuboradi.
//! Butun jarayonda haqiqiy soketlarga tegilmaydi, shuning uchun istalgan platformada darhol bajariladi.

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

/// Namoyish serveri bir marta oʻqishdagi maksimal baytlar soni.
const READ_CHUNK: usize = 4096;

/// Ulanish normal boʻlgach server qaytaradigan javob teli.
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

    // Birinchi soʻrov qisqartirilgan javobga duch keladi, qayta urinish oʻrtacha qatlami yangi ulanish ochib muvaffaqiyatga erishadi.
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

    // Sarlavha oʻrtacha qatlami oddiy soʻrovga bir maydon kiritadi.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Qulay yoʻl yadro lokal default mijozdan foydalanadi.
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

    // Oʻrtacha qatlam quruvchisi faqat oddiy qiymat; bu qator mijozni tutib turmasada ham sarlavha yordamchi qiymatini qurish mumkinligini koʻrsatadi.
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf` ga koʻproq bayt oʻqishni davom ettiradi, kirish tugagach `false` qaytaradi.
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

/// Bir soʻrov sarlavhasini oʻqib uning uzunligini qaytaradi.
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

/// Keep-alive soʻrovlarni xizmat qiladi; birinchi javob umuman qisqartirilgan.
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

## Xususiyatlarni faollashtirish

Standart holda ixtiyoriy bogʻliqliklar yoqilmaydi.

- `json`: `sonic-rs` kodlash/dekodlashni yoqadi, `.json_body()`, `Response::json()` va `DefaultResponse::json()` qoʻshiladi.
- `tls`: `hio_tls`, `rustls` va `webpki-roots`ni faollashtiradi; HTTPS, o‘rnatilgan Mozilla ildiz sertifikatlari, ALPN muzokarasi, `ClientBuilder::with_tls_cfg` hamda `with_root_cert`ni qo‘shadi.

kTLS uchun alohida `hio_req` xususiyati mavjud emas: u bog‘liqliklar diagrammasidagi `hio_tls/ktls` orqali belgilanadi. `Client::ktls_conn_cnt()` va `user_tls_size()` bo‘sh turgan ulanishlarning yukdan ozod etilish holatini bildiradi.

`Cargo.toml` bogʻliqliklarida kerak boʻlgach yoqish, masalan JSON va TLS ni birga yoqish: `features = ["json", "tls"]`.

## Mijoz

`ClientBuilder::new(driver)` bitta haydovchini oladi, qurilgach klonlash mumkin `Client` hosil boʻladi. Klonlash faqat bitta referent hisobini oshiradi, barcha tutqichlar ulanish havuzi, parser va TLS sozlamalarini ulashadi.

`Client<D, C = SystemClock>` va `ClientBuilder<D, C = SystemClock>` uchun soat umumlashtirilgan parametr bo‘lib, standart holatda tizim soatidan foydalaniladi.

Odatiy sozlamalar:

- `with_timeout(Duration)`: toʻliq soʻrov uchun standart muddat, `.timeout()` soʻrov boʻyicha oʻzgartirish mumkin.
- `with_read_timeout(Duration)`: bitta o‘qish operatsiyasining befaollik muddati; standart holatda `None`. TLS qo‘l siquvi, javob boshqotirmasi va javob tanasining bo‘laklari o‘qilishini qamrab oladi; har safar ma‘lumot kelganda muddat avtomatik qayta o‘rnatiladi, HTTP/2‘da sessiyasiz o‘lik ulanishlar avtomatik yopilib chiqarib tashlanadi. `.read_timeout()` orqali har bir so‘rov uchun muddatni o‘zgartirish mumkin.
- `with_pool_cfg(PoolCfg)`: har bir sayt va global boʻsh ulanishlar yuqori chegarasi, boʻsh turish vaqti.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` yoki `H2PriorKnowledge`.
- `with_max_redirect(u32)`: standart 5; 0 ga oʻtkazilsa qayta yoʻnaltirishlar kuzatilmaydi.
- `with_resolver(Resolver)`: standart DNS ayirlashtirgichini almashtiradi (standart holatda tizim DNS sozlamalari `load_system_cfg` orqali yuklanadi).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: befaollik vaqtini belgilashda ishlatiladigan soatni almashtiradi va konstruktorning soat parametrini `C2`ga o‘zgartiradi; aniq testi uchun simulyatsion haydovchini kiritish mumkin.
- `with_tls_cfg(ClientConfig)`: chaqiruvchi tomonidan tuzilgan to‘liq rustls konfiguratsiyasidan foydalanadi (o‘rnatilgan ildiz sertifikatlari almashtiriladi); sozlash paytida `alpn_protocols` baribir ustiga yoziladi va trafik kalitlarini ajratish yoqiladi.
- `with_root_cert(der)`: Mozilla’ning o‘rnatilgan ildiz sertifikatlari (`webpki-roots`) ustiga bitta DER ishonchli yorig‘ini qo‘shadi.

Standart holatda Mozilla’ning o‘rnatilgan ildiz sertifikatlari (`webpki-roots`) faol bo‘lib, odatiy HTTPS saytlariga qo‘shimcha sozlovlarisiz to‘g‘ridan-to‘g‘ri murojaat qilish mumkin. O‘z-o‘ziga imzolangan yoki xususiy CA kerak bo‘lsa, `.with_root_cert(der)` orqali ishonchli yorig‘ni qo‘shish yoki `.with_tls_cfg(cfg)` orqali konfiguratsiyani to‘liq moslashtirish mumkin.

```rust
// Ommaviy HTTPS saytlariga o‘rnatilgan ildiz sertifikatlari orqali to‘g‘ridan-to‘g‘ri kirish; xususiy CA uchun ishonchli yorig‘ni qo‘shish maqsadida .with_root_cert(der)ni chaqirish mumkin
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

`Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` va `request(method, url)` metodlarini taqdim etadi. `RequestBuilder<'a, D, C>` metodlari zanjirli bo‘lib, URL va maydonlar chaqiruvchi kirishini `Cow` orqali qarz oladi:

- `header(name, value)`: yangi maydon qo‘shadi; nomlar bir tekis kichik harflarga o‘giriladi. Nom va qiymatlar `&str` shaklida qarz olinishi mumkin; 8 ta maydongacha bo‘lgan holatda ular ichki joylashtirishda saqlanadi.
- `body_buf(impl IoBuf)`: koʻrinadigan old qismni xotira teli sifatida nusxalaydi.
- `body_local(LocalBuf)`: xotira teli toʻgʻridan-toʻgʻri topshiriladi, nusxa olinmaydi.
- `body_file(file, offset, len)`: fayl orqali soʻrov teli sifatida ishlatiladi.
- `timeout(Duration)`: ushbu soʻrov muddatini oʻzgartiradi.
- `read_timeout(Duration)`: ushbu so‘rov uchun o‘qish befaollik muddatini almashtiradi.
- `json_body(&T)`: JSON teli sifatida ketma-ketlashtiriladi va kontent turi sozlanadi.
- `send()`: standart quyuvidan yuboradi.
- `send_with(mid)`: `Client::execute` tashqarisida yana bir qatlam oʻrtacha qatlam qoʻshadi.
- `into_request()`: faqat URL ni tahlil qilib `Request` qaytaradi, maxsus xizmat kombinatsiyasi uchun qulay.

`Response` quyidagilarni ochadi:

- `status()`: `StatusCode`; undan `as_u16()` va `reason()` orqali ma’lumot olish, shuningdek `is_success()` / `is_bodyless()` orqali turini aniqlash mumkin.
- `header(name)`: nom boʻyicha birinchi maydonni qidiradi, katta/kichik harflarga sezgisiz.
- `header_li()`: barcha maydonlarni ketma-ketlik bo‘yicha aylanib chiqadigan, alohida xotira ajratmaydigan iteratorni qaytaradi.
- `chunk_managed()`: keyingi `LocalBuf` boʻlimini qaytaradi, tugagach `None` qaytaradi.
- `into_buf()`: qolgan javob tanasini bitta `LocalBuf`da birlashtiradi. Standart holatda mijoz javobi to‘liq tanani allaqachon o‘zida saqlaydi, shu sababli uning `into_buf()` metodi buferni sinxron ravishda qaytaradi va `Result` bilan o‘ramaydi.
- `json::<T>()`: qolgan javob teli JSON ga dekodalanadi.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: keyingi javob tanasini olishdagi befaollik muddatini o‘qish yoki dinamik ravishda o‘zgartirish.

So‘rov tanasi, metod, holat kodi va boshqirma turlari mos ravishda `Body`, `Method`, `StatusCode` va `HeaderPair` bo‘lib, `Method` hamda `StatusCode` `hio_http_base::vocab`dan olinadi va server bilan umumiy foydalaniladi. Yangi metodlar `custom_method(name)` orqali RFC 9110 token sintaksisi asosida tekshiriladi; funksiya metod varianti va dastlabki token’ni qaytaradi. Konstruktordagi `method(name)` esa metodni bevosita almashtiradi.

## Oʻrtacha qatlam

Oʻrtacha qatlam `AsyncFn` asosida: xizmat ixtiyoriy `AsyncFn(Request) -> Result<Response>`, oʻrtacha qatlam `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` ikkalasini birlashtiradi, `Middleware` birlashtirilgan natijani qayta oʻramlaydi, butun zanjirda dinamik dispatch yoʻq.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Sozlamani saqlash talab qiladigan oʻrtacha qatlam `Mid` orqali amalga oshiriladi: uning `run` metodi ichki xizmat tipini generic argument sifatida oladi, shuning uchun yordamchi funksiya aniq xizmat tipini atamasada ham toʻliq monomorf qoladi.

- `retry_mid(RetryCfg)`: faqat idempotent metodlarni qayta bajaradi; standart holatda ikki marta qayta urinish amalga oshiriladi. `RetryCfg` `with_max_retry`, `with_delay` va `with_backoff`ni qo‘llab-quvvatlaydi; ichki tekshiruvlar `UnexpectedEof`, ulanishning qayta tiklanishi, kanal uzilishi va muddat o‘tishini qamrab oladi. Qayta yuborib bo‘lmaydigan javob tanasiga ega so‘rovlar (masalan, ochilgan fayl) qayta bajarilmaydi.
- `timeout_mid(Duration)`: yagona urinish muddati, muddat oʻtgach `ReqError::Timeout` qaytariladi.
- `header_mid(name, value)`: ushbu maydon yoʻq boʻlsa kiritiladi.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ni kiritadi.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` asl `AsyncFn` oʻrtacha qatlamini ulaydi, `Middleware::with_mid` `Mid` quruvchisini ulaydi, ikkalasi navbat bilan zanjirli birlashtirilishi mumkin.

## Yadro lokal default mijoz

`install_default_client(client)` aniq mijozni joriy yadroga oʻrnatadi, `clear_default_client()` uni tozaydi. Undan keyin erkin funksiyalarni toʻgʻridan-toʻgʻri chaqirish mumkin, mijozni oshkor tutib turish shart emas:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Erkin funksiyalar `get`, `post`, `put`, `delete`, `head`, `patch`, `options` va `request(method, url)`ni o‘z ichiga oladi; ular `DefaultRequestBuilder`ni qaytaradi, so‘rov yuborilgach esa `DefaultResponse` olinadi. Standart o‘rinlar `thread_local! { LazyCell<RefCell<Option<...>>> }` orqali saqlanadi va foydalanilmaganda xotira ajratilmaydi.

Bu qulay yoʻl aniq haydovchi tipini oʻchirishni talab qiladi, shuning uchun har bir chaqiruvda bitta lokal future qutiladi; tiplashgan `Client` va butun oʻrtacha qatlam quyuvi nol qutulasi boʻlib qoladi. Mijoz oʻrnatilmagan boʻlsa, yuborish `ReqError::NoDefaultClient` qaytaradi.

## Ulanishlarni qayta ishlash va protokol moslashuvi

HTTP/1.1 ulanishlari domen bo‘yicha `ConnPool`ga joylanadi. Javob tanasi to‘liq o‘qib chiqilgan va `keep-alive` hali amal qilayotgan bo‘lsa, `mark_reusable` orqali ulanish ijarasi havzaga qaytariladi. So‘rov boshqotirmasida `Connection: close` bo‘lsa, javob doimiy ulanishni ko‘rsatgan taqdirda ham ulanish havzaga qaytarilmaydi; oldindan tashlab yuboriladigan, protokoli xatoli yoki muddati o‘tgan ulanishlar bevosita yopiladi. Ijrochi ustidagi 1 Hz’lik tozalash hook’i muddati o‘tgan befaol ulanishlarni yo‘q qiladi. `Client::idle_conn_cnt()` va `idle_site_cnt()` havza holatini kuzatish imkonini beradi; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` va `driver` esa boshqa kuzatuv nuqtalari hisoblanadi.

HTTP/2 ulanishlari sayt bo'yicha yagona yadroli xaritada saqlanadi; bir ulanishdagi bir nechta so'rovlarning har biri mustaqil `H2Stream` ga ega bo'ladi. Ulanish `GOAWAY` olgan, uzatish muvaffaqiyatsiz bo'lgan yoki yopilgandan keyin, keyingi qidiruvda u olib tashlanadi va zarurat bo'lsa yangisi yaratiladi; xaritada saytlar soni bo'yicha yuqori chegara mavjud, oshib ketganda avval ishlamaydigan ulanishlar tashlanadi. Parallel oqimlar soni RFC 9113 §5.1.2 ga ko'ra ro'yxatdagi oqimlar asosida hisoblanadi: mahalliy tomondan `END_STREAM` yuborilgan oqimlar ham half-closed hisoblanadi va javob yo'nalishi ham tugashigacha qarshi tomon kvotasini band qiladi. `1xx` oraliq javoblar tashlab qo'yiladi va parallel limitga kiritilmaydi; `END_STREAM` belgisi bor `1xx` hamda 8 tadan ortiq `1xx` oqim xatosi asosida qayta yo'lga qo'yiladi; `te` faqat qiymati `trailers` bo'lganda yo'naltiriladi, ulanish bilan bog'liq boshqa maydonlar kabelga yuborilmaydi. Yopilgan oqimga kechikib kelgan `DATA` ham ulanish oynasiga hisoblanadi; uning kvotasi odatiy qabul yo'li kabi yarim oyna hajmi bilan to'plam-to'plam qaytariladi va `WINDOW_UPDATE` ni kadrma-kadr ko'paytirmaydi.

Protokol tanlanishida:

- Ochiq matn + `H2PriorKnowledge`: `TcpStream` ni toʻgʻridan-toʻgʻri ajratib HTTP/2 old bilimini yuboradi.
- Ochiq matn + boshqa strategiya: HTTP/1.1 ishlatiladi.
- TLS: qo'l silkihdan keyin ALPN o'qiladi; `h2` kelishilganda TLS oqimi ajratib olinib HTTP/2 ga o'tkaziladi; `H2PriorKnowledge` `h2` ni kelishib olmaganda protokol xatosi to'g'ridan-to'g'ri qaytariladi, boshqa strategiyalar HTTP/1.1 ga qaytadi.

URL tuzilishi IPv4 yoki IPv6 literal boʻlsa toʻgʻridan-toʻgʻri ulanadi, DNS soʻrovi yuborilmaydi; boshqa tuzilishlar RFC 8305 Happy Eyeballs v2 boʻyicha ishlanadi: AAAA va A parallel soʻrovi, oila boʻyicha almashinuv tartibi, har 250 millisekundda keyingi ulanishni boshlash, birinchi muvaffaqiyat qolganlarni bekor qiladi. Bitta oila soʻrovining xato yoki boʻsh boʻlishi ikkinchi oilani sekinlashtirmaydi.

Qayta yoʻnaltirish standart holda maksimal 5 qadam, 301, 302, 303, 307, 308 qoʻllab-quvvatlanadi. 303 va 301/302 dagi idempotent boʻlmagan soʻrovlar `GET` ga aylantirilib soʻrov teli tashlanadi, shu bilan teli tavsif maydonlari oʻchiriladi; 307/308 metod va qayta yuborish mumkin boʻlgan soʻrov telini saqlaydi, qayta yuborish mumkin boʻlmasa javob oʻzgarmas qaytariladi. Nisbiy `Location` RFC 3986 boʻyicha birlashtiriladi, `#fragment` kabi faqat fragment havolalari joriy yoʻl va soʻrov qatorini saqlaydi, manba orasidagi qayta yoʻnaltirishda `authorization`, `cookie`, `proxy-authorization` va eski `host` maydonlari oʻchiriladi. Qadamlar tugagach `ReqError::TooManyRedirect` qaytariladi; `with_max_redirect` ni 0 ga oʻtkazsa kuzatilmaydi, toʻgʻridan-toʻgʻri `3xx` javob qaytariladi.

## Fayllar tuzilishi

- `src/client/`: mijoz, konstruktör, so'rovlar va javoblar, standart mijoz hamda protokol taqsimoti. Vazifalarga ko'ra `mod.rs` (mijoz asosi va protokol taqsimoti), `builder.rs` (mijoz strategiyalari va TLS sozlamalari), `h2_pool.rs` (multiplexing ulanishlar jadvali hamda bekor ulanishlarni tozalash), `request.rs` (so'rov modeli va konstruktör), `response.rs` (javob boshlari hamda oqimli javob tanasi), `conn.rs` (uzatish va ulanish ijarasi), `redirect.rs` (qayta yo'naltirishni qayta yuborish), `default.rs` (tarmoq lokal standart mijoz) modullariga ajratilgan.
- `src/mid.rs`: `AsyncFn` oʻrtacha qatlami, `Next`, `pipe`, `Middleware` va qayta urinish, muddat oʻtishi, sarlavha kiritish.
- `src/auth.rs`: URL tahlili va 24 bayt inline authority.
- `src/pool/`: domenlar va umumiy hajm bo'yicha boshqariladigan bekor ulanishlar ombori hamda qayta tiklash hooklari; `mod.rs` (strategiya), `inner.rs` (domenlar jadvali va LRU to'plami), `lease.rs` (ombor tutqichi va ijaralar), `reclaim.rs` (qayta tiklash hooklari) modullariga ajratilgan.
- `src/h1/`: HTTP/1.1 bosh ko'rinishlari, bo'laklab o'qish va so'rov kodlashi; `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` modullariga ajratilgan. Umumiy grammatika va o'qish oynasi `hio_http1` dan olingan, `scan.rs` esa faqat HTTP/1.1 ga maxsus yupqa qalqonni saqlab qoladi.
- `src/h2/`: HTTP/2 mijozining multiplexing'i, ikki tomonlama oqim nazorati, oqim holat mashinasi va ulanish kirish nuqtalari; `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` modullariga ajratilgan. Ramka kodlash-dekodlashi va doimiy qiymatlar `hio_h2::frame` dan olingan.
- `src/error.rs`: birlashtirilgan `ReqError`, bogʻliqlik xatolari shaffof oʻtkaziladi.
- `tests/client.rs`: HTTP/1.1, HTTP/2, fayl yuklash, qayta yoʻnaltirish, JSON, oʻrtacha qatlam, default mijoz va TLS uchun uchdan uchga testlar.
- `tests/read_timeout.rs`: o'qish befaoliyat vaqti, sekin oqimlarni qayta o'rnatish, katta tanani kesib tashlash, qayta yo'naltirishda meros olish hamda HTTP/2 multiplexing'ida zombie ulanishlarni haydab chiqarish test holatlari.
- `tests/h1.rs`: HTTP/1.1 xabarlarini skanerlash va boshlarni tahlil qilish test holatlari.
- `tests/h2.rs`: HPACK kodlash/dekodlash, kadr holat mexanizmi, trafik nazorati, bekor qilish va uygʻotish regressiya testlari.
- `tests/pool.rs`: ulanishlar ombori ijaralari, domenlar chegarasi va qayta tiklash test holatlari.
- `tests/miri_mem.rs`: bekor qilish, yarim kadr qayta urinishi, yuz oqim bekor qilish, qayta ishlash nolga tushirish va ming ulanish zichlik audit.

## Testlar

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` ni simulyatsion qismi Miri Tree Borrows va qatʼiy manba tekshiruvi ostida ishlaydi; haqiqiy loopback qismi Linux va macOS da ming keep-alive ulanish yaratadi, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` va `kb_per_conn` ni chop etadi, deskriptorlar soni boshlangan nuqtaga qaygani tekshiradi. Linux da `ktls` yoqilgan va yadroda `tls` modul yuklangan boʻlsa, `ktls_cnt` 1000, `user_tls_size` 0 boʻlishi kerak; aks holda foydalanuvchi holati TLS ga qaytadi, har ulanishga 2 KB dan kam joy band boʻladi.

## Unumdorlik baholash tafsilotlari

${ ./bench/detail.md }
