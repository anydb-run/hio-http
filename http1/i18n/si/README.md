[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ඉංග්‍රීසි](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![සරල චීන](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio පාරිභෝගිකයා සහ සේවාදායකය දෙදෙනාම පොදුවෙන් භාවිතා කරන HTTP/1.1 බයිට් තට්ටුවේ ෆ්‍රේම් විභාජනය.

දිශා දෙකම එකම රේඛා ආකෘතිය විශ්ලේෂණය කරන නිසා, ආරක්ෂාවට සංවේදී විශ්ලේෂණ කේන්ද්‍රය එකක් පමණක් තබා ගනී: ක්ෂේත්‍ර පේළි විභාජනය, පූර්ව-කියවීමේ ජනේලය, chunked ප්‍රවාහ විකේතනය සහ සම්බන්ධතාව/ෆ්‍රේම් ක්ෂේත්‍ර සංකෝචනය. RFC 9110 token වගුව සහ පාලන බයිට් ස්කෑන් [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) වලින් ලැබෙන අතර, HTTP/2 සහ HTTP/3 සමඟ පොදුයි. එක් එක් ප්‍රෝටෝකෝල් තට්ටුව තම ආරම්භක පේළිය, දිශා නීතිය සහ දෝෂ සම්බන්ධීකරණය පමණක් තබා ගනී.

## ප්‍රධාන ලක්ෂණ

- පොදු පාලන බයිට් ස්කෑන් යන්ත්‍රය මැෂින් වචනයකට බයිට් අටක් එකවර විනිශ්චය කරන අතර, token වගුව සංයෝජන කාලයේ ජනනය වේ.
- ක්ෂේත්‍ර නාමය සහ ක්ෂේත්‍ර අගය යන දෙකම කියවීමේ ජනේලය මත බයිට් පරාසයක් වන අතර, ක්ෂේත්‍ර විභාජනය කිරීමේදී අන්තර්ගතය පිටපත් නොකරයි.
- කියවීමේ ජනේලය පරිභෝජිත ස්ථානය පමණක් ඉදිරියට ගෙන යන අතර බයිට් ස්ථාන පරිවර්තනය නොකරයි; සම්පූර්ණ හෙඩරය එකම කොටසක zero-copy දෘෂ්‍යයක් ලෙස කෙළින් විභාජනය වේ.
- එකම වර්ධනාත්මක හෙඩර් ස්කෑනරය පේළි cursor, CRLF සහ හිස් පේළි හඳුනාගැනීම, ක්ෂේත්‍ර ගණන සහ ඉහළ සීමා දෙක රඳවා ගනී; පාරිභෝගිකයා සහ සේවාදායකය ආරම්භක පේළිය, දිශා නීතිය සහ දෝෂ නිර්මාණය පමණක් සපයයි.
- `Connection`、`Content-Length` සහ `Transfer-Encoding` ක්ෂේත්‍ර සංකෝචනය මෙම crate තුළ එක් වරක් ක්‍රියාත්මක වන අතර, දෙපාර්ශ්වයම ආරක්ෂිත දිග සහ නොදන්නා coding සඳහා නීති පමණක් තෝරා ගනී.
- chunked විකේතකය තත්ත්ව යන්ත්‍රය පමණක් සුරකින අතර, කියවීමේ ජනේලය, ප්‍රවාහය සහ කාල සීමා සම්බන්ධතාව විසින් සපයනු ලැබේ.
- එකම දෝෂ වර්ගයක් ස්මග්ලින්, ප්‍රෝටෝකෝල, ක්ෂේත්‍ර, සීමාව ඉක්මවීම, EOF, කාල සීමා සහ ප්‍රවාහ අසාර්ථකත්වය වෙන් කර හඳුනා ගනී; දෙපාර්ශ්වයම ඒවා තම දෝෂ වර්ගයට සම්බන්ධ කරයි.
- `hio_buf`、`hio_exec` සහ `hio_trait` වෙත පමණක් රඳා පවතින අතර, නිශ්චිත ප්‍රවාහයකට හෝ සිදුවීම් චක්‍රයකට බැඳී නොසිටී.

## භාවිතය

එක් පේළියක ක්ෂේත්‍ර විභාජනය:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name සහ field.val ආදාන බයිට් ණය ලැබේ.
```

ඕනෑම `AsyncReadRent` ප්‍රවාහයකින් හෙඩර කියවා, ඉන්පසු chunked ශරීරය කියවන්න:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// සම්පූර්ණ හෙඩරය ඇතුළත් වන තාක් කියවීමේ ජනේලය පුරවමින් යයි, ඉන්පසු හෙඩරය ඉවත් කර ගනී.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // බයිට් කැඳවුම්කරුට ලබා දී, ඉන්පසු පරිභෝජනය කරයි.
  body.consume(cnt);
}
```

## අතුරුමුහුණුව

- ව්‍යාකරණය: `is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`.
- පරාස: `Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`.
- ෆ්‍රේම් සංකෝචනය: `Framing`、`FramingErr`、`ContentLenPolicy`.
- කියවීමේ ජනේලය: `Recv`.
- හෙඩර් ස්කෑන්: `HeadScan`、`HeadLine`.
- ශරීරය: `BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`.
- දෝෂ: `FrameErr`、`TXT_BARE_LF` සහ පාරිභෝගිකයා සහ සේවාදායකය පොදුවෙන් භාවිතා කරන `text` පෙළ.
