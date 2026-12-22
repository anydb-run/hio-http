[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Saesneg](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Tsieinëeg Symlifeg](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Canolgyffurddiwr HTTP cyffredinol [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP cleint hyfforddus, CORS, terfyngion maint corff cais a logiau oedran cais.

Mae'r canolwedd ond yn darllen pennau cais, pâr cyswllt a nodweddion cais; nid yw'n adnabod fframio RPC, cwcis dyfeisiau na chodau dilysu, felly gall apiau gweinydd cyffredin a chraidd RPC gyfrannu'r un set o haenau.

## Nodweddion

- Mae `RealIp` yn dadansoddi cyfeiriad y cleient yn dilyn y drefn o `CF-Connecting-IP`, `X-Real-IP` ac y termyn olaf o `X-Forwarded-For`, gan gefnogi `ip:port` a `[ipv6]:port`. Dim ond pan fydd ymddiriedaeth wedi'i actifadu'n benodol y darllenir pennau asiant; rhaid i benod un-gwerth ymddangos unwaith yn union a'i dadansoddi'n llwyr, a gwrthodir ailadrodd neu gynnwys coma. Y benod gyntaf sy'n bodoli yn y drefn uchod sy'n cymryd rheolaeth ar y dadansodiad; os nad oes benod ymgeisio neu os na ellir ei dadansoddi, mae'n dychwelyd i'r pâr cyswllt. Os oes angen dadansoddi benod ar wahân, galwch `RealIp::parse_head`.
- Mae `set_real_ip` yn ysgrifennu'r `IpAddr` a ddadansoddir i nodweddion y cais, ac mae `real_ip_of` / `real_ip_of_attr` yn ei darllen gan dychwelyd i'r pâr cyswllt. Mae `Ip` yn lapio'r cyfeiriad fel gwerth cais.
- Mae `Cors` yn ymateb â `204` i geisiadau rhag-sgrinio `OPTIONS` sy'n cynnwys `Access-Control-Request-Method`, gan gyhoeddi'r dulliau a'r pennau cais a ganiateir; mae ceisiadau `OPTIONS` cyffredin yn mynd ymlaen i'r llwybr fel arfer. Yn ddiofyn, mae `Cors::new` yn caniatáu unrhyw ffynhonnell heb gredydion, felly mae'r ymateb yn cario `*` heb ffeil credydion; mae credydion yn cael eu actifadu'n benodol gan `with_credential(true)`, ac yna mae'r polisi cyffredinol yn adlewyrchu ffynhonnell y cais yn hytrach na `*`. Mae polisi sy'n dibynnu ar ffynhonnell y cais yn anfon `Vary: Origin` bob amser, hyd yn oed os nad oes ffynhonnell yn y cais. Gwrthodir `Origin` ailadroddol: nid yw'n cymryd rhan yn y rhag-sgrinio ac nid yw'n cael ei adlewyrchu. Mae `CorsOrigin` yn cefnogi unrhyw ffynhonnell, adlewyrchu ffynhonnell a rhestr sefydlog. Yn ddiofyn, dim ond `content-type` y caniateir ymhlith bennau cais; rhaid ychwanegu pennau eraill yn benodol drwy `allow_header`.
- Mae `BodyLimit` yn gwrthod â `413` os yw'r hyd a ddatganwyd neu'r corff cais a dderbyniwyd yn fwy na'r cyfyngiad.
- `TraceLog` yn allbwn dull, llwybr, cod statws terfynol, cyfeiriad cleint wedi'i ddatgyfleu a'r oedran trwy `log` ar ddarged `hio_srv_mw::trace`, gyda `kv` strwythurol sy'n cynnwys nifer bytteb ymateb `byte` a chanlyniad llif annormal `outcome`. Ar gyfer ymatebion bfferfiedig anllifo, tynir `byte` o `Response::body_len` pan adyen y canolgyffurddiwr, cyn gwasgu fewnosodedig y gweinydd a chodi `CompressLayer::new` / `with_cfg` yn y cam allbwn; os defnyddir stac custom `CompressLayer::with_stack` a gwensir cynhwysu hyd ar ôl codi ymatebion bfferfiedig, dylai `CompressLayer::with_stack` gael ei leoli mewnol i `TraceLog`. Ar gyfer ymatebion llifo arferol a phen cynnwad, mae'r log yn cael ei hanfon ar ôl terfyn neu atal y llif; cofnodir oedran, cod statws a `byte` fel bytteb go iawn a wreddodd ar y rhwydwaith ar ôl gwasgu; rhoddwyddir lefel y log yn awtomatig yn ôl cod statws a chanlyniad y llif: `Info`, `Warn` (4xx neu `aborted`) neu `Error` (5xx neu `io_err`); pan nad yw `Error` wedi'i anfon ar y targed, nid yw'r oedran yn cael ei fesur.

## Defnydd

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Mae ffynhonnell â credydion a phennau cod dilysu yn rhaid eu caniatáu'n benodol
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Mae haenau wedi'u clistreo'n ddiweddarach yn y haen allanol; RealIp yn datgyfleu'r cyfeiriad yn gyntaf, er mwyn i TraceLog gofnodi IP go iawn y cleint
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Gellir hefyd gysylltu'r haenau hyn yn uniongyrchol â llwybrwr `hio_srv`.

Mae `Ip` yn cysylltu â chraidd RPC drwy dynnudd:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Rhyngwynebau

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, gan weithredu `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: ffwythiannau ysgrifennu a darllen tebygiedig; mae allwedd y nodwedd yn gysonyn mewnol, a dim ond `IpAddr` y gellir ei storio ynddi.
- `Ip`: `get`, a'r meysydd cyfeiriad cyhoeddus; yn gweithredu `hix::Extract`; mae swyddogaethau busnes yn ei derbyn drwy `Ext<Ip>`.
- `Cors` a `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
