[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ئینگلیزی](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![چینی سادەکراو](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

چوارچێوەبەندی بایتی HTTP/1.1 کە کڕیار و سێرڤەری hio بە هاوبەشی بەکاری دەهێنن.

هەردوو ئاراستە هەمان شێوازی هێڵی تارمایی شیکاری دەکەن، بۆیە ناوکی شیکاریی هەستیار بۆ سەلامەتییەکی تەنها یەکجار ڕادەگیرێت: دابەشکردنی ڕیزەکانی فیلد، پەنجەرەی پێشخوێندنەوە، کۆدکردنەوەی گواستنەوەی chunked و پێچانەوەی فیلدەکانی پەیوەندی/چوارچێوەبەندی. خشتەی token و پشکنینی بایتە کۆنترۆڵییەکانی RFC 9110 لە [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) هاتوون، لەگەڵ HTTP/2 و HTTP/3 هاوبەشن. هەر چینێکی پرۆتۆکۆل تەنها ڕیزی دەستپێک، سیاسەتی ئاراستە و نەخشاندنی هەڵەی خۆی ڕادەگرێت.

## تایبەتمەندییە سەرەکییەکان

- پشکنینی هاوبەشی بایتە کۆنترۆڵییەکان بە پێی وشەی ماشێن، هەر جار هەشت بایت هەڵدەسەنگێنێت؛ خشتەی token لە کاتی کۆمپایلکردندا دروست دەکرێت.
- ناوی فیلد و بەهای فیلد هەردووکیان مەودای بایتن لەسەر پەنجەرەی خوێندنەوە؛ دابەشکردنی فیلد هیچ ناوەڕۆکێک کۆپی ناکات.
- پەنجەرەی خوێندنەوە تەنها شوێنی بەکارهاتوو بەردەوام پێش دەخات و بایتەکان ناگوازێتەوە؛ سەردێڕی تەواو ڕاستەوخۆ بە شێوەی بینینی zero-copy لە هەمان بلۆکدا دابەش دەکرێت.
- تەنها پشکنەری زیادەکاریی سەردێر کورسەری ڕیز، دیاریکردنی CRLF و ڕیزی بەتاڵ، ژمارەی فیلد و دوو سنووری سەرەوە هەڵدەگرێت؛ کڕیار و سێرڤەر تەنها ڕیزی دەستپێک، سیاسەتی ئاراستە و دروستکردنی هەڵە دابین دەکەن.
- پێچانەوەی فیلدەکانی `Connection`، `Content-Length` و `Transfer-Encoding` تەنها جارێک لەم crate ـەدا جێبەجێ دەکرێت؛ هەردوو لایەن تەنها سیاسەتی درێژی دووبارەبووەوە و coding ـە نەناسراوەکە هەڵدەبژێرن.
- کۆدکەرەوەی chunked تەنها ماشێنی دۆخ هەڵدەگرێت؛ پەنجەرەی خوێندنەوە، گواستنەوە و کاتی چاوەڕوانی لەلایەن پەیوەندییەکەوە دابین دەکرێن.
- جۆرێکی تاکەی هەڵە جیاوازی لەنێوان قاچاخکردن، پرۆتۆکۆل، فیلد، تێپەڕاندنی سنوور، EOF، کاتی چاوەڕوانی و شکستی گواستنەوە دەکات؛ هەر لایەنێک بە پێی پێویستی خۆی بە هەڵەی خۆی دەنەخشێنێت.
- تەنها پشت بە `hio_buf`، `hio_exec` و `hio_trait` دەبەستێت و بە هیچ گواستنەوە یان بازنەی ڕووداوێکی دیاریکراو بەستراو نییە.

## بەکارهێنان

دابەشکردنی فیلدەکانی ڕیزێک:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name و field.val بایتەکانی هاتوو بە قەرز وەردەگرن.
```

سەردێر لەسەر هەر گواستنەوەیەکی `AsyncReadRent` بخوێنەوە، پاشان ناوەڕۆکی chunked بخوێنەوە:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// بەردەوام پەنجەرەی خوێندنەوە پڕ بکەوە تا سەردێری تەواو تێدا بێت، پاشان سەردێرەکە دابەش بکە.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // بایتەکان بدە بە بانگکەرەوە و پاشان بەکاربهێنە.
  body.consume(cnt);
}
```

## ڕووکارەکان

- دەستوور: `is_tchar`، `is_token`، `field_split`، `trim_ows`، `check_trailer`، `has_bad_ctl`، `has_bad_field_ctl`، `find_byte`، `find_lf`، `find_colon`.
- مەودا: `Span`، `HeaderSpan`، `HeaderView`، `Field`، `INLINE_SPAN_CNT`.
- پێچانەوەی چوارچێوەبەندی: `Framing`، `FramingErr`، `ContentLenPolicy`.
- پەنجەرەی خوێندنەوە: `Recv`.
- پشکنینی سەردێر: `HeadScan`، `HeadLine`.
- ناوەڕۆک: `BodyMode`، `BodyReader`، `H1Cfg`، `DEFAULT_MAX_HEAD_LEN`.
- هەڵە: `FrameErr`، `TXT_BARE_LF`، هەروەها دەقە هاوبەشەکانی `text` بۆ کڕیار و سێرڤەر.
