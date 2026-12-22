[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingliz](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Sodda xitoy](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio — klient va server tomonidan umumiy ishlatiladigan HTTP/1.1 bayt qatlami kadrlash.

Ikkala yo'nalish ham bir xil satri formatni tahlil qilgani uchun, xavfsizlik nuqtai nazaridan hisoblangan tahlil yadrosi faqat bitta saqlanadi: maydon satri bo'linishi, oldindan o'qish oynasi, chunked uzatish dekodlashi hamda ulanish/kadrlash maydonlarini qisqartirish. RFC 9110 tokenlar jadvali va nazorat baytlarini skanerlash [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) manbasidan olingan bo'lib, HTTP/2 va HTTP/3 bilan umumiy foydalaniladi. Har bir protokol qatlami faqat o'z boshlanish satri, yo'nalish strategiyasi va xatolarni moslashini saqlab qoladi.

## Asosiy xususiyatlar

- Umumiy nazorat baytlarini skanerlash mašina so'zi bo'yicha bir vaqtda sakkiz baytni baholaydi, tokenlar jadvali esa kompilyatsiya davrida hosil qilinadi.
- Maydon nomi va maydon qiymati ikkalasi ham o'qish oynasidagi bayt oralig'idir; maydonlarni ajratishda ma'lumotlar nusxalanmaydi.
- O'qish oynasi faqat iste'mol qilingan pozitsiyani ilgirisuradi, baytlarni ko'chirmaydi; to'liq sarlavha bir blokdan to'g'ridan-to'g'ri nol-nusxalash ko'rinishiga bo'linadi.
- Yagona inkremental sarlavha skaneri satriy kursorni, CRLF va bo'sh satri aniqlashni, maydonlarni sanashni hamda ikkita yuqori chegarani ushlab turadi; klient va server faqat boshlanish satri, yo'nalish strategiyasi va xato tuzilishini ta'minlaydi.
- `Connection`, `Content-Length` va `Transfer-Encoding` maydonlarini qisqartirish ushbu crate'da bir marta amalga oshiriladi; ikki tomon faqat takrorlanayotgan uzunlik va noma'lum coding strategiyasini tanlaydi.
- Chunked dekodlari faqat holat avtomatini saqlaydi; o'qish oynasi, uzatish va taymer cheklovi ulanish tomonidan ta'minlanadi.
- Yagona xato turi kontrabandani, protokolni, maydonni, chegara oshishini, EOF, taymout va uzatish muvaffaqiyatsizligini farqlaydi; har ikki tomon ularni o'z xatolariga moslashtiradi.
- Faqat `hio_buf`, `hio_exec` va `hio_trait`'ga tayanadi, aniq uzatish yoki voqea sikliga bog'lanmaydi.

## Foydalanish

Bir satri maydonlarni ajratish:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name va field.val kirish baytlarini qarz oladi.
```

Istalgan `AsyncReadRent` uzatishda sarlavhani o'qish, so'ng chunked tanani o'qish:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// To'liq sarlavha o'z ichiga olguncha o'qish oynasini to'ldirib borish, so'ng sarlavhani ajratib olish.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Baytlarni chaqiruvchiga topshirish, so'ng iste'mol qilish.
  body.consume(cnt);
}
```

## Interfeys

- Grammatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Oraliqlar: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Kadrlashda qisqartirish: `Framing`, `FramingErr`, `ContentLenPolicy`.
- O'qish oynasi: `Recv`.
- Sarlavha skanerlash: `HeadScan`, `HeadLine`.
- Tana: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Xatolar: `FrameErr`, `TXT_BARE_LF` va klient bilan server umumiy ishlatadigan `text` matnlari.
