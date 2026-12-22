[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Enska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Einfaltt kínverskt](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Almennir HTTP-milliberðar í [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): áreiðanleg IP-tala viðskiptavins, CORS, takmörkun á stærð beiðnilykils og dagbókun um tíma beiðna.

Milliliðurinn les aðeins beiðnirhausar, aðila tengingar og beiðnieiginleika. Hann þekkir ekki RPC-ramma, cookie tækja né staðfestingarkóða og því geta venjuleg þjónustuhugbúnaðarforrit og RPC-kjarni deilt sama lagasetti.

## Eiginleikar

- `RealIp` greinir IP-tölu viðskiptavinnar í röð úr `CF-Connecting-IP`, `X-Real-IP` og síðasta liðnum í `X-Forwarded-For` og styður `ip:port` og `[ipv6]:port`. Aðeins þegar traust er skýrt virkjað eru hausar milligönguþjóna lesnir; einn haus verður að koma nákvæmlega einu sinni og greinast sem heilt gildi; endurteknir eða hausar með kommur eru hafnaðir. Fyrsti hausinn í röðinni sem finnst hefur einræðisrétt við greiningu; ef enginn hæfur hausur finnst eða ekki er hægt að greina hann er farið yfir á aðilann í tengingu. Til að greina haus sérstaklega skal kalla `RealIp::parse_head`.
- `set_real_ip` skrifar greinda `IpAddr`-gildið í beiðnieiginleika, `real_ip_of` / `real_ip_of_attr` lesa það og fara yfir á aðilann ef það vantar. `Ip` vefur tölu inn í beiðnigildi.
- `Cors` svara fyrirframstilltum `OPTIONS`-beiðnum sem bera `Access-Control-Request-Method` með `204` og tilkynni leyfðar aðferðir og beiðnirhausar; venjulegar `OPTIONS`-beiðnir fara í leiðingu eins og annars staðar. `Cors::new` leyfir sjálfgefið hvaða uppruna sem er án skýrslugagna; svörun berr þá `*` og engin skýrslugagnasvið eru sett. Skýrslugögn eru virkjuð með `with_credential(true)`; eftir það endurspeglar algildisstefnan uppruna beiðninnar í stað `*`. Stefnum sem byggjast á uppruna senda alltaf `Vary: Origin`, einnig þegar beiðnin ber enga uppruna. Endurteknir `Origin`-hausar eru hafnaðir: hvorki taka þeir þátt í fyrirframstillingu né endurspeglast. `CorsOrigin` styður hvaða uppruna sem er, endurspeglingu upprunans og fasta lista. Sjálfgefið eru aðeins `content-type`-hausar leyfðir; aðrir hausar verða bættir við með `allow_header`.
- `BodyLimit` hafnar beið með `413` þegar tilgreind stærð eða mótekinn beiðnilykill fer yfir takmörkin.
- `TraceLog` skrifar með `log` á markmiðið `hio_srv_mw::trace` aðferð, slóð, lokastöðukóða, greinda IP-tölu viðskiptavins og tíma sem beiðnin tók, og fylgir skipulögðum kv-gögnum með fjölda svarsbahta `byte` og niðurstöðu óvenjulegrar streymisvinnslu `outcome`. Fyrir gögn sem eru ekki streymd heldur geymd í buffri tekur `byte` gildið `Response::body_len` þegar milliberðirinn skilar svari, áður en innbyggt þjöppun þjónustunnar og kóðun með `CompressLayer::new` / `with_cfg` í skriffasanum verður. Ef sérsniðin stakki er notuð með `CompressLayer::with_stack` og miðað er við lengd eftir kóðun buffurðu svars, skal setja `CompressLayer::with_stack` innra við `TraceLog`. Fyrir venjuleg streymissvör og svar sem seinka höfuðskrift er dagbókin send seinni tíma, þegar streymi lýkur eða er stöðvað; þá eru tími, stöðukóði og `byte` skráð út frá raunverulegum fjölda bahta sem voru þjöppaðir og skrifnar út. Dagbókunarstig velst sjálfkrafa eftir stöðukóða og niðurstöðu streymis: `Info`, `Warn` (4xx eða `aborted`) eða `Error` (5xx eða `io_err`); ef markmiðið hefur ekki virkjað `Error` er tíminn ekki mældur.

## Notkun

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Upprunar með skýrslugögnum og staðfestingarkóða þurfa að vera skýrt leyfðir
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lög sem skráð eru síðar falla utan í ysta lagið; RealIp greinir fyrst tölu svo TraceLog geti skráð raunverulega IP-tölu viðskiptavins.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Þessi lög má einnig festa beint á leiðirann í `hio_srv`.

`Ip` tengist RPC-kjarnanum með útdrátti:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Viðmót

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, útfærir `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: gerðarbundnar aðgerðir til að skrifa og lesa; eiginleikalykillinn er innri fasti og aðeins `IpAddr` má geyma í honum.
- `Ip`: `get` og opinberir reitar fyrir tölu; útfærir `hix::Extract` svo viðskiptafall geti tekið við með `Ext<Ip>`.
- `Cors` og `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
