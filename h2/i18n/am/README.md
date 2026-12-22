[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ቀላል ቻይንኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

ለhio ክላይንትና ሰርቨር የሚጋራ የHTTP/2 የመስመር ቅርጽ ፕሪሚቲቭ።

ሁለቱም ወገኖች ተመሳሳይነት መጠበቅ የሚገባቸውን ክፍሎች አንድ ላይ ያካትታል፦ RFC 7541 HPACK፣ RFC 9113 ፍሬም ኢንኮዲንግና ዲኮዲንግ፣ እንዲሁም በአንድ ኮር ላይ ያለው የዘመን ብሮድካስት ጌት። ቡፈሮች በአንድነት `hio_buf::LocalBuf`ን ይጠቀማሉ፤ የተወረዱት ፊልዶችና የፍሬም ጭነት ወደ ማስተላለፊያው የንባብ መስኮት ይጠቁማሉ፣ ዳግም አይቀዳዱም። ሞዱሎቹ እርስ በርስ ራሳቸውን የያዙ ሲሆን፣ ጠራዩ የሚያስፈልገውን ክፍል ብቻ ያስገባል።

## ዋና ባህሪያት

- የHPACK ቋሚ ሰንጠረዥ በኮምፓይል ጊዜ ይፈጠራል፤ ብዙ ጊዜ ለሚጠቀሙ ፊልዶች ኢንኮዲንግ አንድ ጊዜ ብቻ የሰንጠረዥ ፍለጋ ይፈልጋል፣ ማጥናትም ሆነ አላማ ማድረግ አያስፈልግም።
- የሃፍማን ሰንጠረዥ ከ`hio_http_base` ይመጣል፤ ዲኮዲንግ 12-ቢት ፈጣን ሰንጠረዥ በመጠቀም አንድ እስከ ሁለት ምልክቶችን በአንድ ጊዜ ይፈታል፤ ረጅም ኮዶች ግን ወደ መስፈርቱ በቢት በቢት ዲኮዲንግ ይመለሳሉ። የሙሌት ቢቶች፣ በውስጥ የተካተተ EOS እና የመክፈት ወሰን ሁሉ ይመረመራሉ።
- ዳይናሚክ ሰንጠረዡ የቁርጠኝነት ባይቶችን በአንድ `LocalBufMut` ውስጥ ያከማቻል፤ ይዘትን ለማስረዳት የሚያገለግለውን የክበብ ኢንዴክስ ብቻ ይጠቀማል። የስም ሃሽ ሰንሰለቱ ትክክለኛ ማግኔትንም ሆነ ስም ብቻ ላይ የተመረኮዘ ማግኔትን በአንድ ማሽከርከር ብቻ እንዲከናወን ያደርጋል።
- ዲኮደሩ ከጠራዩ ወሰን በላይ ቢሆንም ሙሉውን የሄደር ብሎክ ይጠቀማል፤ ይህም የሚጋራውን ዳይናሚክ ሰንጠረዥ ከተቃራኒው ወገን ጋር በማስተካከል ይጠብቃል። ወሰኑን መብለጥ ተዛማጁን ፍሰት ብቻ ያስከትላል።
- የፍሬም ነባቢው አንድን የንባብ መስኮት ደጋግሞ ይጠቀማል፤ ሙሉ ፍሬሞች በቀጥታ ወደ መስኮቱ እይታ ይከፈላሉ፣ አነስተኛ ፍሬሞች የንባብ ብዛትን አይጨምሩም፣ በተለይም አላማ አይደረጉም።
- የዘመን ብሮድካስት ጌቱ `Cell<u64>`ን በመጠቀም ዘመኑን ይመዘግባል፤ የሚጠብቁት ወገኖች መጀመሪያ ዘመኑን ይተካሉ ከዚያም ይመዘገባሉ፤ በመርመራና በመዝገብ መካከል የሚከሰት የሁኔታ ለውጥ የማንቃት ማሳወቂያን አያጣም።
- በእያንዳንዱ ጊዜ የሚጠብቀው ወገን የራሱን ነጥብ ይይዛል፤ አንድን የቡድን ማንቂያ የሚጋሩ ብዙ የሚጠብቁ ወገኖች እርስ በርስ አይነቁም አይሰረዙም።
- `hio_buf`፣ `hio_sync` እና `hio_trait`ን ብቻ ይመረኮዛል፤ የተወሰነ ማስተላለፊያ ወይም የክስተት ምህዋር አይገድብም።

## አጠቃቀም

ሦስቱም ሞዱሎች በተናጠል ሊያስገቡ ይችላሉ። አንድ ፍሬም መንባት፦

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ማንኛውም AsyncReadRent ማስተላለፊያ ነው።
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind፣ frame.flag፣ frame.id እና frame.payload
}
```

የጥያቄ ሄደር ብሎክን መወረድ፦

```rust
use hio_h2::hpack::HpackDecoder;

// raw ሙሉውን የሄደር ብሎክ የያዘ LocalBuf ነው።
let mut dec = HpackDecoder::new();
// max_list_size የRFC 9113 6.5.2 የheader list size ርዝመት ነው።
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name እና field.val የLocalBuf እይታዎች ናቸው።
  }
}
```

አንድን ፊልድ መኮድ፦

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

የሚጋራውን የሁኔታ ለውጥ መጠበቅ፦

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## መገናኛዎች

- `frame`፦ `Frame` እና `FrameReader`፣ `read_frame`፣ `read_frame_bounded`፣ `body_range`፣ `read_u32`፣ `frame_buf`፣ `head_buf`፣ `data_head`፣ `goaway_payload`፣ `setting_frame`፣ እንዲሁም የፍሬም ዓይነቶች፣ ምልክቶች፣ የስህተት ኮዶች፣ የስታቲንግ መለያዎች እና የመጠን ቋሚዎች።
- `head`፦ `PendingHead`፣ `HeadFragErr` እና `MAX_EMPTY_FRAG`፤ በባይት ከፍተኛ ወሰን እና በባዶ ፍሬም ባጀት መጨመር መሠረት በ`CONTINUATION` ራስ ክፍሎች መካከል የሚዘረጋ የራስ ብሎክን ይገጣጥማል።
- `hpack`፦ `HpackEncoder`፣ `HpackDecoder`፣ `DecodedBlock`፣ `HpackField`፣ `HpackError`፣ `MAX_DYNAMIC_TABLE_SIZE` እና `ENTRY_OVERHEAD`፣ የቀሪ ክፍል ማረጋገጫ `trailer_ok`፣ የHuffman ኢንኮዲንግና ዲኮዲንግ ከ `hio_http_base` ይወጣሉ፦ `huffman_encode`፣ `huffman_encode_into`፣ `huffman_len`፣ `huffman_decode`።
- `gate`፦ `Gate::new`፣ `ver`፣ `bump` እና `wait`።
- `mux`፦ ለደንበኛውና ለአገልጋዩ የተጋራ የግንኙነት ባለብዙ መንገድ ማክሰር ሁኔታ ማሽን (`conn::{Conn, Slot, Role, Fail}`)፣ የመቀበያ መስኮት እና የክሬዲት መለኪያ (`flow::{ConnFlow, StreamFlow}`)፣ የፍሰት መለያ ቦታ (`id::StreamId`)፣ ወደ ውጭ የሚላኩ ፍሬም ሰንጠረዥ (`out::{Out, MAX_PENDING_CTRL}`)፣ የቡድን ጽሑፍ ማውጫ ተግባር (`pump::{Writer, write_pump}`፣ `Unsupported`ን በራሱ በቅደም-ተከተል እንዲመለስ ይደግፋል) እና የፍሰት ቁጥጥር ይዘት ልኬት (`send::{Env, SendSlot, SendEnd, send_body}`)።
