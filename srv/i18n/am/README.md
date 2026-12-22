# hio_srv

hio የ HTTP ሰርቨር፣ በነባሪ HTTP/1.1ን ይሰጣል፣ በባህሪያትም HTTP/2 እና HTTP/3ን ማንቃት ይቻላል።

የጥያቄ ራስዎች በማንበቢያ መስኮት ውስጥ በቦታው ይተነትናሉ፤ ሮውቲንግ እና ሚዲያዌር በኮምፓይል ጊዜ ወደ ጀነሪክ ዓይነቶች ይዋሃዳሉ፤ ምላሾች በአንድ ጊዜ ቡፈርንና ስትሪም ማስተላለፍን ይደግፋሉ። እያንዳንዱ ግንኙነት የተቀበለውን ኮር ላይ ይቆያል፤ በጥያቄ መንገድ ውስጥም `Arc`፣ ሎክ፣ `dyn` ኦብጀክት ወይም የተሸፈነ future የለም።

## ዋና ባህሪያት

- ዜሮ-ኮፒ የጥያቄ ራስ ትንታኔ፦ ስኬት ስሞችና እሴቶች በማንበቢያ መስኮት ውስጥ ያሉ የባይት ስፋቶች ናቸው፣ ወደ `String` አይቀዳዱም። SIMD ማመሳከር፣ የRFC 9110 token ሰንጠረዥ እና chunked ዲኮዲንግ ከ `hio_http1` የመጡ ሲሆን፣ ከክላይንት ጋር አንድ ጠንካራ ከርኔል ይጋራሉ።
- ጥብቅ የጥያቄ ስርቆት መከላከያ፦ `Content-Length` እና `Transfer-Encoding` በአንድ ጊዜ መኖርን፣ ድጋሚ ርዝመትን፣ obs-foldን፣ የቁጥጥር ፊደላትን ይከላከላል፣ የጥያቄ ራስ መጠንና የስኬት ብዛትንም ይገድባል።
- ባዶ የጥያቄ አካልን፣ `Content-Length`ን እና `Transfer-Encoding: chunked` የጥያቄ አካልን ይደግፋል፤ ሁሉም በአንድ ዓይነት ወደ `LocalBuf` ይዲኮዳሉ።
- `H1Conn` የጥያቄ አካሉን ወደ `LocalBuf` ማንበብ ወይም በቁርጥራጭ ማውጣት ይችላል፤ `Router` መንገድ ከመከፋፈሉ በፊት ሙሉውን የጥያቄ አካል ይሰበስባል፤ መቆጣጠሪያ ፋንክሽንም ሁልጊዜ ሙሉ ይዘት ያገኛል።
- ምላሾች በአንድ ጊዜ ቡፈርንና በቁርጥራጭ ስትሪም ማስተላለፍን ይደግፋሉ፤ የስትሪም ልኬት ቁርጥ `ChunkTx` ነው።
- በደጋፊነት ግብዓት ማቀናጫ ይነቃል (`zstd` > `br` > `gzip`)፣ HTTP/1.1፣ HTTP/2 እና HTTP/3 ተመሳሳይ ውሳኔ ስርዓትን ይጋራሉ፣ በሐሳብ ተግላቢያዎች ይተገበራሉ፣ `Vary: Accept-Encoding` በራስ-ሰር ይጨመራል፣ የጠንካራ `ETag` ብርዅንት ይቀንሳል፣ ረግጋህ ግብዓቶች ወዲያውኑ ይቀስቀሳሉ።
- በደጋፊነት `Content-Encoding` ያለውን የጠይቅ አካል ይበሰሰዋል፣ በ 8 MiB መስክ እና `SrvCfg::max_body_len` ሁለት-ጊዜ ገደብ ይገደባል፣ ሲከላከል በቀጥታ `415`፣ `413` ወይም `400` ይመለሳል።
- `StreamBody::deferred` እና `ChunkTx::write_head` የምላሽ ራስን በዘግይቶ ማብሰያቸውን ይደግፋሉ፤ ሲንክሮኖዝ የሆነው `ChunkTx::release_head` ግን `Drop` ጋርድ ለመጠቀም ነው፤ ሁለቱም በከፍተኛ ሽፋን ላይ የራስ ጻግያ መሰናክልን ሊገነቡ ይችላሉ።
- የሚገናኝ ግቤት ሲከላከል መስመሩ በአስቸኳይ ይዘጋል፣ የ`ChunkTx` ማስላቀቅ ለፈጥኖ ጫጭቢ ይሳተጋል፣ `ChunkTx::closed` የግቤት ጫጭቢ መዘጋት ማሳወቂያ እስኪደርስ ድረስ ማገድ ይችላል ለላይኛው ሥራ በግቡ ማሰረዝ።
- በ`StreamBody::on_done` እና `Response::on_stream_done` የግቤት መጨረሻ መመለሻ ይመዝገባል፤ ግቤቱ በተፈጥሯዊ መንገድ ሲጠናቅቅ፣ ግጉር ጎን ሲያቆም ወይም የግቤት ጫጭቢ ሲኖር የመጨረሻ ሁኔታ፣ የተጻፉ ባይቶች ብዛት እና `StreamOutcome` ይቀበላል፤ በብዙ ጊዜ ተመዝግቦ ሲገኝ በቅደም ተከተል ተከታታይ ይከናወናል።
- የአገልግሎት ወገን በ`hio_srv::conn` የመግለጫ ግራት የተገናኛ ደረጃ ግፊት፣ የራስ ማብራሪያ ጊዜ መጠል እና የፕሮቶኮል መክፈፈያ ጫጭቢ ይመዝግባል።
- ጀነሪክ `Router`፦ `route`፣ `get`፣ `post`፣ `put`፣ `delete`፣ `patch`፣ `head`፣ `nest`፣ `merge` እና `layer`ን ይደግፋል።
- አማራጭ `tls` ባህሪ፣ በ `hio_tls` ላይ በመመሥረት የሰርቨርን ሃንድሸክ ያጠናቅቃል።
- አማራጭ `h2` ባህሪ፣ የHTTP/2 ሰርቨርን ይሰጣል፦ HPACK፣ የብዙ-ስትሪም ማመሳሰል፣ የፍሰት ቁጥጥር፣ `PRIORITY` ትንታኔ፣ `PING`፣ `RST_STREAM` እና `GOAWAY`።
- አማራጭ `h3` ባህሪ፣ በ `hio_quic` ላይ የHTTP/3 ሰርቨርን ይሰጣል፦ የRFC 9114 ፍሬሞች፣ የRFC 9204 QPACK፣ በአንድ ፖርት ላይ የTCP እና UDP ድርብ-ስታክ ማዳመጥ፣ እንዲሁም `Alt-Svc` ማግኘት። ይህን ባህሪ ሲያጠፉ ምንም የHTTP/3 ወይም QUIC ኮድ አይኮምፓይልም።
- TLS ግንኙነቶች በALPN መሠረት ይከፋፈላሉ፤ ግልጽ-ጽሑፍ ግንኙነቶች መጀመሪያ የh2c መግቢያ ቃላትን ይመረምራሉ፤ የHTTP/1.1 ጥያቄዎች ግን መግቢያ ቃላቱን ሳይጠብቁ ወደ HTTP/1.1 ተተንታኝ ሊላኩ ይችላሉ።
- የHTTP/2 ስትሪም ምላሾች `ChunkTx`ንና የዘገየ ራስ መሰናክልን ይጠቀማሉ፣ የፍሰት ቁጥጥር ተቃውሞም አለ። ተቃራኒው ወገን ስትሪሙን ሲያስተላልፍ የንግድ ወገኑ ወዲያው ይቋረጣል።
- በ`hio_signal::ShutdownFlag` እና `watch_ctrl_c` በሚያቀርቡት Ctrl+C/SIGTERM ላክ አርጋማዎች በሰላም ይዘጋሉ፤ በመንገድ ላይ ያሉት ግንኙነቶች በማስወገጃ መስኮት ውስጥ እስኪያበቁ ድረስ ይጠብቃሉ።

## አጠቃቀም

የሚከተለው ምሳሌ `examples/hello.rs`ን ይወክላል።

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

ይህ crate በግልጽ ተቀባይነት የሚነዳውን `Server::on` እና `Server::with_listener` ብቻ ይሰጣል። በሚጠራው የአሁኑ ሮንቲም `bind` እና `with_ctrl_c`ን የሚወስዱትን ስራ የፊት-ገጽ [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) ይሰጣል፤ ይህም የፕሮቶኮል ፓኬጆች ወደ ፊት-ገጽ የተቃራኒ ጥገኝነት እንዳይኖራቸው ያደርጋል።

## መገናኛዎች

- `Router`፦ `new`፣ `with_state`፣ `route`፣ `get`፣ `post`፣ `put`፣ `delete`፣ `patch`፣ `head`፣ `nest`፣ `merge`፣ `layer`።
- `Server`፦ `on`፣ `with_listener`፣ `cfg`፣ `with_shutdown_flag`፣ `with_alt_svc`፣ `with_tls`፣ `local_addr`፣ `serve`፣ `serve_h3`።
- `H3Cfg`፦ `new`፣ `with_qpack`፤ የ`serve_h3` QUIC ኤንድፖይንት እና QPACK ሰንጠረዥ መለኪያዎች፤ የግንኙነት ዋጋ እና ጊዜ ገደቦች ሁሉ ከ `SrvCfg` ይወሰዳሉ።
- `Response`፦ `new`፣ `ok`፣ `text`፣ `from_vec`፣ `header`፣ `set_cookie`፣ `with_alt_svc`፣ `stream`፣ `stream_deferred`፣ `no_compress`፣ `on_stream_done`።
- `CompressCfg`፦ `new`፣ `disabled`፣ `with_enabled`፣ `with_min_len`፣ `with_pref_li`፣ `with_stream_batch_max`፣ `with_req_decompress`፣ `with_zstd`፣ `with_br`፣ `with_gzip`፤ በ`SrvCfg::with_compress` ይገጥማል።
- `CompressLayer`፦ `new`፣ `with_cfg`፣ `with_stack`፤ የግቤት-ምዝ ደረጃ ማቀናጫ ፕላና ሥርዓት፣ የአንድ ጫካ-ቅጣት ማቀናጫ አማራጭ ይሸኔላል፣ ወይም በቀላል `Codec` የተገደፈ ጫጭቢ `CodecStack` ይገጥማል።
- `StreamBody`፣ `ChunkTx` እና የማጠናቀቅ ተመላሽ ጥሪ፡ `channel`፣ `deferred`፣ `on_done`፣ `send`፣ `try_send`፣ `write_head`፣ `release_head`፣ `closed`፤ የተዘጋጀ ክፍል ከመላክ ቅድሚያ `header`፣ `set_cookie` እና `set_status` ጠገን ሊጠሩ ይችላሉ፣ ፍሰቱ ሲጠናቀቅ `StreamDone` እና `StreamOutcome` ወደ ተመላሽ ጥሪ ይላካሉ።
- `Layer` እና `Service`፦ የሚዲያዌር ውሎች፤ ውስጣዊውን አገልግሎት በእሴት ይሸፍናሉ።
- `Ctx`፦ `peer`፣ `method`፣ `path`፣ `query`፣ `body`፣ `header`፣ `state`፣ `param`፣ `attr`።
- `SrvCfg`፡ የጠያቂ ክፍል እና የግስጋሽ ላኪያ ቅጥያ፣ ትዕዛዝ አቆጣጠሪ፣ አንድ ጊዜ የመነሻ ክፍል፣ ሙሉ ክፍል ጠቀሳ ጠቀሳ፣ የመብሰብ ጊዜ፣ `with_max_stream_limit` ከ `with_compress` ጋር፤ `with_head_timeout` የ `head_timeout` ሙሉ ክፍል ጠቀሳ ጠቀሳ ይገባል፣ የTLS ምንጩ፣ ጥሩ HTTP/2 ጠያቂ፣ ከምንጩ በኋላ preface፣ ከመጀመሪያ ክፍል ቅንጅት እስከ ሙሉ የጠያቂ ክፍል ድረስ፣ HTTP/3 ለአንድ ጠያቂ ክፍል ከተመሳሳይ ጠቀሳ ጠቀሳ የተገደበ ነው፤ በተገናኘ ትዕዛዝ ላይ keep-alive የመገናኛ ጊዜ ከ `read_timeout` ብቻ የተገደበ ነው።
## የፋይል አደራደር

- `src/server.rs`፦ የ`Server` ታስሮ፣ ማዳመጥ፣ በሰላም መዝጋት እና ፕሮቶኮል መከፋፈል።
- `src/router.rs`፣ `src/layer.rs`፦ ጀነሪክ ሮውቲንግ፣ የሜቶድ ማዛመድ እና የሚዲያዌር ሽፋኖች።
- `src/ctx.rs`፣ `src/body.rs`፣ `src/http.rs`፦ የጥያቄ ዐውድ፣ የጥያቄ አካል እና የHTTP ስሪት ያሉ የጋራ ዓይነቶች።
- `src/compress.rs`፣ `src/compress_layer.rs`፡ የጥቀስ ፍርድ፣ የጠቀሳ ማጠቃሎች እና የመንገድ-ደረጃ ስትራቴጂ ንድፍ።
- `src/response.rs`፣ `src/write.rs`፦ የቡፈር ምላሽ፣ `StreamBody`፣ `ChunkTx` እና የራስጌ መጻፍ ማገጃ።
- `src/h1/`፦ የHTTP/1.1 ግንኙነት እና የራስጌ እይታ፤ የፍሬም ግራማር፣ የመስክ ማከፋፈል እና የchunked ዲኮዲንግ ከ`hio_http1` የተወሰዱ ሲሆን፣ `scan.rs` የአገልጋይን ልዩ ማሻሻያ ብቻ ይይዛል።
- `src/h2/`፦ የHTTP/2 ግንኙነት እና የፍሰት ሰንጠረዥ፤ `conn/` በማከፋፈያ፣ በፍሬም፣ በሕይወት ዑደት፣ በፓም እና በሁኔታ ተከፋልሏል።
- `src/h3/`፦ የHTTP/3 የራስጌ እይታ እና የመጻፊያ ኮሪቲኖች።

## ጥቀስ

`compress` ባህሪ በመጀመሪያ ጊዜ ይታሰባል። በእያንዳንዱ መልስ ለ `Accept-Encoding` በሰርቬር ትዕይይር `zstd`፣ `br`፣ `gzip` ከነ ሁሉ አንድ ጥቀስ ይተርጋናል፤ ከ `min_len` ትንሽ መልስ፣ ጥቀስ ያለበት፣ የRange መልስ፣ ጥቀስ-ፎርማት ማዕከል እና `no_compress` ተመዝግቦ የታቀፈ መልስ በጥሩ ይቆያል። ሁለጊዜ ተገናኝ ወደ ንድፍ መግባት (ከተጠፊ፣ ትዕይይር ሰንጠረዥ ካልቆዘበ፣ `min_len` በደረሰ፣ ሁኔታ እና ማዕከል ጥቀስ ሊከናወን)፣ በጠያቂ ያረጋገጠ ወይም በሰርቬር የተደገፈ ጥቀስ መያዝ ያለ፣ `Vary: Accept-Encoding` ይሳጣል፤ ከ `min_len` ትንሽ፣ ጥቀስ ሊከናወን ያልቻለ ማዕከል፣ `no_compress` ከ `disabled()` ይሆናል ይህን ይጻፍ። በጥቀስ ሳለ ጠንካራ `ETag` ይቀሌል።

`CompressLayer` የትኛውንም ዝርጊት ንድፍ ይቀይራል፡ `CompressCfg::disabled()` ጥቀስ ይጣፋል እና `Vary: Accept-Encoding` አይላክም፣ `min_len`፣ `pref_li` ከጥቀስ መስኮች ሰርቬር ቅንብሮችን ይቀይራሉ። `with_stack` የቁሳቸ `CodecStack` ያጠፋል፣ ይህ ንድፍ ተመጣጣኝ ጥቀስ ይተርጋናል እና ብሎ-ሰድፍ እና ፍሰት መልሶችን ይጠቀሳል፣ በተመሳሳይ ጠንካራ `ETag` ይቀሌል እና መልስን ይመዘግባል፣ ጽህ ሂደት ቀድሞ ያለውን ጥቀስ ሲያዩ ይሳጣል፣ ሁለተኛ ጥቀስ አይከናወንም፤ ተጠቃሚው ያንን ጥቀስ ሲረጋግጥ ጥሩ ይቆያል፣ `Vary: Accept-Encoding` አሁን ይጻፋል። ዘገባ ክፍል ከመልቀቅ ቅድሞ ሁኔታ እና ክፍሎችን ማስተካከል ስለሚቻል፣ የቁሳቸ ጥቀስ በጥሩ ይሸላል፡ `Content-Encoding` አይጻፍ፣ `Vary` አይጻፍ፣ `ETag` አይቀላ።

ብሎ-ሰድፍ መልሶች በሙሉ ይጠቀሳሉ፣ ከጥቀስ በኋላ አነስተኛ ከሆነ ወደ መጀመሪያ ይመለሳል። ፍሰት መልሶች እያንዳንዱ ክፍል ሲደርስ ክናል ይጠጣል፣ ጥቀሳ ይቆጥራል እና ወዲያውኑ ይጻፋል፣ ትንሽ ክፍሎች ውስጥ አቅጣጫዊ ክፍል ማሟላት አያሳልፍም፤ ዘገባ ክፍል ፍሰት በገናኛ በሙሉ ሲዘጋ ወደ ሙሉ ክፍል ይገባል፣ እና ትክክለኛውን `Content-Length` ይጻፋል።

`Content-Encoding` ያለበት የጠያቂ ግስጋሽ ከ `Ctx::body()` ወደ ግቤት ቅድሚያ ይተርጋል። ከሁለት ደረጃ በልጥ ይቀበላል፣ በተገላባጭ ቅደም ተከትል ይተርጋል፣ የተገልጸ ዘገባ ከ8 MiB አይቆጥርም፣ የተተርጎመ አውጭ ከ `SrvCfg::max_body_len` አይቆጥርም። ጠቀሳ ወይም ማዕከል ብዙ የተገላባጭ ጥቀስ `415` ይመልሳል፣ ከገደብ ያለ ማስፋፋት `413` ይመልሳል፣ ጠፍቶ ፍሬም `400` ይመልሳል፤ HTTP/1.1 ግርምት ከከጣ ትዕዛዝ ይዘጋ፣ HTTP/2 ከ HTTP/3 ቅድመ ፍሰት ብቻ ይቀናጥጣል።

## TLS

`tls` ባህሪ ከተቀላቀለ፣ `hio_tls::TlsAcceptor`ን ወደ `Server::with_tls` ያስተላልፉ። ካልተቀላቀለ ደግሞ የTLS ጥገኝነት አይካተትም።

## HTTP/2

`h2` ባህሪን ያቀላቅሉ። መነሻ ግንባታው አሁንም HTTP/1.1ን ብቻ ይይዛል፤ ካልተቀላቀለም ምንም ጥገኝነት አይጨመርም።

የTLS ግንኙነቶች በALPN መሠረት ይከፋፈላሉ፦ `h2` ከተስማማ የHTTP/2 ግንኙነት ይጀምራል፣ `http/1.1` ከተስማማ ወይም ፕሮቶኮል ካልተስማማ የHTTP/1.1 ይጀምራል፤ ሌሎች ፕሮቶኮሎች ደግሞ በቀጥታ ይዘጋሉ። አገልጋዩ የሚደግፋቸውን ፕሮቶኮሎች ዝርዝር በውስጣዊ ቋሚዎች ይገልጻል፦

```rust
// የrustls አገልጋይ ውቅር ይህ አገልግሎት የሚደግፋቸውን የALPN ፕሮቶኮሎች ይዘረዝራል።
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

ግልጽ ግንኙነት የ HTTP/2 የግንኙነት መቅድምን ይመረምራል፣ ባይት በባይት በማወዳደር በመጀመሪያው ያልተመሳሰለ ቦታ ያቆማል፣ ስለዚህ አጭር የ HTTP/1.1 ጥያቄ ተጨማሪ ባይቶችን ሳይጠብቅ ለ HTTP/1.1 ተንታኝ ይሰጣል፤ በመመርመር ጊዜ የተነበቡ ባይቶች እንዳሉ ለዚያ ተንታኝ ይመለሳሉ።

አስተናጋጁ በ HTTP/2 ጥያቄ ውስጥ `Version::Http2` ያነባል፣ ተመሳሳዩን `Ctx`、`Router`、`Response`、`StreamBody` እና `ChunkTx` መጠቀሙን ይቀጥላል። የተመረጠ ምላሽ እንደ አንድ `HEADERS` ፍሬም እና በፍሰት ቁጥጥር የተገደበ `DATA` ፍሬም ይቀመራል፤ ዥረት ምላሽ ራስጌ ከመላኩ በፊት የ تأخير ራስጌ እንቅፋትን ያከብራል፣ ከዚያም በተቃራኒው ወገን ፍሬም መጠን እና በግንኙነትና በዥረት ሁለት ደረጃ የመላኪያ መስኮት መሰረት እያንዳንዱን የውሂብ ብሎክ ይከፋፍላል፣ ተቃራኒው ወገን `RST_STREAM` ሲልክ ወዲያውኑ ያንን ዥረት ያቆማል፣ በንግድ በኩል ቀጣዩ `ChunkTx::send` `StreamClosed` ይመልሳል። `SrvCfg::with_max_stream_limit` በውጪ የሚታወቀውን የተመሳሳይ ጊዜ ዥረቶች ጣሪያ ያዘጋጃል።

በማቆሚያ ጊዜ ግንኙነቱ የመጀመሪያውን የተቀባይ ዥረት ቁጥር የያዘ `GOAWAY` ይልካል፣ አዲስ ዥረቶችን ይከለክላል፣ ተቀባይነት ያገኙ ዥረቶች እስኪጠናቀቁ ይጠብቃል፤ የዥረት ሰንጠረዡ ከባዶ ከሆነ ወይም የማፍሰሻ መስኮቱ ጊዜ ካለቀ በኋላ ግንኙነቱን ይዘጋል።

## HTTP/3

የ `h3` ባህሪን ማንቃት QUIC ማጓጓዣን እና የ HTTP/3 ፕሮቶኮል ቁልልን ለማገናኘት በቂ ነው፤ ሳይነቃ ግንባቱ ምንም የ HTTP/3 ወይም QUIC ኮድ አያካትትም።

`Server::serve_h3` ከ TCP ማዳመጫው ጋር በተመሳሳይ አድራሻ ላይ UDP ሶኬት ያስራል፣ እና ሁለቱንም ማጓጓዣዎች በአንድ ጊዜ ያንቀሳቅሳል። የ HTTP/1.1 እና HTTP/2 ግንኙነቶች በ TCP፣ የQUIC ግንኙነቶች በ UDP ያልፋሉ፣ እና ወደ HTTP/3 ጥያቄ ዥረቶች ይቀየራሉ። ሁለቱ ማጓጓዣዎች አንድ ዓይነት `Router`፣ አንድ ዓይነት የማቆሚያ ማብሪያ፣ እና አንድ ዓይነት `Ctx`、`Response`、`StreamBody` እና `ChunkTx` ይጋራሉ፦ አስተናጋጁ `Version::Http3` ያነባል፣ ሌሎቹ ባህሪያት ከ HTTP/1.1 እና HTTP/2 ጋር ፍጹም ተመሳሳይ ናቸው። የዘገዩ ምላሽ ራስጌዎች እና ዥረት ምላሽ አካላት ተመሳሳዩን የራስጌ መጻፍ እንቅፋት እና የስረዛ ትርጉም ይከተላሉ።

አንዳቸውም ዑደት ሲያበቃ `serve_h3` ቀሪዎቹን ማጓጓዣዎች ያቆማል እና ማብቂያውን ያመጣውን ስህተት ይመልሳል። መደበኛ ማቆም እና የQUIC ማፍሰስ መጠናቀቅ `Ok` ይመልሳሉ።

የQUIC TLS ውቅር `hio_h3::ALPN_H3` መዘርዘር አለበት። ደንበኛው በ `Alt-Svc` በኩል መጨረሻውን ካወቀ በኋላ በ UDP ተመሳሳዩን ወደብ ያገናኛል።

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` እና `Response::with_alt_svc` ለ HTTP/1.1、HTTP/2 እና HTTP/3 ምላሾች `Alt-Svc: h3=":PORT"; ma=86400` ያክላሉ። ምላሹ አስቀድሞ የ `alt-svc` መስክ ካለው ዋናው እሴት ይጠበቃል፣ ወደቡ 0 ከሆነ ችላ ይባላል። QUIC በተቃራኒ ፕሮክሲ ከተቋረጠ፣ የፕሮክሲውን የራሱን ወደብ ማስተላለፍ በቂ ነው።

ደንበኛው ለምላሽ ዥረት `STOP_SENDING` ሲልክ የHTTP/3 መጻፍ ኮሮቲን ወዲያውኑ ይነቃል። የመጻፍ ኮሮቲኑ የምላሽ አካል ተቀባይውን ይጥላል፣ በንግድ በኩል ቀጣዩ `ChunkTx::send` ወዲያውኑ `StreamClosed` ይመልሳል፣ ዥረት RPC አመንጪው ፈጽሞ የማይጠናቀቀውን ጥያቄ መጠበቅ አያስፈልገውም።

በሙቀት ዳግም ጅምር ወቅት የQUIC መጨረሻ በአገልጋዩ በሚሰጠው DCID ውስጥ ትውልድን እና ኮር ቁጥርን ይይዛል። የeBPF `SK_REUSEPORT` ፕሮግራም የአሮጌውን ትውልድ አጭር ራስጌ ፓኬቶች ቁልፎቻቸውን ወደያዘው ሶኬት ይመልሳል፣ አዲሶቹ የInitial ፓኬቶች ደግሞ የአሁኑን ትውልድ ይከተላሉ። የማቆሚያ ማብሪያው ከተነሳ በኋላ የአሮጌው መጨረሻ በመጀመሪያው የተቀባይ ዥረት ቁጥር `GOAWAY` ይልካል፣ አዲስ ጥያቄዎችን ይከለክላል፣ ተቀባይነት ያገኙትን ሁሉንም ዥረቶች ማገልገሉን ይቀጥላል፣ መጨረሻው ከተፈሰሰ በኋላ ይወጣል።
