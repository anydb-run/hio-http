[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engels](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Vereenvoudigd Chinees](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Generieke HTTP-middleware van [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): betrouwbaar client-IP, CORS, beperking van de requestbodygrootte en logging van de requestduur.

De middleware leest alleen de requestheaders, de verbinding met de peer en de requestattributen. Ze herkent geen RPC-fragmentatie, device-cookies of verificatiecodes, waardoor gewone serverapplicaties en de RPC-kernel dezelfde layers kunnen delen.

## Kenmerken

- `RealIp` analyseert achtereenvolgens het clientadres uit `CF-Connecting-IP`, `X-Real-IP` en het laatste element van `X-Forwarded-For`, en ondersteunt `ip:port` en `[ipv6]:port`. Proxyheaders worden alleen gelezen als expliciet vertrouwen is ingeschakeld. Een enkele header moet precies één keer voorkomen en als volledige waarde worden geanalyseerd; herhaling of komma's leiden tot afwijzing. De eerste bestaande header in de bovengenoemde volgorde wordt exclusief geanalyseerd; als er geen geschikte headers zijn of als ze niet geanalyseerd kunnen worden, wordt als fallback het adres van de verbinding met de peer gebruikt. Roep `RealIp::parse_head` aan wanneer een header afzonderlijk moet worden geanalyseerd.
- `set_real_ip` schrijft het reeds geanalyseerde `IpAddr` naar de requestattributen. `real_ip_of` / `real_ip_of_attr` lezen dit en vallen terug op het adres van de peer. `Ip` verpakt het adres als een requestwaarde.
- `Cors` beantwoordt preflight-`OPTIONS`-verzoeken met `Access-Control-Request-Method` met `204` en maakt de toegestane methoden en requestheaders bekend. Gewone `OPTIONS`-verzoeken worden zoals gebruikelijk naar de router geleid. `Cors::new` staat standaard elke oorsprong toe zonder credentials; de respons bevat daarom `*` en geen credentialvelden. Credentials worden expliciet ingeschakeld met `with_credential(true)`. Daarna toont het wildcard-beleid de requestoorsprong in plaats van `*`. Een beleid dat afhankelijk is van de requestoorsprong stuurt altijd `Vary: Origin`, zelfs als de request geen oorsprong bevat. Herhaalde `Origin`-waarden worden afgewezen: ze nemen niet deel aan de preflight en worden ook niet weergegeven. `CorsOrigin` ondersteunt elke oorsprong, weergave van de oorsprong en een vaste lijst. Standaard wordt alleen de `content-type`-header toegestaan; andere headers moeten expliciet worden toegevoegd met `allow_header`.
- `BodyLimit` weigert het verzoek met `413` wanneer de opgegeven lengte of het reeds ontvangen requestbody de limiet overschrijdt.
- `TraceLog` logt via `log` op het `hio_srv_mw::trace`-doel de methode, het pad, de uiteindelijke statuscode, het opgevangen clientadres en de duur, en voegt in gestructureerde kv-vorm het aantal responsbytes `byte` en de afloop van een afwijkende stroom `outcome` toe. Voor niet-streamende, gebufferde responsen wordt `byte` bij het terugkeren van de middleware ingesteld op `Response::body_len`, vóór de ingebouwde servercompressie en de codering tijdens de schrijfphase door `CompressLayer::new` / `with_cfg`. Wanneer u een aangepaste stack `CompressLayer::with_stack` gebruikt en de lengte na codering van de gebufferde respons wilt meerekenen, plaatst u `CompressLayer::with_stack` binnen `TraceLog`. Voor gewone streaming-responsen en responsen met vertraagde headerschrijving wordt de logging uitgesteld tot na het einde of de onderbreking van de stroom; duur, statuscode en `byte` worden dan geregistreerd op basis van het daadwerkelijk via het netwerk geschreven aantal bytes na compressie. Het logniveau wordt automatisch bepaald op basis van de statuscode en de stroomafloop: `Info`, `Warn` (4xx of `aborted`) of `Error` (5xx of `io_err`). Wanneer het doel `Error` niet heeft ingeschakeld, wordt de duur niet gemeten.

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
      // Oorsprongen met credentials en verificatiecodeheaders moeten expliciet worden toegestaan
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Later geregistreerde lagen bevinden zich aan de buitenkant; RealIp vangt eerst het adres op, zodat TraceLog het echte client-IP kan registreren
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Deze layers kunnen ook rechtstreeks aan de router van `hio_srv` worden gekoppeld.

`Ip` wordt via een extractor aan de RPC-kernel gekoppeld:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaces

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementeert `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: getypeerde schrijf- en leesfuncties; de attribuutkey is een interne constante en kan alleen `IpAddr` bevatten.
- `Ip`: `get` en de openbare adresvelden; implementeert `hix::Extract`, zodat businessfuncties `Ext<Ip>` kunnen ontvangen.
- `Cors` en `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
