[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Simplifiseerde Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) se algemene HTTP-middelware: betroubare kliënt-IP, CORS, versoekliggaamgrootte-beperking en versoekduurlogboek.

Die middelware lees slegs versoekkoppe, die teenoorgestelde kant van die verbinding en versoekeienskappe; dit ken nie RPC-framing, toestelkoekies of verifikasiekodes nie. Gevolglik kan gewone bedienertoepassings en die RPC-kern dieselfde laagstel gedeel.

## Kenmerke

- `RealIp` ontleed die kliëntadres opeenvolgend uit `CF-Connecting-IP`, `X-Real-IP` en die laaste item van `X-Forwarded-For`; dit ondersteun `ip:port` en `[ipv6]:port`. Proxykoppe word slegs gelees wanneer vertroue uitdruklik aangeskakel is; 'n enkele waardekop moet presies een keer voorkom en as 'n volledige waarde ontleed word — herhaling of komma's lei tot verwerping. Die eerste kop wat volgens bogenoemde volgorde teenwoordig is, word uitsluitlik gebruik vir ontleed; as geen kandidaatkop teenwoordig is nie of dit nie ontleed kan word nie, val dit terug op die teenoorgestelde kant van die verbinding. Roep `RealIp::parse_head` aan om 'n kop afsonderlik te ontleed.
- `set_real_ip` skryf die reeds ontleede `IpAddr` na die versoekeienskappe; `real_ip_of` / `real_ip_of_attr` lees dit met terugval na die teenoorgestelde kant. `Ip` verpak die adres as 'n versoekwaarde.
- `Cors` beantwoord voorafgaande `OPTIONS`-versoeke wat `Access-Control-Request-Method` bevat met `204` en maak toegelate metodes en versoekkoppe bekend; gewone `OPTIONS`-versoeke gaan soos gewoonlik na die roete. `Cors::new` staan standaard enige bron toe sonder geloofwaardigheidsinligting; die antwoord bevat gevolglik `*` en geen geloofwaardigheidsveld nie. Geloofwaardigheidsinligting word uitdruklik aangeskakel met `with_credential(true)`; daarna sal die wildkaartbeleid die versoekbron weerspieël in plaas van `*`. 'n Beleid wat op die versoekbron staatmaak stuur altyd `Vary: Origin`, selfs as die versoek geen bron bevat nie. Herhalende `Origin`-waardes word geweier: hulle neem nie aan die voorafgaande toets deel nie en word ook nie weerspieël nie. `CorsOrigin` ondersteun enige bron, bronweerspieëling en 'n vaste lys. Standaard word slegs `content-type` onder versoekkoppe toegelaat; ander koppe moet uitdruklik met `allow_header` bygevoeg word.
- `BodyLimit` verwerp die versoek met `413` wanneer die verklaarde lengte of die reeds ontvang versoekliggaam die beperking oorskry.
- `TraceLog` gebruik `log` om op die `hio_srv_mw::trace`-teiken die metode, pad, finale statuskode, ontbinde kliëntadres en duur uit te voer, en voeg gestruktureerde kv-data by met die responsbyte-aantal `byte` en die afloop van 'n abnormale stroom `outcome`. Vir nie-stromende, gebufferde responses neem `byte` by die middelware se terugkeer `Response::body_len` aan, vóór die bediener-intrede kompressie en die kodering deur `CompressLayer::new` / `with_cfg` tydens die uitskrifstadium; indien 'n aangepaste stak `CompressLayer::with_stack` gebruik word en die lengte van 'n gebufferde respons ná kodering ingesluit moet word, moet `CompressLayer::with_stack` binne die binneste laag van `TraceLog` geplaas word. Vir gewone stromende en late-kopresponses word die logboek uitgestel tot ná die einde of onderbreking van die stroom, en die duur, statuskode en `byte` word almal volgens die werklike, gekomprimeerde aanlyn-uitgeskryfde byte aangeteken; die logvlak word outomaties bepaal deur die statuskode en stroomafloop as `Info`, `Warn` (4xx of `aborted`) of `Error` (5xx of `io_err`); indien `Error` op die teiken nie aangeskakel is nie, word die duur nie gemeet nie.

## Gebruik

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Bronne met geloofwaardigheidsinligting en verifikasiekodekoppe moet uitdruklik toegelaat word
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lae wat later geregistreer word, lê buite; RealIp ontleed eers die adres, sodat TraceLog die werklike kliënt-IP kan aanteken.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Hierdie lae kan ook direk aan die `hio_srv`-roeteerder gekoppel word.

`Ip` word deur middel van 'n onttreker by die RPC-kern aangesluit:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Koppelvlakke

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, implementeer `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: getipeerde skryf- en leesfunksies; die eienskapsleutel is 'n interne konstante en kan slegs `IpAddr` bevat.
- `Ip`: `get`, asook die openbare adresvelder; implementeer `hix::Extract`, sodat sakefunksies dit as `Ext<Ip>` kan ontvang.
- `Cors` en `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
