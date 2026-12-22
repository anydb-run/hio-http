# hio_req

hio-nun iplik yerli HTTP müştərisi.

O, URL-i, bağlantı havuzunu, HTTP/1.1 mesajlarını, HTTP/2 multiplexingini, HPACK, DNS, TLS və JSON-ı eyni mərtəbəyə yerləşdirir, lakin hər komponent bir-birindən müstəqildir: hər bağlantı yalnız bir nüvəyə aid olub, vəziyyət `Rc`, `RefCell`, `Cell` ilə idarə olunur; sıx yolda heç bir qıf və atomik əməliyyat yoxdur.

Yuxarı təbəqə adətən müştərilərdəki kimi `get`, `post` və `.await` yaza bilər; aşağı təbəqədə isə hələ də tək-nüvəli bağlantı havuzu və multiplexing bağlantıları təkrar istifadə olunur. Vasitəçilər Rust 2024-ün `AsyncFn`-i ilə birləşdirilir, bütün zəncir kompiliasiya vaxtında monomorfikləşdirilir və `Box<dyn ...>` yaranmır.

## Performans qiymətləndirməsi

${ ./bench.md }

## Əsas xüsusiyyətlər

- Tək-nüvəli qıfsız: bağlantı havuzu, axın cədvəli və axın pəncərələri həmişə thread mülkiyyəti modelinə görə qurulur, nüvələr arasında paylaşılmır.
- Bağlantı təkrar istifadəsi: HTTP/1.1 boş bağlantıları sayt görə toplanır, `keep-alive` cavabı boşaldıqdan sonra avtomatik havuza qaytarılır; HTTP/2 bağlantıları sayt görə qalıcı saxlanır və təkrar istifadə olunur.
- Protokol avtomatik danışıq: TLS `AlpnPolicy` əsasən `h2` və `http/1.1` təklif edir, əl sıxışdıqdan sonra `alpn_protocol`-a görə multiplexing və ya mesaj bağlantısı seçilir; düz yazıda HTTP/2 öncədan bilik birbaşa istifadə oluna bilər.
- Sıfır kopya yükləmə: `.body_file(file, offset, len)` düz yazı və ya kernel ofload bağlantılarında `send_file` ilə keçir; istifadəçi sahəsi TLS-də avtomatik şifrəli oxu-yazmağa qaytarır, heç vaxt qeyd müdafiəsini atlamır.
- Sıfır kopya qəbuz: HTTP/2-nin `chunk_managed` metodu havuzlu çərçivə bloqlarını birbaşa qaytarır; HTTP/1.1 bağlantıdan oxu pəncərəsindən bir kopya çıxarıb dərhal pəncərəni qaytarır.
- Monomorfik vasitəçilər: `AsyncFn`, `Next`, `pipe` və `Middleware` sıfır qablamalı boru xəttini təşkil edir; təkrar sınama, zaman aşımı və autentifikasiya başlıqları kompiliasiya vaxtında daxilinə qoyulur.
- Qatı mesaj müdafiəsi: ziddiyyətli `Content-Length`, `Transfer-Encoding` ilə `Content-Length`-in eyni vaxt mövcudluğu, obs-fold kimi istək təxribatı riskləri rədd edilir.
- İstifadə olunan JSON: yalnız `json` xüsusiyyəti aktivləşdirildikdə `sonic-rs` daxil edilir; defolt qurulumda JSON asılılığı yoxdur.
- Standart məzmun danışıqları və axınla sıxmanın açılması: çağırıcı tərəf `accept-encoding`-i açıq şəkildə bildirmədikdə və `Range`/`HEAD` istifadə etmədikdə avtomatik olaraq `zstd, br, gzip` göndərilir; cavab gövdəsi `chunk_managed`, `into_buf` və `json` daxilində artımlı şəkildə açılır; `auto_decompress(false)` ilkin sıxılmış baytları qoruyur, açma uğursuz olduqda bağlantı zəhərlənir və yenidən bazaya qaytarılmır. `compress` xüsusiyyəti standart olaraq aktivdir.

## İstifadə və interfeys

Aşağıdakı nümunə `examples/req_basic.rs`-ə uyğun gəlir; deterministik simulyasiya backend-də keep-alive serveri işə salır və ardıcıl olaraq təkrar sınama vasitəçisini, autentifikasiya başlığı vasitəçisini, thread-lokal `get`/`post` və `into_buf`-u nümayiş etdirir.

```rust
//! Deterministik simulyasiya backend-də icra olunan HTTP/1.1 nümayişi.
//!
//! Proqram əvvəlcə proses daxilində keep-alive serveri işə salır, birinci cavabı məqsədli qisəldir ki, təkrar sınama vasitəçisinin işi olsun,
//! sonra tip-lənmiş müştəri və thread-lokal rahat funksiya vasitəsilə tələbləri göndərır.
//! Bütün prosesdə real soketlere toxunulmur, buna görə istənilən platformada dərhal icra oluna bilər.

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

/// Nümayiş serverinin tək oxuma zamanı oxuya biləcəyi maksimum bayt sayı.
const READ_CHUNK: usize = 4096;

/// Bağlantı normal olduqda serverin qaytardığı cavab bədənii.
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

    // Birinci tələb kəsilmiş cavabla üzləşir; təkrar sınama vasitəçisi yeni bağlantı açaraq uğur qazanır.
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

    // Başlıq vasitəçisi adətən istəklərə bir sahə əlavə edir.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Rahat yol thread-lokal defolt müştəridən istifadə edir.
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

    // Vasitəçi konstruksiya sadə qiymətlərdir; bu sətir müştəri tutmadan başlıq köməkçi qiymətinin qurulmasını nümayiş etdirir.
    let _mid = header_mid("x-example", "value");
  });
}

/// Daha çox bayt oxuyub `buf`-a yazır; giriş bitdikdə `false` qaytarır.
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

/// Bir istək başlığını oxuyub uzunluğunu qaytarır.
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

/// Keep-alive tələblərini xidmət edir; birinci cavab məqsədli qisəldir.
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

## Xüsusiyyətlərin idarə edilməsi

Defolt halda heç bir istifadə olunan asılılığı aktivləşdirilmir.

- `json`: `sonic-rs` kodlaşdırma-dekodlaşdırması aktivləşdirilir; `.json_body()`, `Response::json()` və `DefaultResponse::json()` əlavə olunur.
- `tls`: `hio_tls`, `rustls` və `webpki-roots` xüsusiyyətlərini aktivləşdirir; HTTPS, daxil edilmiş Mozilla kök sertifikatları, ALPN danışıqları, `ClientBuilder::with_tls_cfg` və `with_root_cert` əlavə edir.

kTLS üçün ayrıca `hio_req` xüsusiyyəti yoxdur: o, asılılıq qrafikindəki `hio_tls/ktls` tərəfindən müəyyən edilir. `Client::ktls_conn_cnt()` və `user_tls_size()` boş qalan bağlantıların yükü götürülmüş vəziyyətini bildirir.

`Cargo.toml`-un asılılıqlarında lazım olduqda aktivləşdirin, məsələn JSON və TLS-i eyni anda: `features = ["json", "tls"]`.

## Müştəri

`ClientBuilder::new(driver)` bir sürücünü qəbul edir; qurulumdan sonra klonlana bilən `Client` əldə olunur. Klonlama yalnız bir referans sayğacını artırır; bütün əllər bağlantı havuzunu, parser-ləri və TLS konfiqurasiyasını paylaşır.

`Client<D, C = SystemClock>` və `ClientBuilder<D, C = SystemClock>` üçün saat generik parametrdir və standart olaraq sistem saatından istifadə olunur.

Adətən istifadə olunan qurulumlar:

- `with_timeout(Duration)`: bütün tələbin defolt müddəti; `.timeout()` tələb görə örtə bilər.
- `with_read_timeout(Duration)`: bir oxuma əməliyyatı üçün boş qalma müddəti; standart olaraq `None`-dur. TLS əl sıxışmasını, cavab başlıqlarını və cavab gövdəsinin bloklarla qəbul edilməsini əhatə edir; hər dəfə məlumat alındıqda vaxt avtomatik olaraq sıfırlanır. HTTP/2-də səssiz ölü bağlantılar avtomatik bağlanıb silinir. `.read_timeout()` sorğu səviyyəsində bu dəyəri əvəz edə bilər.
- `with_pool_cfg(PoolCfg)`: hər sayt üçün və global boş bağlantı limiti, boş qalma müddəti.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` və ya `H2PriorKnowledge`.
- `with_max_redirect(u32)`: defolt 5; 0-ə qoyulduqda yönəndirmə izlənilmir.
- `with_resolver(Resolver)`: standart DNS ayırıcısını əvəz edir (standart olaraq `load_system_cfg` vasitəsilə sistem DNS konfiqurasiyası yüklənir).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: boş qalma zaman damğası üçün istifadə olunan saati əvəz edir və qurucunun saat parametrini `C2`-yə dəyişir; sınaqlarda simulyasiya edilmiş sürücünün ötürülməsini təmin edir.
- `with_tls_cfg(ClientConfig)`: çağırışçı tərəfindən qurulmuş tam rustls konfiqurasiyasından istifadə edir (daxil edilmiş kök sertifikatları əvəz edir); quruluş zamanı `alpn_protocols` yenə də əvəz olunur və trafik açarlarının çıxarılması aktivləşdirilir.
- `with_root_cert(der)`: daxil edilmiş Mozilla kök sertifikatlarına (`webpki-roots`) əlavə olaraq bir DER etibarlılıq ankeri əlavə edir.

Standart olaraq daxil edilmiş Mozilla kök sertifikatları (`webpki-roots`) aktivləşdirilir, buna görə geniş yayılmış HTTPS saytlarına əlavə konfiqurasiya olmadan birbaşa sorğu göndərmək mümkündür. Öz imzalı və ya xüsusi CA sertifikatlarından istifadə etmək üçün `.with_root_cert(der)` ilə etibarlılıq ankeri əlavə edilə və ya `.with_tls_cfg(cfg)` ilə tam fərdi konfiqurasiya təyin edilə bilər.

```rust
// Birbaşa daxil edilmiş kök sertifikatlarından istifadə edərək internetdəki HTTPS saytlarına daxil olun; xüsusi CA üçün etibarlılıq ankeri əlavə etmək məqsədilə .with_root_cert(der) çağırıla bilər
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

`Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` və `request(method, url)` metodlarını təqdim edir. `RequestBuilder<'a, D, C>` metodlarının hamısı zəncirlənə bilər; URL və sahələr `Cow` vasitəsilə çağırışçının girişini borc götürür:

- `header(name, value)`: sahə əlavə edir; adlar standart olaraq kiçik hərflərə çevrilir. Ad və dəyər `&str` kimi borc götürülə bilər; 8-dən çox sahə olmadıqda onlar yerində saxlanılır.
- `body_buf(impl IoBuf)`: görünən prefiksi yaddaş bədənii kimi kopyalayır.
- `body_local(LocalBuf)`: yaddaş bədənini birbaşa ötürür, daha kopyalamaır.
- `body_file(file, offset, len)`: fayl intervalı istək bədənii kimi təyin olunur.
- `timeout(Duration)`: bu tələb müddətini örtür.
- `read_timeout(Duration)`: bu sorğu üçün oxuma boş qalma müddətini əvəz edir.
- `json_body(&T)`: JSON bədənii kimi seriyalaşdırır və məzmun növünü təyin edir.
- `send()`: defolt boru xətti ilə göndərır.
- `send_with(mid)`: `Client::execute`-in xaricində bir vasitəçi qatı daha əlavə edir.
- `into_request()`: yalnız URL-i təhlil edib `Request` qaytarır; fərdi xidmət birləşmələri üçün.

`Response` açıqlayır:

- `status()`: `StatusCode` növündədir; `as_u16()` və `reason()` vasitəsilə oxuna bilər, həmçinin `is_success()` / `is_bodyless()` ilə kateqoriyası müəyyənləşdirilə bilər.
- `header(name)`: adı ilə birinci sahəni axtarır; böyük-kiçik hərflərə həssas deyil.
- `header_li()`: bütün sahələri sıralama ilə gəzən, heç bir ayırma aparmayan iterator qaytarır.
- `chunk_managed()`: növbəti `LocalBuf` parçasını qaytarır; bitəndə `None`.
- `into_buf()`: qalan cavab gövdəsini bir `LocalBuf`-da birləşdirir. Standart müştəri cavabı artıq tam cavab gövdəsinə sahib olduğuna görə, onun `into_buf()` metodu buferi sinxron şəkildə qaytarır və `Result` ilə bürünmür.
- `json::<T>()`: qalan cavab bədənini JSON kimi dekodlaşdırır.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: sonrakı cavab gövdəsinin qəbulu üçün boş qalma müddətini oxuyur və ya dinamik şəkildə tənzimləyir.

Sorğu gövdəsi, metod, status kodu və başlıq cütü növləri müvafiq olaraq `Body`, `Method`, `StatusCode` və `HeaderPair`-dir. `Method` və `StatusCode` `hio_http_base::vocab` modulundan gəlir və serverlə eyni versiyadan istifadə olunur. Fərdi metodlar `custom_method(name)` vasitəsilə RFC 9110-un token sintaksisinə uyğun yoxlanılır və metod variantı ilə ilkin token qaytarılır. Qurucunun `method(name)` metodu isə metodu birbaşa əvəz edir.

## Vasitəçilər

Vasitəçilər `AsyncFn` əsasındadır: xidmət istənilən `AsyncFn(Request) -> Result<Response>`-dir, vasitəçi isə `AsyncFn(Request, Next<&S>) -> Result<Response>`-dir. `pipe` ikisini birləşdirir, `Middleware` birləşmə nəticəsini daha sarğılayır; bütün zəncirdə dinamik yayıma yoxdur.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Konfiqurasiya saxlamalı vasitəçilər `Mid` ilə reallaşdırılır: onun `run` metodu daxili xidməti universal parametr kimi götürür, buna görə köməkçi funksiyalar konkret xidmət tipini adlandırmadan tam monomorfik qalır.

- `retry_mid(RetryCfg)`: yalnız idempotent metodları təkrar sınaqdan keçirir; standart olaraq iki dəfə təkrarlanır. `RetryCfg` `with_max_retry`, `with_delay` və `with_backoff` dəstəkləyir; daxili yoxlamalar `UnexpectedEof`, bağlantının sıfırlanması, bağlantının qırılması və vaxt aşımını əhatə edir. Yenidən göndərilməsi mümkün olmayan cavab gövdəsinə malik sorğular (məsələn, açılmış fayllar) təkrar sınaqdan keçirilmir.
- `timeout_mid(Duration)`: tək cəhdin müddəti; zaman aşımı `ReqError::Timeout` qaytarır.
- `header_mid(name, value)`: sahə yoxdursa əlavə olunur.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` əlavə edir.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` xam `AsyncFn` vasitəçisini qoşur, `Middleware::with_mid` `Mid` konstruksiya funksiyasını qoşur; ikisi növbə ilə zəncərli birləşdirilə bilər.

## Thread-lokal defolt müştəri

`install_default_client(client)` konkret müştəriyi cari thread-ə quraşdırır, `clear_default_client()` isə təmizləyir. Bundan sonra sərbəst funksiyalar birbaşa çağırıla bilər, müştəri açıq tutulmur:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Sərbəst funksiyalara `get`, `post`, `put`, `delete`, `head`, `patch`, `options` və `request(method, url)` daxildir; bunlar `DefaultRequestBuilder` qaytarır və göndərildikdən sonra `DefaultResponse` alınır. Standart yuvalar `thread_local! { LazyCell<RefCell<Option<...>>> }` vasitəsilə saxlanılır və istifadə olunmadıqda heç bir ayırma aparılmır.

Bu rahat yol konkret sürücü tipini silməli olduğundan hər çağırışda bir lokal future qablanılır; tip-lənmiş `Client` və bütün vasitəçi boru xətti isə sıfır qablamalı qalır. Müştəri quraşdırılmadığında göndərmə `ReqError::NoDefaultClient` qaytarır.

## Bağlantı təkrar istifadəsi və protokol danışıq

HTTP/1.1 bağlantıları domenə görə `ConnPool`-a yerləşdirilir. Cavab gövdəsi tamamilə oxunub boşaldıldıqda və `keep-alive` aktiv olduqda, icarə `mark_reusable` vasitəsilə bazaya qaytarılır. Sorğu başlığında `Connection: close` olduqda, cavab bağlantının davamlı olduğunu bildirsə belə, bağlantı bazaya qaytarılmır; əvvəlcədən atılır. Protokol xətası və ya vaxt aşımı baş verən bağlantılar birbaşa bağlanır. İcraçıdakı 1 Hz-lilik təmizləmə tikəsi köhnəlmiş boş bağlantıları silir. `Client::idle_conn_cnt()` və `idle_site_cnt()` vasitəsilə bazanın vəziyyəti izlənə bilər; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` və `driver` isə digər müşahidə nöqtələridir.

HTTP/2 bağlantıları sayt üzrə tək nüvəli xəritədə saxlanılır; eyni bağlantı üzərindəki çoxlu sorğular hər biri müstəqil `H2Stream` daşıyır. Bağlantı `GOAWAY` aldıqda, ötürmə uğursuz olduqda və ya bağlandıqda növbəti axtarışda o çıxarılır və zərurətə görə yenisi yaradılır; xəritədə sayt üzrə yuxarı hədd mövcuddur, hədd aşdıqda əvvəlcə istifadə oluna bilməyən bağlantılar ləğv olunur. Eşzamanlı axınların sayı RFC 9113 §5.1.2-ə uyğun olaraq qeydiyyatda olan axınlar üzrə hesablanır: yerli tərəfdən `END_STREAM` göndərilmiş axınlar hələ də half-closed hesab olunur və cavab istiqaməti də başa çatana qədər qarşı tərəfin kvotasını tutur. `1xx` aralıq cavablar atılır və eşzamanlılıq həddinə daxil edilmir; `END_STREAM` daşıyan `1xx`-lər və 8-dən çox `1xx` axın xətası kimi sıfırlanır; `te` yalnız dəyəri `trailers` olduqda ötürülür, digər bağlantı ilə bağlı sahələr isə xəttə çıxarılmır. Bağlanmış axınlar üzərində gecikmiş `DATA` yenə də bağlantı pəncərəsinə daxil edilir; onun kvotası normal qəbul yolu kimi yarımpəncərə üzrə toplu şəkildə qaytarılır, `WINDOW_UPDATE` çərçivə-çərçivə artırılmır.

Protokol seçilərkən:

- Düz yazı + `H2PriorKnowledge`: `TcpStream`-i birbaşa böl, HTTP/2 öncədan bilik göndər.
- Düz yazı + digər siyasət: HTTP/1.1 istifadə et.
- TLS: əl sıxışması tamamlandıqdan sonra ALPN oxunur; `h2` razılaşdırıldıqda TLS axını bölünərək HTTP/2-yə keçilir; `H2PriorKnowledge` strategiyası `h2` razılaşdırmadıqda birbaşa protokol xətası qaytarılır, digər strategiyalar isə HTTP/1.1-ə geri qayıdır.

URL sahibindən IPv4 və ya IPv6 literal olduqda birbaşa bağlanılır, DNS sorğusu aparılmır; digər sahiblər RFC 8305-un Happy Eyeballs v2 ilə işlənir: AAAA və A paralel sorğulanır, ailələr arası çalçaq sıralanır, hər 250 millisaniyədə növbəti bağlantı başlatılır, ilk uğur qazanan qalır və qalan cəhdlər ləğv olunur. Bir ailənin sorğusunun uğursuz olması və ya boşluğu digər ailəni tutmır.

Yönəndirmə defolt ən çox 5 skok; 301, 302, 303, 307, 308 dəstəklənir. 303 və 301/302-nin idempotent olmayan istəkləri `GET`-ə çevrilir və istək bədənii atılır, eyni vaxt bu bədən təsvir edən sahələr silinir; 307/308 metod və təkrar oynadıla bilən istək bədənini saxlayır, oynadıla bilmədikdə cavab olduğu kimi qaytarılır. Nisbi `Location` RFC 3986 ilə birləşdirilir; `#fragment` kimi yalnız parça referansları cari yol və sorğu zəncirini saxlayır, qaynaqarası yönəndirmələr `authorization`, `cookie`, `proxy-authorization` və köhnə `host` sahələrini silir. Skok sayı tükəndikdə `ReqError::TooManyRedirect` qaytarılır; `with_max_redirect` 0-ə qoyulsa yönəndirmə izlənilmir, birbaşa `3xx` cavab qaytarılır.

## Fayl quruluşu

- `src/client/`: müştəri, qurucu, sorğu və cavab, default müştəri və protokol yönləndirməsi. Məsuliyyətə görə `mod.rs` (müştəri nüvəsi və protokol yönləndirməsi), `builder.rs` (müştəri siyasəti və TLS konfiqurasiyası), `h2_pool.rs` (multiplexing bağlantı cədvəli və boşda təmizləmə), `request.rs` (sorğu modeli və qurucu), `response.rs` (cavab başlıqları və axımlı cavab bədən), `conn.rs` (ötürmə və bağlantı icarəsi), `redirect.rs` (redirect təkrarı), `default.rs` (üçün-yerli default müştəri) kimi bölmələrə ayrılmışdır.
- `src/mid.rs`: `AsyncFn` vasitəçisi, `Next`, `pipe`, `Middleware` və təkrar sınama, zaman aşımı, başlıq ineksiyası.
- `src/auth.rs`: URL təhlili və 24 bayt daxilinə gömülən authority.
- `src/pool/`: sahə və ümumi həcmə görə idarə olunan boş bağlantı havuzu və qaytarma hook-ları; `mod.rs` (siyasət), `inner.rs` (sahə cədvəli və LRU yığılması), `lease.rs` (havuz əməliyyat məlumatı və icarə), `reclaim.rs` (qaytarma hook-u) kimi bölmələrə ayrılmışdır.
- `src/h1/`: HTTP/1.1 başlıq görünüşü, bloklar oxuma və sorğu kodlaşdırma; `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` kimi bölmələrə ayrılmışdır; ümumi qrammatika və oxu pəncərəsi `hio_http1`-dən gəlir, `scan.rs` yalnız HTTP/1.1 xüsusi incə qabığını saxlayır.
- `src/h2/`: HTTP/2 müştəri multiplexing, ikitərəfli axın idarəetməsi, axın vəziyyət mexanizmi və bağlantı girişi; `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` kimi bölmələrə ayrılmışdır; çərçivə kodlaşdırma/dekodlaşdırma və sabitlər `hio_h2::frame`-dən gəlir.
- `src/error.rs`: bərq `ReqError`; asılılıq səhvləri şffaf ötürülür.
- `tests/client.rs`: HTTP/1.1, HTTP/2, fayl yükləmə, yönəndirmə, JSON, vasitəçilər, defolt müştəri və TLS uc-ucdan halları.
- `tests/read_timeout.rs`: oxuma boşda kevirə çatma, yavaş axın sıfırlanması, iri paket bədəninin kəsilməsi, redirect irsiyyəti və HTTP/2 multiplexing zombi bağlantıların qovulması halları。
- `tests/h1.rs`: HTTP/1.1 paket skanlama və başlıq təhlil halları。
- `tests/h2.rs`: HPACK kodlaşdırma-dekodlaşdırma, çərçivə vəziyyət mexanizmi, axın nəzarəti, ləğv və oyatma qayıtma halları.
- `tests/pool.rs`: bağlantı havuzu icarəsi, sahə limiti və qaytarma halları。
- `tests/miri_mem.rs`: ləğv, yarı paket təkrar sınama, yüzlərlə axın ləğvi, toplayıcı sıfır qayıtması və min bağlantı sıxlıq auditi.

## Testlər

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`-in simulyasiya hissəsi Miri-nin Tree Borrows və qatı mənşə yoxlaması altında işləyir; real loopback hissəsi Linux və macOS-da min keep-alive bağlantısı yaradır, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` və `kb_per_conn` çap edir, təsvirci sayının başlanğıc nöqtəyə qayıtdığını təsdiqləyir. Linux-da `ktls` aktivdir və kernel `tls` modulunu yükləyibsə, `ktls_cnt` 1000, `user_tls_size` 0 olmalıdır; əks halda istifadəçi sahəsi TLS-ə qaytarılır, hər bağlantı 2 KB-dan az tutum tələb edir.

## Performans qiymətləndirmə təfərrüatları

${ ./bench/detail.md }
