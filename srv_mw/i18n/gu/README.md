[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![સરળ ચીની](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) નું સામાન્ય HTTP મિડલવેર: વિશ્વસનીય ક્લાઇન્ટ IP, CORS, અનુરોધ-શરીરના કદની મર્યાદા અને અનુરોધ-સમય લૉગિંગ.

મિડલવેર માત્ર અરજી-હેડર, કનેક્શનનો સામેનો અંત અને અરજી-ગુણધર્મો વાંચે છે; તે RPC ફ્રેમિંગ, ડિવાઇસ Cookie અને ચેકકોડને ઓળખતું નથી, તેથી સામાન્ય સર્વર એપ્લિકેશન અને RPC કર્નેલ એક જ સ્તરસમૂહ શેર કરી શકે છે.

## વિશેષતાઓ

- `RealIp` ક્રમવાર `CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For` ના અંતિમ ઘટકમાંથી ક્લાયન્ટ એડ્રેસ પાર્સ કરે છે, `ip:port` અને `[ipv6]:port` ની ટેક છે. ફક્ત વિશ્વાસ સ્પષ્ટપણે ચાલુ કરવામાં આવે ત્યારે જ પ્રોક્સી હેડ વાંચવામાં આવે છે; એકલ-મૂલ્ય હેડ બરાબર એક વાર જ હોવું જોઈએ અને સમગ્ય મૂલ્ય પાર્સ થવું જોઈએ, પુનરાવર્તન અથવા કોમા ધરાવતું હોય તો ગેરમાફ કરવામાં આવે. ઉપરના ક્રમ પ્રમાણે પ્રથમ અસ્તિત્વ ધરાવતું હેડ એકાદ્દાર પાર્સિંગ કરે છે; કોઈ ઉમેદવાર હેડ ન હોય અથવા તે પાર્સ ન થાય તો કનેક્શનના સામેના છેડે પરત જાય. અલગ હેડ પાર્સ કરવાની જરૂર હોય ત્યારે `RealIp::parse_head` કૉલ કરો.
- `set_real_ip` પાર્સ થયેલ `IpAddr` ને રિક્વેસ્ટ ગુણાંકમાં લખે છે, `real_ip_of` / `real_ip_of_attr` તે વાંચે છે અને સામેના છેડે ડૉરબેક કરે છે. `Ip` એડ્રેસને રિક્વેસ્ટ મૂલ્ય તરીકે વ્‍rap કરે છે.
- `Cors` `Access-Control-Request-Method` ધરાવતી પ્રિ-ફ્લેશ `OPTIONS` ને `204` પ્રતિસાદનથી જવાબ આપે છે અને પરવાનગી મંજૂર મેથોડ અને રિક્વેસ્ટ હેડ જાહેર કરે છે, સામાન્ય `OPTIONS` નિયમિત રૂપે રાઉટિંગમાં પ્રવેશે છે; `Cors::new` ડિફોલ્ટમાં કોઈ પણ સ્રોત માની લે છે અને ક્રેડેન્શિયલ્સ વિના, તેથી પ્રતિસાદનમાં `*` હોય છે અને ક્રેડેન્શિયલ્સ ફીલ્ડ નથી, ક્રેડેન્શિયલ્સ `with_credential(true)` દ્વારા સ્પષ્ટપણે ચાલુ કરવામાં આવે છે, ત્યારપછી વાઈલ્ડકાર્ત પોલિસી રિક્વેસ્ટ સ્રોતનો ઈકો કરે છે `*` ને બદલે. રિક્વેસ્ટ સ્રોત પર આધારિત પોલિસી સ્રોત ન હોવા છતાં પણ હંમેશા `Vary: Origin` મોકલે છે. પુનરાવર્તિત `Origin` ગેરમાફ કરવામાં આવે છે: તે પ્રિ-ફ્લેશેમાં ભાગ લેતું નથી, નોં ઈકો નથી. `CorsOrigin` કોઈ પણ સ્રોત, સ્રોત ઈકો અને નિર્ધિષ્ટ યાદી ટેક કરે છે. ડિફોલ્ટ રિક્વેસ્ટ હેડ માત્ર `content-type` માની લે છે, અન્ય હેડ `allow_header` દ્વારા સ્પષ્ટપણે ઉમેરવામાં આવે છે.
- `BodyLimit` દર્શાવેલ લંબાઈ અથવા પ્રાપ્ત રિક્વેસ્ટ બોડી મર્યાદા આડું કારણે `413` દ્વારા ગેરમાફ કરે છે.
- `TraceLog` `log` દ્વારા `hio_srv_mw::trace` ટાર્ગેટ પર મેથડ, પાથ, અંતિમ સ્ટેટસ કોડ, વિશ્લેષિત ક્લાઇન્ટ સરનામું અને વપરાયેલો સમય પ્રકાશિત કરે છે, અને સંરચિત kv દ્વારા પ્રતિભાવ બાઇટ કાઉન્ટ `byte` અને અસામાન્ય સ્ટ્રીમ પરિણામ `outcome` પણ સામેલ કરે છે. બિન-સ્ટ્રીમિંગ બફર્ડ પ્રતિભાવો માટે, મિડલવેર પાછું ફરે ત્યારે `byte` તરીકે `Response::body_len` લેવામાં આવે છે, જે સર્વરના અંતર્નિહિત કમ્પ્રેશન અને `CompressLayer::new` / `with_cfg` દ્વારા લખાણ તબક્કામાં થતા એન્કોડિંગ કરતાં વહેલું છે. જો કસ્ટમ સ્ટેક `CompressLayer::with_stack` નો ઉપયોગ કરતાં હોય અને બફર્ડ પ્રતિભાવના એન્કોડ થયેલા કદને પણ ગણતરીમાં લેવું હોય, તો `CompressLayer::with_stack` ને `TraceLog` ની અંદરના તબક્કામાં મૂકવું જોઈએ. સામાન્ય સ્ટ્રીમિંગ અને મોડી રાઇટ-હેડર પ્રતિભાવો માટે, લૉગ સ્ટ્રીમ પૂર્ણ અથવા રદ થયા પછી જારી કરવામાં આવે છે; વપરાયેલો સમય, સ્ટેટસ કોડ અને `byte` બધા કમ્પ્રેસ્ડ વાસ્તવિક નેટવર્ક-લખાયેલા બાઇટ્સ પ્રમાણે રેકોર્ડ થાય છે. લૉગ સ્તર સ્ટેટસ કોડ અને સ્ટ્રીમ પરિણામ પ્રમાણે સ્વયંભૂ `Info`, `Warn` (4xx અથવા `aborted`) અથવા `Error` (5xx અથવા `io_err`) તરીકે નક્કી થાય છે; ટાર્ગેટ પર `Error` સક્રિય ન હોય તો સમયનું માપન કરવામાં આવતું નથી.

## વપરાશ

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // ક્રેડેન્શિયલ્સ સાથેનો સ્રોત અને કેપ્ટચા હેડ સ્પષ્ટપણે પરવાનગી જોઈએ છે
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // પછીથી રજિસ્ટર થયેલા લેયર બહારના તબક્કામાં હોય છે; RealIp પહેલાં સરનામું વિશ્લેષે છે, જેથી TraceLog વાસ્તવિક ક્લાઇન્ટ IP રેકોર્ડ કરી શકે છે
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

આ લેય્સ સીધાં `hio_srv` ના રોઅ્ટર પર પણ લગાવી શકાય છે.

`Ip` એક્સ્ટ્રેક્ટર દ્વારા RPC કોરમાં જોડાય છે:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## ઇન્ટરફેસ

- `RealIp`:`new`, `trusted`, `with_trusted`, `parse_head`, `Layer` ઇમ્પ્લિમેન્ટ કરે છે.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: ટાઇપેડ લેખન અને વાંચન ફંક્શન; ગુણાંક કી આંતરિક કોન્સ્ટન્ટ છે, ફક્ત `IpAddr` સંગ્રહિત કરી શકાય.
- `Ip`: `get`, અને જાહેર સરનામું ફિલ્ડ; `hix::Extract` અમલમાં મૂકે છે, અને વ્યવસાયિક ફંક્શન્સ તેને `Ext<Ip>` દ્વારા સ્વીકારે છે.
- `Cors` અને `CorsOrigin`:`new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`:`new`.
- `TraceLog`:`new`.
