[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ቀላል ቻይንኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio በከላይንት እና ሰርቨር የሚጋረውን HTTP/1.1 የባይት ሽፋን መከፋፈያ።

ሁለቱም አቅጣጫዎች ተመሳሳይ የመስመር ቅርጽን ይተነትናሉ፤ ስለዚህ ለደህንነት ስሱ የሆነው የትንተና ኮር አንድ ብቻ ይቀራል፦ የሜዳ መስመር መከፋፈል፣ የቅድመ-ንባብ መስኮት፣ የchunked ማስተላለፊያ ዲኮዲንግ እና የግንኙነት/መከፋፈያ ሜዳዎች ማጠቃለያ። የRFC 9110 token ሰንጠረዥ እና የቁጥጥር ባይቶች ማጥለያ ከ[hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) የመጡ ሲሆን፣ ከHTTP/2 እና HTTP/3 ጋር ይጋራሉ። እያንዳንዱ የፕሮቶኮል ሽፋን የራሱን የመነሻ መስመር፣ የአቅጣጫ ፖሊሲ እና የስህተት ማገናኛ ብቻ ይይዛል።

## ዋና ባህሪያት

- የሚጋረው የቁጥጥር ባይቶች ማጥለያ በማሽን ቃል በአንድ ጊዜ ስምንት ባይቶችን ይገመግማል፤ የtoken ሰንጠረዡም በመሥራት ጊዜ ይፈጠራል።
- የስርዓተ-መስክ ስሞችና እሴቶች ሁለቱም በንባብ መስኮቱ ላይ ያሉ የባይቶች ክልሎች ናቸው፤ ስርዓተ-መስኮችን ሲከፋፈሉ ይዘቱ አይቀዳምም። ምክንያት፦ ትርጉም የለም።
- የንባብ መስኮቱ የተጠቀሙትን ቦታ ብቻ ወደፊት ያንቀሳቅሳል፣ ባይቶችን ግን አያንቀሳቅስም፤ ሙሉ ራስ በቀጥታ ወደ ማዕከላዊ ክፍል ዜሮ-ኮፒ እይታ ይከፈላል። ምክንያት፦ ትርጉም የለም።
- ብቸኛው ተከታተኛ የራስ ሳንቸር የመስመር ኩርሰርን፣ CRLF እና ባዶ መስመርን የመለየት ደንብን፣ የስርዓተ-መስክ ቆጠራንና ሁለት ከፍተኛ ወሰኖችን ይይዛል፤ ደንበኛውና ሰርቨሩ ግን የመነሻ መስመርን፣ የአቅጣጫ ፖሊሲንና የስህተት ግንባታን ብቻ ይሰጣሉ። ምክንያት፦ ትርጉም የለም።
- `Connection`፣ `Content-Length` እና `Transfer-Encoding` ስርዓተ-መስክ ማዋሃድ በዚህ crate ውስጥ አንድ ጊዜ ብቻ ይሠራል፤ ሁለቱም ወገኖች የተደጋጋሚ ርዝመትንና የማይታወቅ codingን የመምረጥ ፖሊሲ ብቻ ይጠቀማሉ። ምክንያት፦ ትርጉም የለም።
- የchunked ዲኮደሩ የስቴት ማሽንን ብቻ ይቆጥራል፤ የንባብ መስኮቱን፣ ማስተላለፊያውንና የጊዜ ገደብን ግን ግንኙነቱ ይሰጣል። ምክንያት፦ ትርጉም የለም።
- አንድ የስህተት ዓይነት smugglingን፣ ፕሮቶኮልን፣ ስርዓተ-መስክን፣ ከወሰን በላይን፣ EOFን፣ የጊዜ ገደብንና የማስተላለፊያ ስህተትን ይለያያል፤ ሁለቱም ወገኖች ደግሞ ወደ የራሳቸው ስህተቶች ይመድባሉ። ምክንያት፦ ትርጉም የለም።
- ከ`hio_buf`፣ `hio_exec` እና `hio_trait` ብቻ ይመረኮዛል፤ ምንም ተወሰነ ማስተላለፊያ ወይም የኢቨንት ሉፕ አይገጥምበትም። ምክንያት፦ ትርጉም የለም።

## አጠቃቀም ምክንያት፦ ትርጉም የለም።

ስርዓተ-መስኮችን በአንድ መስመር ላይ መከፋፈል፦ ምክንያት፦ ትርጉም የለም።

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name እና field.val የግቤት ባይቶችን ይጠቀማሉ። ምክንያት፦ ትርጉም የለም።
```

በማንኛውም `AsyncReadRent` ማስተላለፊያ ላይ ራሶችን ንብዩ፣ ከዚያም የchunked ዋና ይዘትን ንብዩ፦ ምክንያት፦ ትርጉም የለም።

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// ሙሉ ራስ እስኪያካትት ድረስ የንባብ መስኮቱን መሙላትን ቀጥሉ፣ ከዚያም ራሱን ከፋ። ምክንያት፦ ትርጉም የለም።
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ባይቶቹን ለሚጠራው ወገን ስጡ፣ ከዚያም ይጠቀሙባቸው። ምክንያት፦ ትርጉም የለም።
  body.consume(cnt);
}
```

## መገናኛዎች ምክንያት፦ ትርጉም የለም።

- ግራማር፦ `is_tchar`፣ `is_token`፣ `field_split`፣ `trim_ows`፣ `check_trailer`፣ `has_bad_ctl`፣ `has_bad_field_ctl`፣ `find_byte`፣ `find_lf`፣ `find_colon`። ምክንያት፦ ትርጉም የለም።
- ክልሎች፦ `Span`፣ `HeaderSpan`፣ `HeaderView`፣ `Field`፣ `INLINE_SPAN_CNT`። ምክንያት፦ ትርጉም የለም።
- የፍሬም ማዋሃድ፦ `Framing`፣ `FramingErr`፣ `ContentLenPolicy`። ምክንያት፦ ትርጉም የለም።
- የንባብ መስኮት፦ `Recv`። ምክንያት፦ ትርጉም የለም።
- የራስ ሳንቸር፦ `HeadScan`፣ `HeadLine`። ምክንያት፦ ትርጉም የለም።
- ዋና ይዘት፦ `BodyMode`፣ `BodyReader`፣ `H1Cfg`፣ `DEFAULT_MAX_HEAD_LEN`። ምክንያት፦ ትርጉም የለም።
- ስህተቶች፦ `FrameErr`፣ `TXT_BARE_LF`፣ እንዲሁም በደንበኛውና በሰርቨሩ የሚጋሩ `text` ጽሑፎች። ምክንያት፦ ትርጉም የለም።
