[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelsk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Simpliceret kinesisk](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Generisk HTTP-middleware i [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): pålidelig klient-IP, CORS, begrænsning af requestbody-størrelse og logning af request-varighed.

Middleware-laget læser kun forespørgselsoverskrifter, forbindelsens modpart og forespørgselsattributter. Det kender ikke til RPC-fragmentering, enhedscookies eller bekræftelseskoder, så almindelige serverapplikationer og RPC-kernen kan dele det samme lag.

## Funktioner

- `RealIp` analyserer klientadressen i rækkefølge fra `CF-Connecting-IP`, `X-Real-IP` og den sidste post i `X-Forwarded-For`. Den understøtter `ip:port` og `[ipv6]:port`. Proxyoverskrifter læses kun, hvis tillid eksplicit aktiveres. En overskrift med én værdi skal forekomme præcis én gang og analyseres som en hel værdi; gentagelser eller kommaer medfører afvisning. Den første eksisterende overskrift i ovenstående rækkefølge står alene for analysen. Hvis der ikke findes nogen kandidatoverskrift, eller den ikke kan analyseres, falder den tilbage på forbindelsens modpart. Når overskriften skal analyseres separat, kaldes `RealIp::parse_head`.
- `set_real_ip` skriver den analyserede `IpAddr` til forespørgselsattributterne, mens `real_ip_of` / `real_ip_of_attr` læser den og falder tilbage på modparten. `Ip` indhyller adressen som en forespørgselsværdi.
- `Cors` besvarer forudgående `OPTIONS`-forespørgsler med `Access-Control-Request-Method` med statuskode `204` og oplyser de tilladte metoder og forespørgselsoverskrifter. Almindelige `OPTIONS`-forespørgsler sendes som normalt videre til routingen. `Cors::new` tillader som standard alle oprindelser uden legitimationsoplysninger, hvorfor svaret indeholder `*` og ingen legitimationsfelter. Legitimationsoplysninger aktiveres eksplicit med `with_credential(true)`. Derefter gengiver den globale strategi forespørgslens oprindelse i stedet for `*`. Strategier, der afhænger af forespørgslens oprindelse, sender altid `Vary: Origin`, selv når forespørgslen ikke indeholder nogen oprindelse. Gentagne `Origin`-værdier afvises: De medvirker hverken i forudgående kontrol eller gengives. `CorsOrigin` understøtter enhver oprindelse, gengivelse af oprindelsen og en fast liste. Som standard tillades kun `content-type` blandt forespørgselsoverskrifter; andre overskrifter føjes eksplicit til med `allow_header`.
- `BodyLimit` afviser forespørgslen med `413`, hvis den deklarerede længde eller det modtagne forespørgselsindhold overskrider grænsen.
- `TraceLog` bruger `log` til at skrive metoden, stien, den endelige statuskode, den oprettede klientadresse og den brugte tid ud på målet `hio_srv_mw::trace`, samt strukturerede kv-felter med antallet af svarbyte `byte` og afslutningsårsagen for unormale strømme `outcome`. For ikke-strømmende, buffrede svar hentes `byte` fra `Response::body_len`, når middleware'en returnerer – altså før serverens indbyggede komprimering og `CompressLayer::new` / `with_cfg` kodning under udskrivningsfasen. Hvis en brugerdefineret stak `CompressLayer::with_stack` anvendes, og den kodede længde efter buffring skal medregnes, skal `CompressLayer::with_stack` placeres som inner layer i `TraceLog`. For almindelige strømmende svar og svar med forsinket headerudskrivning udsendes loggen først efter strømmens afslutning eller afbrydelse; tid, statuskode og `byte` registreres da ud fra de faktisk komprimerede byte, der blev skrevet til netværket. Logniveauet vælges automatisk ud fra statuskoden og afslutningsårsagen: `Info`, `Warn` (4xx eller `aborted`) eller `Error` (5xx eller `io_err`). Hvis målet ikke har `Error` aktiveret, måles ikke den brugte tid.

## Brug

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Oprindelser med legitimationsoplysninger og bekræftelseskodeoverskrifter skal eksplicit tillades
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lag, der registreres senere, placeres yderst. RealIp skal først oprette adressen, før TraceLog kan logge den faktiske klient-IP
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Disse lag kan også knyttes direkte til routeren i `hio_srv`.

`Ip` kobles til RPC-kernen via en ekstraktor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Grænseflader

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head` og implementerer `Layer`.
- `set_real_ip`, `real_ip_of` og `real_ip_of_attr`: typede funktioner til skrivning og læsning; attributnøglen er en intern konstant, og der kan kun gemmes `IpAddr` i den.
- `Ip`: `get` samt de offentlige adressefelter; implementerer `hix::Extract`, så forretningsfunktioner kan modtage den som `Ext<Ip>`.
- `Cors` og `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential` og `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
