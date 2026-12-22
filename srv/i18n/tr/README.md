# hio_srv

hio'nun HTTP sunucusu; varsayılan olarak HTTP/1.1 sunar ve özellikler aracılığıyla HTTP/2 ile HTTP/3'ü etkinleştirebilir.

İstek başlıkları okuma penceresi içinde yerinde ayrıştırılır; yönlendirme ve ara katmanlar derleme zamanında genetik tipe birleştirilir; yanıtlar tek seferlik tamponlama ve akışlı gönderimi destekler. Her bağlantı onu kabul eden çekirdekte kalır; istek yolunda `Arc`, kilit, `dyn` nesnesi veya kutulanmış future bulunmaz.

## Temel özellikler

- Sıfır kopyalamalı istek başlığı ayrıştırma: Alan adları ve değerleri, okuma penceresi içindeki bayt aralıklarıdır ve `String` olarak kopyalanmaz; SIMD tarama, RFC 9110 token tablosu ve chunked kod çözme `hio_http1`'den gelir ve istemciyle aynı güvenlik çekirdeğini paylaşır.
- Katı istek kaçakçılığı önleme: `Content-Length` ile `Transfer-Encoding`'in bir arada bulunmasını, yinelenen uzunlukları, obs-fold'u ve kontrol karakterlerini reddeder; istek başlığı boyutuyla alan adının sayısını sınırlar.
- Boş istek gövdesi, `Content-Length` ve `Transfer-Encoding: chunked` istek gövdelerini destekler; hepsini standart biçimde `LocalBuf`'a kod çözer.
- `H1Conn`, istek gövdesini tek bir `LocalBuf`'a okuyabilir ya da parça parça üretebilir; `Router` yolu dağıtımdan önce istek gövdesini tamamen toplar ve işleme fonksiyonuna aktarılan içerik her zaman tamamdır.
- Yanıtlar tek seferlik tamponlama ve parçalı akışlı gönderimi destekler; akışlı gönderim tutamacı `ChunkTx`'tir.
- Yanıt sıkıştırması varsayılan olarak etkinleştirilmiştir (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 ve HTTP/3 aynı karar mekanizmasını paylaşır, kodlayıcılar çekirdek düzeyinde yeniden kullanılır, `Vary: Accept-Encoding` otomatik olarak eklenir, güçlü `ETag` zayıflatılır ve akışlı yanıtlar anında gönderilir.
- `Content-Encoding` içeren istek gövdeleri varsayılan olarak çözümlenir; 8 MiB pencere ve `SrvCfg::max_body_len` olmak üzere çift sınırlama uygulanır ve başarısızlık durumunda sırasıyla `415`, `413` veya `400` döndürülür.
- `StreamBody::deferred` ve `ChunkTx::write_head`, yanıt başlıklarının geciktirilerek gönderilmesini destekler; senkronize `ChunkTx::release_head` ise `Drop` koruyucuları için kullanılır ve her ikisi de üst katmanda başlık yazma bariyeri uygulamasına olanak tanır.
- Bağlantıya yazma başarısız olduğunda kanal derhal kapatılır ve `ChunkTx` gönderimi hemen hata verir; `ChunkTx::closed`, üst akış görevlerini zamanında iptal etmek için yazma tarafının kapatılma bildirimini bekleme amacıyla askıya alınabilir.
- `StreamBody::on_done` ve `Response::on_stream_done` ile akış sonu geri çağırmaları kaydedilir; akış normal şekilde tamamlandığında, karşı taraf tarafından kesildiğinde veya yazma hatası oluştuğunda nihai durum, yazılan bayt sayısı ve `StreamOutcome` alınır; birden fazla geri çağrıma kaydedildiğinde sırayla zincirleme olarak yürütülür.
- Sunucu, `hio_srv::conn` günlükleme hedefi aracılığıyla bağlantı düzeyindeki el sıkışma, başlık ayrıştırma zaman aşımı ve protokol çerçeveleme hatalarını kaydeder.
- Genetik `Router`; `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` ve `layer` işlemlerini destekler.
- İsteğe bağlı `tls` özelliği; sunucu el sıkışmasını `hio_tls` temelinde gerçekleştirir.
- İsteğe bağlı `h2` özelliği; HTTP/2 sunucusu sunar: HPACK, çoklu akış, akış kontrolü, `PRIORITY` ayrıştırma, `PING`, `RST_STREAM` ve `GOAWAY`.
- İsteğe bağlı `h3` özelliği; `hio_quic` temelinde HTTP/3 sunucusu sunar: RFC 9114 çerçeveleri, RFC 9204 QPACK, aynı portta TCP ve UDP çift yığın dinlemesi ve `Alt-Svc` keşfi. Bu özellik kapatıldığında hiçbir HTTP/3 veya QUIC kodu derlenmez.
- TLS bağlantıları ALPN'e göre dağıtılır; düz metin bağlantıları önce h2c bağlantı önsözünü algılar ve HTTP/1.1 istekleri önsözü beklemeden HTTP/1.1 ayrıştırıcısına aktarılabilir.
- HTTP/2 akışlı yanıtlar `ChunkTx` ve geciktirilmiş başlık bariyerini kullanmaya devam eder; akış kontrolü ile geri basınç desteği sunar. Karşı taraf akışı sıfırladığında iş tarafı derhal durdurulur.
- `hio_signal::ShutdownFlag` ve `watch_ctrl_c` tarafından sağlanan Ctrl+C/SIGTERM kilitleri sayesinde zarif bir şekilde durdurulur; bekleyen bağlantıların boşaltma penceresi içinde sonlanmasını bekler.

## Kullanım

Aşağıdaki örnek `examples/hello.rs` dosyasına karşılık gelir.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Bu crate yalnızca açık olarak alıcı güdümlü `Server::on` ve `Server::with_listener` yöntemlerini sunar. Mevcut çalışma zamanını otomatik olarak alan `bind` ve `with_ctrl_c` yöntemleri, protokol paketinin yüze ters bağımlılık oluşturmasını önlemek için [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) yüzeyi tarafından sağlanır.

## Arayüzler

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3`'ün QUIC uç noktası ve QPACK tablosu parametreleri, bağlantı üst sınırı ve zaman aşımları `SrvCfg`'den alınır.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; `SrvCfg::with_compress` aracılığıyla yüklenir.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; yönlendirme düzeyinde bir sıkıştırma politikası katmanıdır. Belirli bir alt ağacın sıkıştırma yapılandırmasını geçersiz kılabilir veya özel `Codec`'lerden oluşan statik bir `CodecStack` bağlayabilir.
- `StreamBody`, `ChunkTx` ve tamamlama geri çağırmaları: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; başlıkların gecikmeli gönderimi öncesinde `header`, `set_cookie` ve `set_status` çağrılabilmeye devam edilir; akış sona erdiğinde geri çağırmaya `StreamDone` ve `StreamOutcome` iletilir.
- `Layer` ve `Service`: Ara katman sözleşmesi; iç katman hizmetini değer bazında sarmalar.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: İstek başlığı ve istek gövdesi üst sınırları, kalıcı bağlantılar, tek okuma zaman aşımı, tüm başlıklar için toplam bütçe, boşaltma penceresi, `with_max_stream_limit` ve `with_compress`; `with_head_timeout`, `head_timeout` tüm başlık bütçesini belirler ve TLS el sıkışmasını, düz metin HTTP/2 keşfini, el sıkışma sonrası prefiksini ve ilk başlık baytından tam isteğe kadar olan süreci sınırlar; HTTP/3'te bir istek başlığı da aynı bütçe kısıtlamasına tabidir; kurulmuş bağlantılardaki keep-alive boşta bekleme süresi yalnızca `read_timeout` ile sınırlıdır.
## Dosya düzeni

- `src/server.rs`: `Server` bağlama, dinleme, zarif durdurma ve protokol dağıtımı.
- `src/router.rs`, `src/layer.rs`: Genetik yönlendirme, yöntem eşleştirme ve ara katmanlar.
- `src/ctx.rs`, `src/body.rs` ve `src/http.rs`: istek bağlamı, istek gövdesi ve HTTP sürümü gibi ortak türler.
- `src/compress.rs`, `src/compress_layer.rs`: Sıkıştırma kararları, kodlayıcı havuzu ve yönlendirme düzeyindeki politika katmanı.
- `src/response.rs` ve `src/write.rs`: tamponlanmış yanıtlar, `StreamBody`, `ChunkTx` ve başlık yazma bariyeri.
- `src/h1/`: HTTP/1.1 bağlantıları ve başlık görünümleri; çerçeveleme grameri, alan ayrıştırma ve chunked kod çözme `hio_http1`'den alınmıştır, `scan.rs` yalnızca sunucu tarafına özgü kısımları korur.
- `src/h2/`: HTTP/2 bağlantıları ve akış tabloları; `conn/` bölümü dağıtım, çerçeve, yaşam döngüsü, pompa ve duruma göre ayrılmıştır.
- `src/h3/`: HTTP/3 başlık görünümleri ve yazma korojinleri.

## Sıkıştırma

`compress` özelliği varsayılan olarak etkindir. Her yanıt, `Accept-Encoding` aracılığıyla sunucu tercihlerine göre `zstd`, `br` veya `gzip` kodlamalarından biri üzerinde müzakere edilir; `min_len` değerinden küçük yanıtlar, zaten kodlanmış olanlar, aralık yanıtları, kendisi zaten sıkıştırılmış bir formatta olan medya türleri ve `no_compress` olarak işaretlenmiş yanıtlar düz metin olarak bırakılır. Yanıt içerik müzakeresine girirse (devre dışı değilse, tercih listesi boş değilse, `min_len` değerine ulaştıysa ve durumu ile medya türü kodlanabilirse), istek bu kodlamayı belirtmiş olsun ya da sunucunun desteklediği bir kodlamaya denk gelmiş olsun, `Vary: Accept-Encoding` başlığı eklenir; `min_len` değerinden küçük yanıtlar, kodlanamayan medya türleri, `no_compress` ve `disabled()` durumunda bu başlık yazılmaz. Gerçek sıkıştırma sırasında güçlü `ETag` değerleri zayıflatılır.

`CompressLayer` yalnızca belirli bir alt ağacın politikasını değiştirir: `CompressCfg::disabled()` sıkıştırmayı devre dışı bırakır ve artık `Vary: Accept-Encoding` göndermez; `min_len`, `pref_li` ve kodlama parametreleri sunucu yapılandırmasını geçersiz kılar. `with_stack`, özel bir `CodecStack` bağlar; bu katman ilgili kodlamayı müzakere eder, tamponlanmış ve akışlı yanıtları kendi başına kodlar, güçlü `ETag` değerlerini zayıflatır ve yanıtı işaretler; yazma hattında mevcut bir kodlama tespit edilirse atlanır ve ikinci kez sıkıştırma yapılmaz. İstemci bu kodlamayı kabul etmediğinde ve yanıt düz metin olarak bırakıldığında yine de `Vary: Accept-Encoding` yazılır. Gecikmeli başlıklar serbest bırakılmadan önce durum ve başlıklar açısından değiştirilebildiğinden, özel kodlayıcılar bunları olduğu gibi geçirir: `Content-Encoding` yazılmaz, `Vary` yazılmaz ve `ETag` zayıflatılmaz.

Tamponlanmış yanıtlar bütün olarak sıkıştırılır; sıkıştırılmış hali orijinalinden küçük değilse orijinal metne geri dönülür. Akışlı yanıtlarda her bir parça alındığında kanal boşaltılır, kodlayıcı çalıştırılır ve anında yazılır; küçük parçalar dahili tamponun dolmasını beklemez. Gecikmeli başlık akışları, gönderen tarafın tamamını kapattığında tek bir bloğa birleştirilir ve kesin `Content-Length` değeri yazılır.

`Content-Encoding` içeren istek gövdeleri, `Ctx::body()`'e girmeden önce çözümlenir. En fazla iki katman kabul edilir ve ters sırada çözümlenir; belirtilen pencere 8 MiB'i geçemez ve çözülerek elde edilen çıktı `SrvCfg::max_body_len` değerini aşamaz. Bilinmeyen veya çok iç içe geçmiş kodlamalar `415` döndürür, sınırları aşan genişletmeler `413` döndürür ve bozuk çerçeveler `400` döndürür; HTTP/1.1'de hata oluştuğunda bağlantı kapatılırken, HTTP/2 ve HTTP/3'te yalnızca mevcut akış sıfırlanır.

## TLS

`tls` özelliği etkinleştirildiğinde `hio_tls::TlsAcceptor`, `Server::with_tls`'ye aktarılır. Etkinleştirilmediğinde TLS bağımlılığı dahil edilmez.

## HTTP/2

`h2` özelliği etkinleştirilir. Varsayılan derleme yine yalnızca HTTP/1.1'i içerir; özellik etkinleştirilmediğinde herhangi bir bağımlılık eklenmez.

TLS bağlantıları ALPN'e göre dağıtılır: `h2` müzakere edildiyse HTTP/2 bağlantısına, `http/1.1` müzakere edildiyse veya protokol müzakere edilmediyse HTTP/1.1'e geçilir; diğer protokoller doğrudan kapatılır. Sunucu, desteklenen protokoller listesini yerleşik sabitlerle bildirir:

```rust
// rustls sunucu yapılandırması, bu hizmetin desteklediği ALPN protokollerini listeler.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Şifrelenmemiş bağlantılar HTTP/2 bağlantı önsözünü bayt bayt denetler ve ilk uyuşmazlıkta durur; bu nedenle kısa HTTP/1.1 istekleri, sonraki baytları beklemeden HTTP/1.1 ayrıştırıcısına iletilir. Denetim sırasında okunan baytlar bu ayrıştırıcıya olduğu gibi yeniden oynatılır.

İşleyici fonksiyonlar HTTP/2 isteklerinde `Version::Http2` okuduğunda aynı `Ctx`, `Router`, `Response`, `StreamBody` ve `ChunkTx` setini kullanmaya devam eder. Tamponlanmış yanıtlar bir `HEADERS` çerçevesi ve akış kontrolüne tabi `DATA` çerçeveleri olarak kodlanır; akışlı yanıtlar başlıklar gönderilmeden önce gecikmeli başlık bariyerine uyar, ardından karşı tarafın çerçeve boyutuna ve hem bağlantı hem de akış düzeyindeki gönderme pencerelerine göre her veri bloğu parçalanır. Karşı taraf `RST_STREAM` gönderdiğinde ilgili akış derhal durdurulur ve iş tarafının bir sonraki `ChunkTx::send` çağrısı `StreamClosed` döndürür. `SrvCfg::with_max_stream_limit`, dışarıya duyurulan eşzamanlı akış üst sınırını ayarlar.

Kapatma sırasında bağlantı, ilk reddedilen akış numarasını taşıyan bir `GOAWAY` gönderir, yeni akışları reddeder ve kabul edilmiş akışların tamamlanmasını bekler. Akış tablosu boşaltıldığında veya boşaltma penceresinin süresi dolduğunda bağlantı kapatılır.

## HTTP/3

`h3` özelliği etkinleştirildiğinde QUIC aktarımı ve HTTP/3 protokol yığınına erişim sağlanır; etkinleştirilmediğinde derlemeye herhangi bir HTTP/3 veya QUIC kodu dahil edilmez.

`Server::serve_h3`, TCP dinleyicisiyle aynı adreste bir UDP soketi bağlar ve her iki aktarım türünü eşzamanlı olarak çalıştırır. HTTP/1.1 ve HTTP/2 bağlantıları TCP üzerinden, QUIC bağlantıları UDP üzerinden ilerler ve HTTP/3 istek akışlarına dönüştürülür. Her iki aktarım türü aynı `Router`, aynı kapatma anahtarı ve aynı `Ctx`, `Response`, `StreamBody` ile `ChunkTx` setini paylaşır: işleyici fonksiyonlar `Version::Http3` okuduğunda geri kalan davranış HTTP/1.1 ve HTTP/2 ile tamamen aynıdır. Gecikmeli yanıt başlıkları ve akışlı yanıt gövdeleri, aynı başlık yazma bariyeri ve iptal anlambilimini kullanmaya devam eder.

Herhangi bir döngü sonlandığında `serve_h3`, diğer aktarımları durdurur ve sonlanmaya neden olan hatayı döndürür. Normal kapatma ve QUIC boşaltma tamamlandığında `Ok` döndürülür.

QUIC'in TLS yapılandırması `hio_h3::ALPN_H3`'ü listelemelidir. İstemciler `Alt-Svc` aracılığıyla uç noktayı öğrendikten sonra aynı porta UDP üzerinden bağlanır.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` ve `Response::with_alt_svc`, HTTP/1.1, HTTP/2 ve HTTP/3 yanıtlarına `Alt-Svc: h3=":PORT"; ma=86400` ekler. Yanıt zaten bir `alt-svc` alanı içeriyorsa orijinal değer korunur; port 0 ise bu alan göz ardı edilir. QUIC bir ters proxy tarafından sonlandırılıyorsa, proxy'nin kendi portu aktarılabilir.

İstemci yanıt akışına `STOP_SENDING` gönderdiğinde HTTP/3 yazma korutini derhal uyanır. Yazma korutini yanıt gövdesi alıcısını atar; iş tarafındaki bir sonraki `ChunkTx::send` çağrısı hemen `StreamClosed` döndürür, akışlı RPC üreteci asla tamamlanmayacak bir isteği beklemek zorunda kalmaz.

Sıcak yeniden başlatma sırasında QUIC uç noktası, sunucu tarafından dağıtılan DCID'ye nesil ve çekirdek numarasını kodlar. eBPF `SK_REUSEPORT` programı eski nesle ait kısa başlıklı paketleri anahtarını elinde tutan sokete geri yönlendirirken; yeni Initial paketleri mevcut nesle uyar. Kapatma anahtarı tetiklendikten sonra eski uç nokta, ilk reddedilen akış numarasıyla `GOAWAY` göndererek yeni istekleri reddeder, kabul edilmiş tüm akışlara hizmet vermeye devam eder ve uç nokta boşaldıktan sonra çıkış yapar.
