[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engelska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Förenklad kinesiska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Allmänna HTTP-mellanprogram från [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): tillförlitlig klient-IP, CORS, begränsning av begäns kroppstorlek och loggning av begäns tidsåtgång.

Middleware-lagret läser endast begärandehuvuden, anslutningens motpart och begärandeattribut. Det känner inte igen RPC-fragmentering, enhetscookies eller verifieringskoder, vilket gör att vanliga serverapplikationer och RPC-kärnan kan dela samma lager.

## Funktioner

- `RealIp` analyserar klientens adress i tur och ordning från `CF-Connecting-IP`, `X-Real-IP` och det sista värdet i `X-Forwarded-For`, och stöder `ip:port` samt `[ipv6]:port`. Proxyhuvuden läses endast om tillförlitlighet uttryckligen har aktiverats. Ett huvud med ett enda värde måste förekomma exakt en gång och analyseras som ett helt värde; upprepade värden eller kommatecken leder till att det avvisas. Det första huvudet som finns i den angivna ordningen tar exklusivt över analysen. Om inget lämpligt huvud finns eller om det inte kan analyseras, faller systemet tillbaka på anslutningens motpart. Anropa `RealIp::parse_head` när ett huvud behöver analyseras separat.
- `set_real_ip` skriver den analyserade `IpAddr` till begärandeattributet, medan `real_ip_of` / `real_ip_of_attr` läser den och faller tillbaka på motparten om den inte finns. `Ip` omsluter adressen som ett begärandevärde.
- `Cors` besvarar förhandskontroll-`OPTIONS`-begäranden som innehåller `Access-Control-Request-Method` med `204` och tillkännager tillåtna metoder och begärandehuvuden. Vanliga `OPTIONS`-begäranden skickas vidare till routern som normalt. `Cors::new` tillåter som standard alla ursprung utan autentiseringsuppgifter, vilket gör att svaret innehåller `*` och inga autentiseringsfält. Autentiseringsuppgifter aktiveras uttryckligen med `with_credential(true)`. Därefter kommer en wildcard-strategi att återge begärandets ursprung istället för `*`. Strategier som är beroende av begärandets ursprung skickar alltid `Vary: Origin`, även om begärandet saknar ursprung. Dubbletter av `Origin` avvisas: de ingår varken i förhandskontrollen eller i svaret. `CorsOrigin` stöder alla ursprung, återgivning av ursprung samt en fast lista. Som standard tillåts endast `content-type` bland begärandehuvuden; andra huvuden måste läggas till uttryckligen med `allow_header`.
- `BodyLimit` avvisar begärandet med `413` om den deklarerade längden överskrids eller om den mottagna begärandekroppen blir större än gränsen.
- `TraceLog` skriver via `log` ut metod, sökväg, slutgiltig statuskod, den analyserade klientadressen och tidsåtgång till målet `hio_srv_mw::trace`, samt bifogar som strukturerad kv information svarsbyteantalet `byte` och resultatet vid onormalt flödesavslut `outcome`. För icke-strömbasade buffrade svar hämtas `byte` från `Response::body_len` när mellanprogrammet returnerar, vilket sker före serverns inbyggda komprimering samt kodningen i skrivfasen via `CompressLayer::new` / `with_cfg`. Om en anpassad stack `CompressLayer::with_stack` används och man vill inkludera den kodade längden för buffrade svar bör `CompressLayer::with_stack` placeras inuti `TraceLog`. För vanliga strömbaserade svar och svar med fördröjd huvudskrivning skjuts loggningen upp till efter att flödet avslutats eller avbrutits; tidsåtgång, statuskod och `byte` registreras då enligt de faktiska komprimerade byten som skrevs ut. Loggningsnivån väljs automatiskt utifrån statuskod och flödesavslut: `Info`, `Warn` (4xx eller `aborted`) eller `Error` (5xx eller `io_err`). Om målet inte har `Error` aktiverat mäts tidsåtgången inte.

## Användning

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Ursprung med autentiseringsuppgifter och verifieringskodshuvuden måste uttryckligen tillåtas
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lager som registreras senare hamnar ytterst; RealIp analyserar adressen först så att TraceLog kan logga den verkliga klient-IP:n
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Dessa lager kan också anslutas direkt till routern i `hio_srv`.

`Ip` ansluts till RPC-kärnan via en extraherare:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Gränssnitt

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, implementerar `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: typade funktioner för skrivning och läsning; attributnyckeln är en intern konstant och kan endast lagra `IpAddr`.
- `Ip`: `get` samt det publika adressfältet; implementerar `hix::Extract`, och affärsfunktioner tar emot det via `Ext<Ip>`.
- `Cors` och `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
