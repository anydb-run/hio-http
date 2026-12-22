# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) aktarım katmanına dayalı olarak uygulanan HTTP/3 ve QPACK.

Crate, RFC 9114 çerçevelerini, kontrol akışlarını ve çift yönlü istek akışlarını; ayrıca RFC 9204 QPACK'ın statik tablosunu ve aynı bağlantı içindeki tüm istekler tarafından paylaşılan sınırlı dinamik tabloyu uygular. Her bağlantı yalnızca bir QUIC bağlantısı kullanır, tüm akışlar ait oldukları çekirdek üzerinde kalır ve istek yolunda `Arc`, kilit, `dyn` nesnesi veya kutulanmış future bulunmaz.

## Performans Değerlendirmesi

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) çift yığın sunucusu aracılığıyla uçtan uca karşılaştırma yapılır. Yerel makinede çalıştırılmış olup terminaldeki değerlerin tümü gerçek ölçümlerdir:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Temel Özellikler

- RFC 9114'ün `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ve `MAX_PUSH_ID` çerçevelerini uygular.
- Kontrol akışının ilk çerçevesi zorunlu olarak `SETTINGS` olmalıdır; tekrarlanan kritik tek yönlü akışlar reddedilir ve yeni istekler `GOAWAY` içindeki akış numarasına göre reddedilir.
- İstemci hiçbir zaman `MAX_PUSH_ID` bildirmez; bir `PUSH_PROMISE` aldığında veya bir itme akışı geldiğinde bağlantıyı `H3_ID_ERROR` ile kapatır; sunucu bir `PUSH_PROMISE` aldığında ise `H3_FRAME_UNEXPECTED` ile reddeder.
- Bilinmeyen çerçeve türleri, GREASE çerçeve türleri ve bilinmeyen ayar öğeleri güvenli bir şekilde göz ardı edilir; HTTP/2'de ayrılmış olan çerçeve numaraları `H3_FRAME_UNEXPECTED` ile reddedilir.
- QPACK statik tablosu, önek tamsayıları, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) aracılığıyla paylaşılan Huffman dizgileri, kodlayıcı ve kod çözücünün tek yönlü akışları, dinamik tabloya ekleme, kopyalama, döngüsel yer değiştirme, bölüm onayı, akış iptali ve ekleme sayacının artırılması. Huffman olmayan uzun alan adları ve alan değerleri doğrudan HEADERS çerçeve arabelleğine referans verilir ve artık alan bazında kopyalanmaz.
- Alan bölümleri için gereken ekleme sayacına henüz ulaşılmadığında karşı tarafın kodlayıcı akışı beklenir; girdiler ulaştığı anda derhal çözümlenir ve önceden bildirilmiş engelleme akışı üst sınırı ile sınırlı kalır.
- Kodlayıcı, segment onayı üzerine alınan ekleme sayısını ilerletir; bu sayıya dinamik tablo giriş penceresi eklendiğinde kapasite dolduğunda dinamik tabloya ekleme yapmayı durdurur. Required Insert Count, karşı taraf tarafından sarmalanma değeri olarak okunmaz.
- Sunucu ve istemci bağlantı türleri istek başlıkları, akışlı istek gövdeleri, trailer'lar, akışlı yanıtlar ve `GOAWAY` sağlar.
- Sunucu, her istek akışı için istek başlıklarını ayrı ayrı ayrıştırır; yavaş istek başlıkları daha sonra kabul edilen akışları engellemez.
- Okunmamış istek veya yanıt gövdeleri atıldığında karşı tarafa `STOP_SENDING` gönderilir ve akış ile bağlantı akış kontrol kotası serbest bırakılır.
- `read_timeout` yalnızca tek yönlü akış el sıkışmasını ve istek veya yanıt akışının tek bir okuma işlemini sınırlar; kurulmuş kontrol akışları ve QPACK akışları uzun süre sessiz kalabilir, bu nedenle bu ayar bağlantı boşta kalma zaman aşımı değildir.
- `head_timeout`, bir başlığın tamamının okunmaya başlandığı andan (ilk baytın beklenmesi dahil) alanların çözümlendiği ana kadar geçen toplam süreyi sınırlar; QPACK engelleme bekleme süresini de içerir. Yavaş veya engellenmiş başlıklar başlık görevini uzun süre işgal etmez; gövde okuma işlemi ise yalnızca `read_timeout` ile sınırlıdır.
- Yanıt yazılırken bir sonraki bloğun beklenmesi sırasında karşı tarafın `STOP_SENDING` mesajı da dinlenir; akış iptal edildiğinde üretici derhal uyarılarak çıkış yapar.
- İstek başlıkları RFC 9114'e göre doğrulanır: başlık adları küçük harfli olmalı, alan değerleri SP veya HTAB ile başlamamalı veya bitmemelidir, takma ad başlıklar normal alanlardan önce gelmeli, takma ad başlıkları tekrarlanmamalı, uçtan uca alanlar yasaklanmalı ve `content-length` kontrol edilmelidir.

## Kullanım

Tam çalışır örnek için `examples/echo.rs` dosyasına bakınız: bu örnek, kendi kendini imzalayan bir QUIC uç noktası başlatır, bir isteği işler ve yanıtı yazdırır.

Sunucu, QUIC el sıkışması tamamlandıktan sonra:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

İstemci:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

QUIC'in TLS yapılandırması `alpn_protocols` içinde `hio_h3::ALPN_H3` değerini listelemelidir.

## Arayüzler

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Karşı tarafın `SETTINGS` çerçevesindeki ayarları.
- `QpackEncoder` ve `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ve `static_entry`: Dinamik tablo ve RFC statik girdileri.
- `HeaderField`, `RequestHead`, `ResponseHead` ve `validate_field`: Çözülen başlık türleri ve alan sözdizimi doğrulaması.
- `response_from_field` ve `trailer_from_field`: Yanıt başlık segmenti ile trailer segmenti ayrıştırılır; her alan yalnızca bir kez sözdizimi taramasından geçirilir ve `content-length` de aynı tarama sırasında ayrıştırılır.
- `Error`, `Result`, `code` ve `ALPN_H3`: Hata türleri ve protokol sabitleri.
