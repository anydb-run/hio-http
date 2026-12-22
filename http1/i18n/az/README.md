[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Sad Çin dili](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio müştəri və server üçün ortaq HTTP/1.1 bayt səviyyəli çərçivələmə.

Hər iki istiqamət eyni xətt formatını ayırır, buna görə təhlükəsizlik baxımından həssas ayırma nüvəsi yalnız bir nüsxə saxlanılır: sahə sətirlərinin bölünməsi, əvvəlcədən oxu pəncərəsi, chunked ötürülmənin dekodlanması və əlaqə/çərçivələmə sahələrinin yığılması. RFC 9110 token cədvəli və nəzarət baytlarının skan edilməsi [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-dən gəlir və HTTP/2, HTTP/3 ilə ortaqdır. Hər bir protokol qatı yalnız öz başlanğıc sətrini, istiqamət strategiyasını və xəta xəritələndirməsini saxlayır.

## Əsas xüsusiyyətlər

- Ortaq nəzarət baytı skan edilməsi maşın sözü əsasında eyni anda səkkiz baytı yoxlayır; token cədvəli isə kompilyasiya zamanı yaradılır.
- Sahə adları və sahə qiymətləri oxu pəncərəsindəki bayt aralıqlarıdır; sahələrin bölünməsi məzmunu kopyalamır.
- Oxu pəncərəsi yalnız istehlak edilmiş mövqeyi irəlilədir, baytları köçürmür; tam başlıq eyni blokdan sıfır kopyalamalı görünüşlərə bölünür.
- Bir yeganə artımlı başlıq skaneri sətr kursorunu, CRLF və boş sətr müəyyənləşdirməsini, sahə sayını və iki yuxarı həddi saxlayır; müştəri və server yalnız başlanğıc sətrini, istiqamət strategiyasını və xəta quruluşunu təmin edir.
- `Connection`, `Content-Length` və `Transfer-Encoding` sahələrinin yığılması bu crate daxilində yalnız bir dəfə həyata keçirilir; hər iki tərəf yalnız təkrarlanan uzunluq və naməlum kodlama strategiyasını seçir.
- Chunked dekodlayıcı yalnız maşın halını saxlayır; oxu pəncərəsi, ötürülmə və vaxt aşımı əlaqə tərəfindən təmin edilir.
- Bir yeganə xəta növü qaçaqmalçılığı, protokol, sahə, həddin aşılması, EOF, vaxt aşımı və ötürülmə uğursuzluğunu fərqləndirir; hər iki tərəf bunları öz xəta tiplərinə uyğunlaşdırır.
- Yalnız `hio_buf`, `hio_exec` və `hio_trait`-dən asılıdır; konkret ötürmə və ya hadisə dövrünə bağlanmır.

## İstifadə

Bir sətrdəki sahələri bölün:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name və field.val giriş baytlarından borc alır.
```

Hər hansı bir `AsyncReadRent` ötürməsində başlığı oxuyun, sonra chunked gövdəni oxuyun:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Tam başlığı ehtiva edənədək oxu pəncərəsini doldurmağa davam edin, sonra başlığı ayırın.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Baytları çağırana ötürün, sonra istehlak edin.
  body.consume(cnt);
}
```

## İnterfeyslər

- Qrammatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Aralıqlar: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Çərçivələmə yığılması: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Oxu pəncərəsi: `Recv`.
- Başlıq skan edilməsi: `HeadScan`, `HeadLine`.
- Gövdə: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Xətalar: `FrameErr`, `TXT_BARE_LF` və müştəri ilə server üçün ortaq `text` mətnləri.
