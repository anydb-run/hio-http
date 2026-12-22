# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ötürmə təbəqəsi əsasında həyata keçirilən HTTP/3 və QPACK.

crate RFC 9114-ün çərçivələrini, idarəetmə axınlarını və ikitərəfli sorğu axınlarını, həmçinin RFC 9204 QPACK-ın statik cədvəlini və eyni bağlantı daxilində bütün sorğuların ortaq istifadə etdiyi məhdud dinamik cədvəli həyata keçirir. Hər bağlantı yalnız bir QUIC bağlantısı tutur, bütün axınlar aid olduqları nüvədə qalır, sorğu yolunda isə `Arc`, kilidlər, `dyn` obyektləri və ya qutulanmış future yoxdur.

## Performans qiymətləndirməsi

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)-in ikistekli serveri vasitəsilə ucdan uca müqayisə aparılır. Yerli maşında işlədildikdə terminalda göstərilən bütün qiymətlər faktiki ölçmə nəticələridir:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Əsas xüsusiyyətlər

- RFC 9114-ün `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` və `MAX_PUSH_ID` çərçivələrini həyata keçirir.
- İdarəetmə axınının ilk çərçivəsi mütləq `SETTINGS` olmalıdır; təkrarlanan əsas birtərəfli axınlar rədd edilir və
- İstemçi heç vaxt `MAX_PUSH_ID` bildirmir; `PUSH_PROMISE` və ya push axını alındıqda əlaqə `H3_ID_ERROR` ilə bağlanır; server `PUSH_PROMISE` aldıqda belə `H3_FRAME_UNEXPECTED` ilə rədd edir.
- Bilinməyən çərçivə növləri, GREASE çərçivə növləri və bilinməyən ayarlar təhlükəsiz şəkildə nəzərə alınmır; HTTP/2 üçün ehtiyatda saxlanılan çərçivə nömrələri `H3_FRAME_UNEXPECTED` ilə rədd edilir.
- QPACK statik cədvəli, prefiks tam ədədlər, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) vasitəsilə ortaq istifadə olunan Huffman sətrləri, kodlayıcı və kod açıcının birtərəfli axınları, dinamik cədvələ daxil etmə, kopyalama, dairəvi silmə, seqment təsdiqi, axın ləğvi və daxil etmə sayının artırılması. Huffman olmayan uzun sahə adları və sahə dəyərləri birbaşa HEADERS çərçivə buferinə istinad edilir, sahə-boşluq kopyalama daha aparılmır.
- Sahə seqmenti üçün tələb olunan daxil etmə sayı hələ çatmamışdırsa, qarşı tərəfin kodlayıcı axını gözlənilir; qeydlər gələn kimi dərhal dekodlanır və əvvəlcədən bildirilmiş bloklanmış axın limiti ilə məhdudlaşdırılır.
- Kodlayıcı seqmenlər təsdiqləndikcə qəbul edilmiş daxil etmə sayını artırır və bu say dinamik cədvəl girişləri pəncərəsi tükəndikdən sonra dinamik cədvələ daxil etmə aparmır; Required Insert Count qarşı tərəf tərəfindən dolanma qiyməti kimi oxunmayacaq.
- Server və istemçi əlaqə növləri sorğu başlıqlarını, axın şəklində sorğu gövdəsini, trailer, axın şəklində cavabı və `GOAWAY` təmin edir.
- Server hər sorğu axını üçün sorğu başlıqlarını ayrıca ayırır; yavaş sorğu başlıqları sonradan qəbul olunan axınları bloklamır.
- Tam oxunmamış sorğu gövdəsi və ya cavab gövdəsi atıldıqda qarşı tərəfə `STOP_SENDING` göndərilir, axın və əlaqə axın nəzarəti kvotası azad edilir.
- `read_timeout` yalnız birtərəfli axın əl-ələ verməsini və sorğu və ya cavab axınının tək oxuma əməliyyatını məhdudlaşdırır; yaradılmış idarəetmə və QPACK axınları uzun müddət səssiz qala bilər, buna görə də bu, əlaqə boş vaxt vaxtı deyil.
- `head_timeout` bir tam başlığın oxunmağa başlanmasından (ilk baytın gözlənməsi də daxil olmaqla) sahələrin dekodlanmasına qədər keçən ümumi müddəti məhdudlaşdırır, QPACK bloklama gözləntisi də daxil olmaqla; yavaş və ya bloklanmış başlıqlar başlıq tapşırığını uzun müddət tutmur; gövdənin oxunması hələ də yalnız `read_timeout` ilə məhdudlaşır.
- Cavab yazılması növbəti bloku gözləyərkən eyni vaxtda qarşı tərəfin `STOP_SENDING` mesajını izləyir; axın ləğv edildikdə istehsalçı dərhal oyadılır və çıxış edir.
- Sorğu başlıqları RFC 9114-ə uyğun yoxlanılır: başlıq adları mütləq kiçik hərflərlə olmalıdır, sahə dəyərləri SP və ya HTAB ilə başlamamalı və ya bitməməli, pseudo-başlıqlar adi sahələrdən əvvəl gəlməli, təkrarlanmamalı, hop-by-hop sahələr qadağandır və `content-length` yoxlanmalıdır.

## İstifadə

Tam icra oluna bilən nümunəni `examples/echo.rs` faylında görəcəksiniz: o, öz-özünü imzalayan QUIC uç nöqtəsini işə salır, bir sorğunu emal edir və cavabı çap edir.

Server QUIC əl-ələ verməsi tamamlandıqdan sonra:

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

İstemçi:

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

QUIC-in TLS konfiqurasiyası `alpn_protocols` siyahısında mütləq `hio_h3::ALPN_H3` elementini ehtiva etməlidir.

## İnterfeys

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Qarşı tərəfin `SETTINGS` çərçivəsindəki ayarlar.
- `QpackEncoder` və `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` və `static_entry`: Dinamik cədvəl və RFC statik qeydləri.
- `HeaderField`, `RequestHead`, `ResponseHead` və `validate_field`: dekodlaşdırılmış başlıq növləri və sahə sintaksisinin yoxlanılması.
- `response_from_field` və `trailer_from_field`: cavab başlıq seqmeni ilə trailer seqmeni ayrılır; hər sahə yalnız bir dəfə qrammatik skanlaşdırılır, `content-length` eyni skan zamanı ayrılır.
- `Error`, `Result`, `code` və `ALPN_H3`: xəta növləri və protokol sabitləri.
