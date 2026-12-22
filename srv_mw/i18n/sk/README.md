[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Jednoduchá čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Univerzálny HTTP middleware pre [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): dôveryhodná IP klienta, CORS, obmedzenie veľkosti požiadavky a logovanie času spracovania.

Middleware číta iba hlavičky požiadavky, vzdialený koniec spojenia a atribúty požiadavky; nerozumie fragmentácii RPC, zariadenovým súborom cookie ani overovacím kódom, takže bežná serverová aplikácia a jadro RPC môžu používať tú istú vrstvu.

## Funkcie

- `RealIp` postupne analyzuje adresu klienta z hlavičiek `CF-Connecting-IP`, `X-Real-IP` a poslednej položky `X-Forwarded-For` a podporuje formáty `ip:port` aj `[ipv6]:port`. Hlavičky proxy sa čítajú iba vtedy, keď je dôveryhodnosť explicitne povolená; jednopoložková hlavička sa musí vyskytnúť presne raz a musí sa dať analyzovať ako celá hodnota – opakované výskyty alebo čiarky vedú k zamietnutiu. Z uvedeného poradia sa analyzuje iba prvá existujúca hlavička; ak žiadna vhodná hlavička neexistuje alebo ju nemožno analyzovať, použije sa vzdialený koniec spojenia. Ak je potrebné analyzovať konkrétnu hlavičku, zavolajte `RealIp::parse_head`.
- `set_real_ip` zapisuje analyzovanú hodnotu `IpAddr` do atribútov požiadavky; `real_ip_of` / `real_ip_of_attr` ju čítajú a v prípade neúspechu sa vracajú k adrese vzdialeného konca. `Ip` obalí adresu do hodnoty požiadavky.
- `Cors` odpovedá kódom `204` na predbežné požiadavky `OPTIONS` obsahujúce `Access-Control-Request-Method` a oznamuje povolené metódy a hlavičky; bežné požiadavky `OPTIONS` sa naďalej odosielajú do routingu. `Cors::new` predvolene povoľuje ľubovoľný zdroj a neposiela žiadne poverenia, preto odpoveď obsahuje `*` a žiadne polia súvisiace s povereniami. Poverenia sa explicitne zapínajú pomocou `with_credential(true)`, pričom následne zástupná stratégia namiesto `*` odráža zdroj požiadavky. Stratégia závislá od zdroja požiadavky vždy odosiela `Vary: Origin`, aj keď požiadavka zdroj neobsahuje. Duplicitné hlavičky `Origin` sa odmietajú: nezahŕňajú sa do predbežnej kontroly ani sa neodrážajú. `CorsOrigin` podporuje ľubovoľný zdroj, odrážanie zdroja a pevný zoznam. Predvolené hlavičky požiadavky povoľujú iba `content-type`; ostatné hlavičky sa explicitne pridávajú pomocou `allow_header`.
- `BodyLimit` odmietne požiadavku kódom `413`, ak je deklarovaná dĺžka alebo už prijaté telo požiadavky väčšie než povolený limit.
- `TraceLog` prostredníctvom `log` vypisuje na cieľ `hio_srv_mw::trace` metódu, cestu, konečný stavový kód, rozlíšenú adresu klienta a čas spracovania; s priloženými štruktúrovanými kv údajmi ide o počet bajtov odpovede `byte` a neštandardný výsledok toku `outcome`. Pri ne-proudových vyrovnávaných odpovediach sa `byte` pri návrate middleware berie z `Response::body_len`, teda skôr, než server počas fázy zápisu aplikuje vstavanú kompresiu alebo `CompressLayer::new` / `with_cfg`. Ak sa používa vlastný zásobník `CompressLayer::with_stack` a má sa započítať dĺžka vyrovnávanej odpovede po kódovaní, `CompressLayer::with_stack` treba umiestniť vo vnútornej vrstve oproti `TraceLog`. Pri bežných proudových odpovediach a odpovediach s oneskoreným zápisom hlavičiek sa log odosiela až po skončení alebo prerušení toku; čas spracovania, stavový kód aj `byte` sa zaznamenávajú podľa skutočného počtu bajtov napísaných do siete po kompresii. Úroveň logu sa automaticky volí podľa stavového kódu a výsledku toku: `Info`, `Warn` (4xx alebo `aborted`) alebo `Error` (5xx alebo `io_err`). Ak cieľ nemá povolenú úroveň `Error`, čas spracovania sa nemeria.

## Použitie

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Zdroje s povereniami a hlavičky overovacieho kódu treba explicitne povoliť
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Vrstvy zaregistrované neskôr sa nachádzajú vo vonkajšej vrstve; RealIp najprv rozlíši adresu, aby TraceLog mohol zaznamenať skutočnú IP klienta
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Tieto vrstvy možno priamo pripojiť aj k routeru `hio_srv`.

`Ip` sa prostredníctvom extraktora pripája do jadra RPC:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Rozhranie

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head` a implementácia `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: typizované funkcie na zápis a čítanie; kľúče atribútov sú interné konštanty a možno do nich ukladať iba hodnoty typu `IpAddr`.
- `Ip`: `get` a verejne dostupné pole s adresou; implementuje `hix::Extract`, takže aplikačné funkcie ho prijímajú ako `Ext<Ip>`.
- `Cors` a `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
