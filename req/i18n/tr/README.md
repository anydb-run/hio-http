# hio_req

hio'nun iş parçacığına özgü HTTP istemcisi.

URL ile bağlantı havuzunu, HTTP/1.1 mesajlarını, HTTP/2 çoklu demlemeyi, HPACK'ı, DNS'i, TLS'i ve JSON'u aynı katmanda birleştirir; ancak her bileşen birbirinden bağımsızdır: Her bağlantı yalnızca tek bir çekirdeğe aittir, durum `Rc`, `RefCell` ve `Cell` ile yönetilir; sıcak yolda kilit ve atomik işlem yoktur.

Üst katman, yaygın istemcilerde olduğu gibi `get`, `post` ve `.await` yazabilir; alt katman hâlâ tek-çekirdek bağlantı havuzunu ve çoklu demleme bağlantılarını yeniden kullanır; ara katmanlar Rust 2024'ün `AsyncFn`'i ile birleştirilir, tüm zincir derleme zamanında monomorfize edilir ve `Box<dyn ...>` üretmez.

## Performans değerlendirmesi

${ ./bench.md }

## Temel Özellikler

- Tek-çekirdek ve kilit yok: Bağlantı havuzu, akış tablosu ve bant genişliği pencereleri thread sahipliğine göre modellenir; çekirdekler arasında paylaşılmaz.
- Bağlantı yeniden kullanımı: HTTP/1.1 boşta bekleyen bağlantılar site bazında geri alınır; `keep-alive` yanıtları tamamen tüketildikten sonra otomatik olarak havuza döner; HTTP/2 bağlantıları site bazında kalıcıdır ve yeniden kullanılır.
- Otomatik protokol müzakeresi: TLS, `AlpnPolicy`'ye göre `h2` ve `http/1.1` sunar; el sıkışma sonrası `alpn_protocol`'a göre çoklu demleme veya mesaj bağlantısı seçilir; düz metinde HTTP/2 önbilgisi doğrudan kullanılabilir.
- Sıfır kopya yükleme: `.body_file(file, offset, len)`, düz metin veya çekirdek devralma bağlantılarında `send_file` üzerinden ilerler; kullanıcı uzayı TLS'te otomatik olarak şifreli okuma/yazmaya düşer; kayıt koruması asla atlanmaz.
- Sıfır kopya indirme: HTTP/2'nin `chunk_managed`'i havuzlanmış çerçeve bloklarını doğrudan döndürür; HTTP/1.1 bağlantıdan okuma penceresini bir kez kopyaladıktan sonra hemen pencereyi iade eder.
- Monomorfize edilmiş ara katmanlar: `AsyncFn`, `Next`, `pipe` ve `Middleware` sıfır kutulama boru hattı oluşturur; yeniden deneme, zaman aşımı ve kimlik doğrulama başlıkları derleme zamanında satır içi uygulanır.
- Katı mesaj koruması: Çatışan `Content-Length`, `Transfer-Encoding` ile `Content-Length`'in bir arada bulunması, obs-fold gibi istek gizli gönderim (request smuggling) riskleri reddedilir.
- İsteğe bağlı JSON: `sonic-rs`, yalnızca `json` özelliği etkinleştirildiğinde eklenir; varsayılan derlemede JSON bağımlılığı yoktur.
- Varsayılan İçerik Müzakeresi ve Akışlı Sıkıştırma Çözümü: Çağırıcı `accept-encoding` başlığını açıkça belirtmediğinde ve `Range`/`HEAD` kullanmadığında otomatik olarak `zstd, br, gzip` gönderilir; yanıt gövdesi `chunk_managed`, `into_buf` ve `json` içinde artımlı olarak çözümlenir; `auto_decompress(false)` orijinal sıkıştırılmış baytları korur, çözümleme başarısız olursa bağlantı zehirlenir ve havuza geri dönmez. `compress` özelliği varsayılan olarak etkindir.

## Kullanım ve arayüzler

Aşağıdaki örnek `examples/req_basic.rs` dosyasına karşılık gelir; deterministik simülasyon arka ucu üzerinde keep-alive sunucusunu başlatır ve sırasıyla yeniden deneme ara katmanını, kimlik doğrulama başlığı ara katmanını, thread-local `get`/`post`'ı ve `into_buf`'u gösterir.

```rust
//! Deterministik simülasyon arka ucunda çalışan HTTP/1.1 demo.
//!
//! Program önce süreç içi keep-alive sunucusunu başlatır, ilk yanıtı bilinçli olarak kesintiye uğratarak yeniden deneme ara katmanına iş verir,
//! ardından sırayla tipli istemci ve thread-local yardımcı işlevler üzerinden istek gönderir.
//! Gerçek soketlere hiç dokunulmadığından herhangi bir platformda anında tamamlanır.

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

/// Demo sunucunun tek okuma işleminde alabileceği maksimum bayt sayısı.
const READ_CHUNK: usize = 4096;

/// Bağlantı normal olduğunda sunucunun döndürdüğü yanıt gövdesi.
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

    // İlk istek kesik yanıtla karşılaşır; yeniden deneme ara katmanı yeni bir bağlantı açarak başarılı olur.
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

    // Başlık ara katmanı sıradan isteklere bir alan enjekte eder.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Yardımcı yol, thread-local varsayılan istemciyi kullanır.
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

    // Ara katman yapılandırıcısı sıradan bir değerdir; bu satır yalnızca istemci tutulmadan başlık yardımcı değeri oluşturulabileceğini gösterir.
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf`'e daha fazla bayt okumaya devam eder; giriş bittiğinde `false` döndürür.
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

/// Bir istek başlığını okur ve uzunluğunu döndürür.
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

/// Keep-alive istekleri işler; ilk yanıt bilinçli olarak kesiktir.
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

## Özellik kontrolü

Varsayılan olarak herhangi bir isteğe bağlı bağımlılık etkinleştirilmez.

- `json`: `sonic-rs` kodlama/çözme işlevini etkinleştirir; `.json_body()`, `Response::json()` ve `DefaultResponse::json()` eklenir.
- `tls`: `hio_tls`, `rustls` ve `webpki-roots` özelliklerini etkinleştirir; HTTPS, yerleşik Mozilla kök sertifikaları, ALPN müzakeresi, `ClientBuilder::with_tls_cfg` ve `with_root_cert` ekler.

kTLS için bağımsız bir `hio_req` özelliği yoktur; bu, bağımlılık grafiğindeki `hio_tls/ktls` tarafından belirlenir. `Client::ktls_conn_cnt()` ve `user_tls_size()`, boşta olan bağlantıların yükten arındırılma durumunu bildirir.

`Cargo.toml` bağımlılıklarında gerektiğinde etkinleştirin; örneğin JSON ve TLS'yi aynı anda etkinleştirmek için: `features = ["json", "tls"]`.

## İstemci

`ClientBuilder::new(driver)` bir sürücü alır ve derlendiğinde klonlanabilir bir `Client` üretir. Klonlama yalnızca bir atıf sayacı artırır; tüm sapalar bağlantı havuzunu, ayrıştırıcıyı ve TLS yapılandırmasını paylaşır.

`Client<D, C = SystemClock>` ve `ClientBuilder<D, C = SystemClock>` için saat bir jenerik parametredir ve varsayılan olarak sistem saati kullanılır.

Sık kullanılan yapılandırmalar:

- `with_timeout(Duration)`: İsteğin tamamı için varsayılan süre sınırı; `.timeout()` istek bazında geçersiz kılabilir.
- `with_read_timeout(Duration)`: tek bir okuma için boşta kalma zaman aşımı; varsayılan değeri `None`. TLS el sıkışması, yanıt başlıkları ve yanıt gövdesinin parçalı alımını kapsar; her veri alındığında zaman aşımı otomatik sıfırlanır. HTTP/2'de sessiz ölü bağlantılar otomatik kapatılıp havuzdan atılır. `.read_timeout()` isteğe göre geçersiz kılabilir.
- `with_pool_cfg(PoolCfg)`: Site bazında ve genel boşta bağlantı sınırı, boşta yaşama süresi.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` veya `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Varsayılan 5; 0'a ayarlanınca yönlendirmeler izlenmez.
- `with_resolver(Resolver)`: varsayılan DNS çözümleyicisini değiştirir (varsayılan olarak `load_system_cfg` üzerinden sistem DNS yapılandırması yüklenir).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: boşta kalma zaman damgası için kullanılan saati değiştirir ve oluşturucunun saat parametresini `C2` olarak ayarlar; deterministik testlerde simüle edilmiş bir sürücü geçilir.
- `with_tls_cfg(ClientConfig)`: çağırıcı tarafından oluşturulan tam rustls yapılandırmasını kullanır (yerleşik kök sertifikaları değiştirir); oluşturma sırasında `alpn_protocols` yine de geçersiz kılınır ve trafik anahtarı çıkarma etkinleştirilir.
- `with_root_cert(der)`: yerleşik Mozilla kök sertifikalarının (`webpki-roots`) üzerine ek olarak bir DER güven çapası ekler.

Varsayılan olarak yerleşik Mozilla kök sertifikaları (`webpki-roots`) etkinleştirilmiştir; yaygın HTTPS sitelerine doğrudan istek göndermek için ek yapılandırma gerekmez. Kendi imzalı veya özel CA sertifikası gerekiyorsa, `.with_root_cert(der)` çağrılarak güven çapası eklenebilir veya `.with_tls_cfg(cfg)` ile yapılandırma tamamen özelleştirilebilir.

```rust
// Kamu ağındaki HTTPS sitelerine yerleşik kök sertifikalarla doğrudan erişin; özel CA için güven çapası eklemek üzere .with_root_cert(der) çağrılabilir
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

`Client`, `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ve `request(method, url)` yöntemlerini sunar. `RequestBuilder<'a, D, C>`'nin tüm yöntemleri zincirlenebilirdir; URL ve alanlar, çağırıcının girdisini `Cow` ile borç alır:

- `header(name, value)`: bir alan ekler; alan adları standart olarak küçük harfe dönüştürülür. Alan adı ve değer `&str` olarak ödünç alınabilir; 8 adedi geçmeyen alanlar satır içi saklanır.
- `body_buf(impl IoBuf)`: Görünür öneki bellek gövdesi olarak kopyalar.
- `body_local(LocalBuf)`: Bellek gövdesini doğrudan devreder, kopyalamaz.
- `body_file(file, offset, len)`: Dosya aralığını istek gövdesi olarak kullanır.
- `timeout(Duration)`: Bu istek için süre sınırını geçersiz kılar.
- `read_timeout(Duration)`: bu isteğin okuma boşta kalma zaman aşımını geçersiz kılar.
- `json_body(&T)`: JSON gövdesi olarak dizileştirir ve içerik türünü ayarlar.
- `send()`: Varsayılan boru hattından gönderir.
- `send_with(mid)`: `Client::execute`'in dışına ek bir ara katman sarmalayıcısı ekler.
- `into_request()`: Yalnızca URL'yi ayrıştırır ve `Request` döndürür; özel servis birleşimleri için uygundur.

`Response` şunları açığa vurur:

- `status()`: `StatusCode` türündedir; `as_u16()` ve `reason()` ile okunabilir, `is_success()` / `is_bodyless()` ile kategorisi belirlenir.
- `header(name)`: Ada göre ilk alanı bulur; büyük/küçük harf duyarlı değildir.
- `header_li()`: tüm alanları satır sırasına göre dolaşan, sıfır bellek tahsisli yineleyici döndürür.
- `chunk_managed()`: Sonraki `LocalBuf` parçasını döndürür; bitince `None` döndürür.
- `into_buf()`: kalan yanıt gövdesini tek bir `LocalBuf` içinde birleştirir. Varsayılan istemci yanıtı zaten tam yanıt gövdesini içerir; bu durumda `into_buf()` senkron olarak arabelleği döndürür ve artık `Result` ile sarmalanmaz.
- `json::<T>()`: Kalan yanıt gövdesini JSON olarak çözer.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: sonraki yanıt gövdesi alımları için boşta kalma zaman aşımını okur veya dinamik olarak ayarlar.

İstek gövdesi, yöntem ve durum kodu türleri sırasıyla `Body`, `Method`, `StatusCode` ve `HeaderPair`'dir. `Method` ve `StatusCode`, `hio_http_base::vocab` modülünden gelir ve sunucuyla ortak bir kopyayı paylaşır. Özel yöntemler, RFC 9110'un token sözdizimine göre doğrulama yapan `custom_method(name)` ile oluşturulur; bu, yöntem varyantını ve orijinal token'ı döndürür. Oluşturucudaki `method(name)` yöntemi doğrudan değiştirir.

## Ara Katmanlar

Ara katmanlar `AsyncFn` üzerine inşa edilir: Hizmet herhangi bir `AsyncFn(Request) -> Result<Response>` iken, ara katman `AsyncFn(Request, Next<&S>) -> Result<Response>` biçimindedir. `pipe` ikisini birleştirir, `Middleware` birleşik sonucu sarmalamaya devam eder; tüm zincirde dinamik dağıtım yoktur.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Yapılandırma saklaması gereken ara katmanlar `Mid` ile uygulanır: `run` yöntemi dahili hizmeti genel (generic) parametre olarak alır, dolayısıyla yardımcı işlevler belirli bir hizmet türünü adlandırmak zorunda değildir; yine de tamamen monomorfize kalır.

- `retry_mid(RetryCfg)`: yalnızca idempotent yöntemleri yeniden dener; varsayılan olarak iki kez deneme yapar. `RetryCfg`, `with_max_retry`, `with_delay` ve `with_backoff` destekler; yerleşik koşullar `UnexpectedEof`, bağlantı sıfırlaması, bozuk boru hattı ve zaman aşımını kapsar. Yanıt gövdesi yeniden oynatılamayan istekler (örneğin açık bir dosya) yeniden denenmez.
- `timeout_mid(Duration)`: Tek denemenin süre sınırı; zaman aşımında `ReqError::Timeout` döndürür.
- `header_mid(name, value)`: Alan eksikse enjekte eder.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` enjekte eder.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ham `AsyncFn` ara katmanlarını, `Middleware::with_mid` ise `Mid` yapılandırıcılarını bağlar; ikisi zincirleme biçimde dönüşümlü olarak birleştirilebilir.

## Thread-Local Varsayılan İstemci

`install_default_client(client)` belirli bir istemciyi mevcut thread'e yerleştirir; `clear_default_client()` kaldırır. Sonraki adımlarda serbest işlevler doğrudan çağrılabilir, istemci açıkça tutulmak zorunda değildir:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Serbest fonksiyonlar arasında `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ve `request(method, url)` bulunur; bunlar `DefaultRequestBuilder` döndürür ve gönderildikten sonra `DefaultResponse` elde edilir. Varsayılan yuva, `thread_local! { LazyCell<RefCell<Option<...>>> }` ile saklanır ve kullanılmadığında bellek tahsis edilmez.

Bu yardımcı yol, belirli sürücü türünü silme (type erasure) gerektirdiğinden her çağrıda yerel bir future kutulanır; tipli `Client` ve tüm ara katman boru hattı sıfır kutulama ile kalır. İstemci yerleştirilmemişse gönderim `ReqError::NoDefaultClient` döndürür.

## Bağlantı Yeniden Kullanımı ve Protokol Müzakeresi

HTTP/1.1 bağlantıları site bazında `ConnPool`'e konulur. Yanıt gövdesi tamamen boşaltıldığında ve `keep-alive` etkin olduğunda, kiralama `mark_reusable` ile havuza geri döndürülür. İstek başlığında `Connection: close` varsa, yanıt kalıcı bağlantı belirtse bile bağlantı havuza geri döndürülmez; önceden atılan, protokol hatası veya zaman aşımı nedeniyle oluşan bağlantılar doğrudan kapatılır. Çalıştırıcı üzerindeki 1 Hz'lik geri kazanım kancası, süresi dolmuş boşta bağlantıları temizler. `Client::idle_conn_cnt()` ve `idle_site_cnt()` havuz durumunu gözlemlemek için kullanılabilir; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ve `driver` ise diğer gözlemleme noktalarıdır.

HTTP/2 bağlantıları, tek çekirdekli bir haritada site bazında saklanır; aynı bağlantı üzerindeki birden çok istek, her biri bağımsız bir `H2Stream` tutar. Bağlantı bir `GOAWAY` aldığında, aktarım başarısız olduğunda ya da kapatıldığında, bir sonraki arama bu bağlantıyı kaldırır ve gerekirse yenisini oluşturur; harita site sayısı için bir üst sınıra sahiptir, bu sınır aşılırsa önce kullanılamayan bağlantılar elenir. Eşzamanlı akış sayısı, RFC 9113 §5.1.2'ye uygun olarak kayıtlı akışlara göre sayılır: yerel tarafta `END_STREAM` gönderilmiş olan akışlar hâlâ half-closed sayılır ve karşı tarafın kontenjanını, yanıt yönü de kapanıncaya kadar işgal eder. `1xx` ara yanıtlar atılır ve eşzamanlılık sınırına dahil edilmez; `END_STREAM` taşıyan `1xx` yanıtları ile 8'den fazla `1xx` yanıtı, akış hatası olarak sıfırlanır; `te` başlığı yalnızca değeri `trailers` olduğunda iletilir, bağlantıyla ilgili diğer alanlar ağa geçirilmez. Kapatılmış bir akışa geç ulaşan `DATA` paketleri hâlâ bağlantı penceresine dahil edilir; bu paketlerin kontenjanı, normal alım yolundaki gibi yarım pencere büyüklüğünde toplu olarak iade edilir, kare kare `WINDOW_UPDATE` gönderilerek pencere boyutu şişirilmez.

Protokol seçimi sırasında:

- Düz metin + `H2PriorKnowledge`: `TcpStream` doğrudan ayrılır, HTTP/2 önbilgisi gönderilir.
- Düz metin + diğer politikalar: HTTP/1.1 kullanılır.
- TLS: El sıkışma tamamlandıktan sonra ALPN okunur; `h2` müzakere edilirse TLS akışı ayrıştırılarak HTTP/2'ye geçilir, `H2PriorKnowledge` ile `h2` müzakere edilemezse doğrudan protokol hatası döndürülür, diğer politikalar HTTP/1.1'e geri düşer.

URL ana makinesi IPv4 veya IPv6 literalıysa doğrudan bağlanılır, DNS sorgusu başlatılmaz; diğer ana makineler RFC 8305 Happy Eyeballs v2'ye göre işlenir: AAAA ve A paralel sorgulanır, aileye göre dönüşümlü sıralanır, 250 milisaniye aralıklarla sıradaki bağlantı başlatılır; ilk başarılı olan kazanır ve kalan denemeler iptal edilir. Bir ailenin sorgusunun başarısız olması veya boş dönmesi, diğer aileyi bekletmez.

Yönlendirmeler varsayılan olarak en fazla 5 atlamaya izin verir; 301, 302, 303, 307, 308 desteklenir. 303 ile 301/302'nin idempotent olmayan istekleri `GET`'e dönüştürülür ve istek gövdesi atılır; bu gövdesi tanımlayan alanlar silinir. 307/308 yöntem ve yeniden oynatılabilir gövdeyi korur; yeniden oynatılamıyorsa yanıt olduğu gibi döndürülür. Göreceli `Location` RFC 3986'ya göre birleştirilir; `#fragment` gibi yalnızca parça referansları mevcut yol ve sorgu dizesini korur; kaynak dışı yönlendirmeler `authorization`, `cookie`, `proxy-authorization` ve eski `host` alanlarını siler. Atrama sayısı tükenince `ReqError::TooManyRedirect` döndürülür; `with_max_redirect` 0'a ayarlanırsa yönlendirme izlenmez, doğrudan `3xx` yanıtı döndürülür.

## Dosya düzeni

- `src/client/`: istemci, oluşturucu, istek ve yanıtlar, varsayılan istemci ve protokol dağıtımı. Sorumluluklara göre `mod.rs` (istemci çekirdeği ve protokol dağıtımı), `builder.rs` (istemci politikaları ve TLS yapılandırması), `h2_pool.rs` (çoklayıcı bağlantı tablosu ve boşta bağlantı temizliği), `request.rs` (istek modeli ve oluşturucu), `response.rs` (yanıt başlıkları ve akışlı yanıt gövdesi), `conn.rs` (aktarım ve bağlantı kiralama), `redirect.rs` (yönlendirme yeniden oynatma), `default.rs` (iş parçacığı düzeyinde varsayılan istemci) modüllerine ayrılmıştır.
- `src/mid.rs`: `AsyncFn` ara katmanları, `Next`, `pipe`, `Middleware` ile yeniden deneme, zaman aşımı ve başlık enjeksiyonu.
- `src/auth.rs`: URL ayrıştırma ve 24 baytlık satır içi yetki (authority).
- `src/pool/`: site ve toplam kapasite bazında kontrol edilen boşta bağlantı havuzu ve geri kazanım kancaları; `mod.rs` (politikalar), `inner.rs` (site tablosu ve LRU yığını), `lease.rs` (havuz tanımlayıcıları ve kiralama), `reclaim.rs` (geri kazanım kancaları) modüllerine ayrılmıştır.
- `src/h1/`: HTTP/1.1 başlık görünümleri, parçalı okuma ve istek kodlaması; `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` modüllerine ayrılmıştır. Genel söz dizimi ve okuma penceresi `hio_http1` kütüphanesinden alınmıştır; `scan.rs` yalnızca HTTP/1.1'e özgü ince sarmalayıcıları barındırır.
- `src/h2/`: HTTP/2 istemci çoklayıcılığı, çift yönlü akış kontrolü, akış durum makinesi ve bağlantı giriş noktaları; `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` modüllerine ayrılmıştır. Çerçeve kodlama/çözme ve sabit değerler `hio_h2::frame` kütüphanesinden alınmıştır.
- `src/error.rs`: Birleşik `ReqError`; bağımlılık hataları saydam biçimde ileri aktarılır.
- `tests/client.rs`: HTTP/1.1, HTTP/2, dosya yükleme, yönlendirme, JSON, ara katmanlar, varsayılan istemci ve TLS uçtan uca test vakaları.
- `tests/read_timeout.rs`: okuma boşta kalma zaman aşımı, yavaş akış sıfırlaması, büyük gövde kesilmesi, yönlendirme mirası ve HTTP/2 çoklayıcısındaki hayalet bağlantıların temizlenmesine yönelik test vakaları.
- `tests/h1.rs`: HTTP/1.1 mesaj tarama ve başlık ayrıştırma test vakaları.
- `tests/h2.rs`: HPACK kodlama/çözme, çerçeve durum makinesi, trafik kontrolü, iptal ve uyandırma regresyon vakaları.
- `tests/pool.rs`: bağlantı havuzu kiralama, site sayısı üst sınırı ve geri kazanım test vakaları.
- `tests/miri_mem.rs`: İptal, yarı paket yeniden deneme, yüz akış iptali, geri dönüşüm sıfırlama ve bin bağlantı yoğunluk denetimi.

## Testler

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` simülasyon kısmı Miri'nin Tree Borrows ve katı kaynak denetimi altında çalışır; gerçek döngü (loopback) kısmı Linux ve macOS üzerinde bin keep-alive bağlantısı kurar, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ve `kb_per_conn` değerlerini yazdırır ve tanımlayıcı (descriptor) sayısının başlangıca dönüp dönmediğini doğrular. Linux'ta `ktls` etkinleştirilmiş ve çekirdek `tls` modülünü yüklemişse, `ktls_cnt` 1000, `user_tls_size` 0 olmalıdır; aksi halde kullanıcı uzayı TLS'ine dönülür ve bağlantı başına kullanım 2 KB'nin altında kalır.

## Performans değerlendirme detayları

${ ./bench/detail.md }
