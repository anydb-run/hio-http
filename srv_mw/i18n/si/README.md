[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ඉංග්‍රීසි](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![සරල චීන](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) හි සාමාන්‍ය HTTP මැදිස්ථාන: විශ්වාසදායක පාරිභෝගික IP, CORS, ඉල්ලීම් සිරුරු ප්‍රමාණ සීමා සහ ඉල්ලීම් කාල ලොග්.

මැදිස්ථානය ඉල්ලීම් ශීර්ෂ, සම්බන්ධතා පාර්ශ්වය සහ ඉල්ලීම් ගුණාංග පමණක් කියවයි; RPC කැටිකරණය, උපාංග Cookie සහ තහවුරු කේත නොදන්නා බැවින් සාමාන්‍ය සේවාදායක යෙදුම් සහ RPC න්‍යෂ්ටිය එකම ස්තර සමූහයක් බෙදාගත හැක.

## ලක්ෂණ

- `RealIp` විසින් `CF-Connecting-IP`, `X-Real-IP` සහ `X-Forwarded-For` හි අවසාන අගය අනුක්‍රමයෙන් විශ්ලේෂණය කර පාරිභෝගික ලිපිනය ලබාගනී; `ip:port` සහ `[ipv6]:port` ද සහාය දක්වයි. විශ්වාසදායක ශීර්ෂ ක්‍රියාත්මක කිරීමට පැහැදිලිව සක්‍රිය කළ විට පමණක් ප්‍රොක්සි ශීර්ෂ කියවයි; තනි අගයක් සහිත ශීර්ෂයක් නිශ්චිතව එක් වරක් පෙනී සිටිය යුතු අතර, සම්පූර්ණ අගය ලෙස විශ්ලේෂණය කළ යුතුය. ප්‍රමාණයක් නැති නැතහොත් කොමා සහිත ශීර්ෂයක් ප්‍රතික්ෂේප වේ. ඉහත අනුක්‍රමයේ පළමුව පවතින ශීර්ෂය විශ්ලේෂණයට පමණක් භාවිත වේ; තෝරාගැනීමට ශීර්ෂ නැති නැතහොත් එය විශ්ලේෂණය කළ නොහැකි නම් සම්බන්ධතා පාර්ශ්වයට ආපසු යයි. ශීර්ෂයක් වෙනම විශ්ලේෂණය කිරීමට `RealIp::parse_head` කැඳවනු ලැබේ.
- `set_real_ip` විසින් විශ්ලේෂණය කළ `IpAddr` ඉල්ලීම් ගුණාංගයට ලියයි; `real_ip_of` / `real_ip_of_attr` ඒවා කියවා, අවශ්‍ය නම් සම්බන්ධතා පාර්ශ්වයට ආපසු යයි. `Ip` විසින් ලිපිනය ඉල්ලීම් අගයක් ලෙස වසාගනී.
- `Cors` විසින් `Access-Control-Request-Method` සහිත පූර්ව-පරීක්ෂණ `OPTIONS` ඉල්ලීමකට `204` ප්‍රතිචාරයක් ලබාදී, අවසර දී ඇති ක්‍රියාමාර්ග සහ ඉල්ලීම් ශීර්ෂ ප්‍රකාශ කරයි; සාමාන්‍ය `OPTIONS` ඉල්ලීම් සාමාන්‍ය පරිදි මාර්ගගත වේ. `Cors::new` ඩිෆෝල්ට් වශයෙන් ඕනෑම මූලාශ්‍රයකට අවසර දෙන අතර සහතික නොගෙන යයි; එබැවින් ප්‍රතිචාරයේ `*` ඇති අතර සහතික ක්ෂේත්‍ර නොමැත. සහතික `with_credential(true)` මඟින් පැහැදිලිව සක්‍රිය කළ පසු, වැල්ඩ්කාඩ් උපායමාර්ගය `*` වෙනුවට ඉල්ලීම් මූලාශ්‍රය ප්‍රතිචාරයේ පෙන්වයි. ඉල්ලීම් මූලාශ්‍රය මත රඳා පවතින උපායමාර්ග, ඉල්ලීමකට මූලාශ්‍රයක් නොතිබුණත් සැමවිටම `Vary: Origin` යවයි. `Origin` ප්‍රමාණයක් නැවත පැමිණියහොත් එය ප්‍රතික්ෂේප වේ: එය පූර්ව-පරීක්ෂණයට සහභාගී නොවන අතර ප්‍රතිචාරයේද පෙන්වන්නේ නැත. `CorsOrigin` ඕනෑම මූලාශ්‍රයක්, මූලාශ්‍රය ප්‍රතිචාරයේ පෙන්වීම සහ ස්ථාවර ලැයිස්තු සහාය දක්වයි. ඩිෆෝල්ට් ඉල්ලීම් ශීර්ෂ අතර `content-type` පමණක් අවසර දී ඇත; අනෙකුත් ශීර්ෂ `allow_header` මඟින් පැහැදිලිව එක් කළ යුතුය.
- `BodyLimit` විසින් නිවේදිත දිග හෝ ලැබුණු ඉල්ලීම් සිරස්තලය සීමාව ඉක්මවන විට `413` මඟින් ප්‍රතික්ෂේප කරයි.
- `TraceLog` විසින් `log` හරහා `hio_srv_mw::trace` ඉලක්කය මත ක්‍රියාපටිපාටිය, මාර්ගය, අවසාන තත්ත්ව කේතය, විශ්ලේෂණය කළ පාරිභෝගික ලිපිනය සහ කාලය ප්‍රකාශ කරයි; එමෙන්ම ව්‍යුහගත kv හරහා ප්‍රතිචාර බයට් සංඛ්‍යාව `byte` සහ අසාමාන්‍ය ප්‍රවාහ අවසානය `outcome` ද එකතු කරයි. ප්‍රවාහ නොවන බෆර් කළ ප්‍රතිචාර සඳහා, මැදිස්ථානය ආපසු ලබා දෙන විට `byte` අගය `Response::body_len` ලෙස ගනු ලැබේ; මෙය සේවාදායකයේ අභ්‍යන්තර සම්පීඩනය සහ `CompressLayer::new` / `with_cfg` විසින් ලිවීමේ අදියරේ සිදු කරන කේතනයට පෙරය. කස්ටම් තට්ටුවක් වන `CompressLayer::with_stack` භාවිතා කර බෆර් කළ ප්‍රතිචාරය කේතනය කළ පසු දිග ද ගණනය කිරීමට අවශ්‍ය නම්, `CompressLayer::with_stack` `TraceLog` හි ඇතුළත තැබිය යුතුය. සාමාන්‍ය ප්‍රවාහ සහ ප්‍රමාදිත හෙඩර් ලිවීමේ ප්‍රතිචාර සඳහා, ලොග් ප්‍රවාහය අවසන් වීමෙන් හෝ අත්හිටුවීමෙන් පසු ප්‍රකාශ කරනු ලැබේ; කාලය, තත්ත්ව කේතය සහ `byte` සියල්ලම සම්පීඩනය කළ පසු සැබෑ ලයින් මත ලිවූ බයට් අනුව වාර්තා කෙරේ. තත්ත්ව කේතය සහ ප්‍රවාහ අවසානය අනුව ලොග් මට්ටම ස්වයංක්‍රීයව `Info`, `Warn` (4xx හෝ `aborted`) හෝ `Error` (5xx හෝ `io_err`) ලෙස තෝරාගනු ලැබේ; ඉලක්කයේ `Error` මට්ටම සක්‍රිය නොවේ නම් කාලය මනිනු නොලැබේ.

## භාවිතය

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // සහතික සහිත මූලාශ්‍ර සහ තහවුරු කේත ශීර්ෂ පැහැදිලිව අවසර දිය යුතුය
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // පසුව ලියාපදිංචි කළ තට්ටු පිටත තට්ටුවේ පිහිටයි; RealIp පළමුව ලිපිනය විශ්ලේෂණය කළ පසුව පමණක් TraceLog විසින් සැබෑ පාරිභෝගික IP වාර්තා කළ හැකිය
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

මෙම ස්තර `hio_srv` හි මාර්ගගතකරුට කෙළින්ම සවි කළ හැක.

`Ip` විශ්ලේෂකයක් හරහා RPC න්‍යෂ්ටියට සම්බන්ධ වේ:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## අතුරුමුහුණත්

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` ක්‍රියාත්මක කරයි.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: වර්ගීකෘත ලිවීම් සහ කියවීම් ශ්‍රිත; ගුණාංග යතුරු අභ්‍යන්තර නියත වන අතර `IpAddr` පමණක් ගබඩා කළ හැක.
- `Ip`: `get`, සහ ප්‍රසිද්ධ ලිපින ක්ෂේත්‍ර; `hix::Extract` ක්‍රියාත්මක කරයි, ව්‍යාපාරික ශ්‍රිත `Ext<Ip>` මඟින් ඒවා පිළිගනී.
- `Cors` සහ `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
