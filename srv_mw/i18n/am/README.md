[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![እንግሊዝኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![ቀላል ቻይንኛ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) የተለመደ HTTP መካከለኛ ማሽግ፦ የተቀናበሩ የደንበኛ IP አድራሻዎች፣ CORS፣ የጥያቄ አካል መጠን ገደብ እና የጥያቄ ጊዜ መዝገብ።

መካከለኛው ማሽን የጥያቄ ራስን፣ የተያያዘውን ጎን እና የጥያቄ ባህሪያትን ብቻ ያንብባል፤ የRPC ፍሬም መከፋፈልን፣ የመሣሪያ Cookieን እና የማረጋገጫ ኮድን አይታወቅም፤ ስለዚህ የተለመዱ የአገልጋይ መተግበሪያዎች እና የRPC ከርነል ተመሳሳይ ንብርብርን መጠቀም ይችላሉ።

## ባህሪያት

- `RealIp` በቅደም ተከተል ከ`CF-Connecting-IP`፣ `X-Real-IP` እና `X-Forwarded-For` የመጨረሻ አባል የደንበኛውን አድራሻ ይተነትናል፤ `ip:port` እና `[ipv6]:port`ን ይደግፋል። የፕሮኢ ራስን የሚያንብበው ማመካኛ በግልጽ ሲነቃ ብቻ ነው፤ የአንድ እሴት ራስ በትክክል አንድ ጊዜ መከሰትና በሙሉ መተንተን አለበት፤ ተደጋጋሚ ወይም ኮማ ያለው ይገደባል። ከላይ በተጠቀሰው ቅደም ተከተል የሚገኘው የመጀመሪያው ራስ ብቻ ይተነትናል፤ የሚተነትን ራስ ከሌለ ወይም መተንተን ካልተቻለ ወደ የተያያዘው ጎን ይመለሳል። ራስን በተናጠል ለመተንተን `RealIp::parse_head`ን ይጠቀሙ።
- `set_real_ip` የተተነተነውን `IpAddr` ወደ ጥያቄ ባህሪያት ይጽፋል፤ `real_ip_of` / `real_ip_of_attr` ይነባሉ እና ወደ የተያያዘው ጎን ይመለሳሉ። `Ip` አድራሻውን እንደ ጥያቄ እሴት ይያዛል።
- `Cors` `Access-Control-Request-Method` ያለውን የቅድመ ፈተና `OPTIONS` በ`204` ምላሽ ይመለሳል፣ የሚፈቀዱትን ዘዴዎች እና የጥያቄ ራሶችንም ይገልጻል፤ የተለመደው `OPTIONS` ደግሞ እንደተለመደው ወደ ሩት ይገባል። `Cors::new` በነባሪ ማንኛውንም ምንጭ ያስፈቅዳል እና ማረጋገጫ አያካትትም፤ ስለዚህ ምላሹ `*`ን ይይዛል እና የማረጋገጫ ሜዳ አይኖረውም። ማረጋገጫ በ`with_credential(true)` በግልጽ ይነቃል፤ ከዚያ በኋላ የሁሉንም የሚይዝ ፖሊሲ `*`ን ሳይሆን የጥያቄውን ምንጭ ይመልሳል። በጥያቄ ምንጭ ላይ የሚመሰረት ፖሊሲ፣ ጥያቄው ምንጭ ባይኖረውም `Vary: Origin`ን ሁልጊዜ ይልካል። ተደጋጋሚ `Origin` ይገደባል፤ በቅድመ ፈተናም ሆነ በምላሽ አይካተትም። `CorsOrigin` ማንኛውንም ምንጭ፣ የምንጭን መመለስ እና ቋሚ ዝርዝርን ይደግፋል። በነባሪ የጥያቄ ራስ `content-type`ን ብቻ ይፈቅዳል፤ ሌሎች ራሶች በ`allow_header` በግልጽ ይጨመራሉ።
- `BodyLimit` የተገለጸው መጠን ወይም የተቀበለው የጥያቄ አካል ገደቡን ሲያልፍ በ`413` ይገደባል።
- `TraceLog` በ`log` አማካይነት በ`hio_srv_mw::trace` ዒላማ ላይ ዘዴውን፣ መንገዱን፣ የመጨረሻውን የሁኔታ ኮድ፣ የተተረጎመውን የደንበኛ አድራሻ እና የጊዜ መጠን ያሳያል፤ እንዲሁም በተደራጅ kv ቅርጽ የምላሹን የባይት ብዛት `byte` እና የወደቀውን የፍሰት ውጤት `outcome` ያካትታል። ለወደቁ ፍሰት ያልሆኑ የቡፈር ምላሾች፣ `byte` በመካከለኛው ማሽግ ሲመለስ `Response::body_len`ን ይወስዳል፤ ይህም ከአገልጋዩ የውስጥ ማጠናከሪያ እና ከ`CompressLayer::new` / `with_cfg` በጽሑፍ ማስገቢያ ደረጃ በቀደመ ደረጃ ነው። የተለየ ስታክ `CompressLayer::with_stack`ን ተጠቅመው የቡፈር ምላሹን ከተጠናከረ በኋላ ያለውን ርዝመት ማካተት ከፈለጉ፣ `CompressLayer::with_stack`ን በ`TraceLog` ውስጣዊ ንብርብር ላይ ማስቀመጥ ይኖርባቸዋል። ለተለመዱ የፍሰት እና ለዘግይቶ የሚጻፉ የራስ ምላሾች፣ መዝገቡ እስከ ፍሰቱ መጨረሻ ወይም መቋረጥ ድረስ ይዘገያል፤ የጊዜ መጠኑ፣ የሁኔታ ኮዱ እና `byte` ሁሉም በተጠናከረ በእውነት በመስመር ላይ ከተጻፈው የባይት ብዛት ይመዘገባሉ። የመዝገቡ ደረጃ በሁኔታ ኮዱ እና በፍሰቱ ውጤት በራሱ `Info`፣ `Warn` (4xx ወይም `aborted`) ወይም `Error` (5xx ወይም `io_err`) ይሆናል፤ ዒላማው `Error`ን ካልተከፈተ የጊዜ መጠን አይለካም።

## አጠቃቀም

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // ማረጋገጫ ያለው ምንጭ እና የማረጋገጫ ኮድ ራስ በግልጽ መፈቀድ አለባቸው
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // በኋላ የተመዘገቡ ንብርብሮች ውጫዊ ንብርብር ላይ ይገኛሉ፤ RealIp መጀመሪያ አድራሻውን ሲተረጎም ብቻ TraceLog እውነተኛውን የደንበኛ IP መዝግብ ይችላል
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

እነዚህ ንብርብሮች በቀጥታ በ`hio_srv` ሩተር ላይም ሊገጠሙ ይችላሉ።

`Ip` በኤክስትራክተር አማካይነት ወደ RPC ከርነል ይገናኛል፦

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## መገናኛዎች

- `RealIp`፦ `new`፣ `trusted`፣ `with_trusted`፣ `parse_head`፤ `Layer`ን ያግኛል።
- `set_real_ip`፣ `real_ip_of`፣ `real_ip_of_attr`፦ የዓይነት ያላቸው የመጻጫ እና የመነባቂ ተግባራት፤ የባህሪያት ቁልፉ የውስጥ ቋሚ ሲሆን `IpAddr`ን ብቻ ማከማቸት ይችላል።
- `Ip`፦ `get` እና የሚገኙት የአድራሻ ሜዳዎች፤ `hix::Extract`ን ያገናዝባል፣ የንግድ ፋንክሽኖችም `Ext<Ip>` አማካይነት ይቀበሉታል።
- `Cors` እና `CorsOrigin`፦ `new`፣ `with_origin`፣ `allow_method`፣ `allow_header`፣ `with_credential`፣ `with_max_age`።
- `BodyLimit`፦ `new`።
- `TraceLog`፦ `new`።
