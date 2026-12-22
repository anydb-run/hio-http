[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![İngilizce](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Basitleştirilmiş Çince](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio istemcisi ve sunucusu tarafından ortak kullanılan HTTP/1.1 bayt katmanı çerçevelemesi.

Her iki yönde de aynı satır formatı ayrıştırılır, bu nedenle güvenlik açısından hassas ayrıştırma çekirdeği yalnızca bir kopya tutar: alan satırlarının bölünmesi, ön okuma penceresi, chunked aktarım kod çözme ve bağlantı/çerçeveleme alanlarının katlanması. RFC 9110 token tablosu ve kontrol baytı taraması [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) kaynağından alınmıştır ve HTTP/2 ile HTTP/3 tarafından ortak kullanılır. Her protokol katmanı yalnızca kendi başlangıç satırını, yönlendirme politikasını ve hata eşlemesini saklar.

## Temel Özellikler

- Ortak kontrol baytı taraması, makine kelimesi başına sekiz baytı tek seferde değerlendirir; token tablosu derleme zamanında oluşturulur.
- Alan adları ve alan değerleri, okuma penceresindeki bayt aralıklarıdır; alanların bölünmesi içerik kopyalamaz.
- Okuma penceresi yalnızca tüketilen konuma doğru ilerler, baytları taşımaz; tam başlık aynı bloktan sıfır kopyalamalı görünümlere doğrudan bölünür.
- Tek bir artımlı başlık tarayıcısı satır imlecini, CRLF ve boş satır tespitini, alan sayısını ve iki üst sınırı tutar; istemci ve sunucu yalnızca başlangıç satırını, yönlendirme politikasını ve hata oluşturma mantığını sağlar.
- `Connection`, `Content-Length` ve `Transfer-Encoding` alanlarının katlanması bu crate içinde tek kez gerçekleştirilir; her iki taraf yalnızca tekrarlanan uzunluk ve bilinmeyen kodlama politikasını seçer.
- Chunked kod çözücü yalnızca durum makinesini saklar; okuma penceresi, aktarım ve zaman aşımı bağlantı tarafından sağlanır.
- Tek bir hata türü smuggling, protokol, alan, sınır aşımı, EOF, zaman aşımı ve aktarım başarısızlığını ayırt eder; her iki taraf da bunları kendi hata türlerine eşler.
- Yalnızca `hio_buf`, `hio_exec` ve `hio_trait` bağımlılıklarına dayanır; belirli bir aktarım veya olay döngüsüne bağlı değildir.

## Kullanım

Bir satır alanını bölme:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ve field.val, girdi baytlarını borç alır.
```

Herhangi bir `AsyncReadRent` aktarımında başlığı okuyun, ardından chunked gövdeyi okuyun:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Tam başlığı içerecek şekilde okuma penceresini doldurmaya devam edin, ardından başlığı ayırın.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Baytları çağıran tarafa verin, sonra tüketin.
  body.consume(cnt);
}
```

## Arayüzler

- Gramer: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Aralıklar: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Çerçeveleme katlaması: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Okuma penceresi: `Recv`.
- Başlık taraması: `HeadScan`, `HeadLine`.
- Gövde: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Hatalar: `FrameErr`, `TXT_BARE_LF` ve istemci ile sunucu tarafından ortak kullanılan `text` metinleri.
