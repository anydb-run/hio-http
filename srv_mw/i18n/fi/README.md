[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Englanti](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Yksinkertaistettu kiina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv):n yleinen HTTP-välitysohjelma: luotettavat asiakas-IP-osoitteet, CORS, pyyntöruumiin kokorajoitus ja pyyntöjen keston loki.

Keskiohjain lukee ainoastaan pyyntöotsikoita, yhteyden päätepistettä ja pyynnön attribuutteja. Se ei tunne RPC-pakkaustenjakoa, laitteen evästeitä eikä vahvistuskoodia, joten tavallinen palvelinsovellus ja RPC-ydin voivat käyttää samoja kerroksia.

## Ominaisuudet

- `RealIp` hakee asiakkaan osoitteen järjestyksessä arvoista `CF-Connecting-IP`, `X-Real-IP` ja `X-Forwarded-For`-otsikon viimeisestä osasta. Tukee muotoja `ip:port` ja `[ipv6]:port`. Välityspalvelimen otsikoita luetaan vain, kun luotettavuus on otettu erikseen käyttöön. Yksiarvoisen otsikon on esiintymästä täsmälleen kerran ja sen on oltava kokonaan muunnettavissa; toistot tai pilkut hylätään. Järjestyksestä ensimmäinen löydetty otsikko käyttää muuntamisen yksinään; jos soveltuvaa otsikkoa ei ole tai sitä ei voi muuntaa, käytetään yhteyden päätepistettä. Kun otsikko on muunnettava erikseen, kutsutaan `RealIp::parse_head`-metodia.
- `set_real_ip` kirjoittaa muunnetun `IpAddr`-arvon pyynnön attribuuttiin, ja `real_ip_of` / `real_ip_of_attr` lukevat sen ja turvautuvat tarvittaessa yhteyden päätepisteeseen. `Ip` pakkaa osoitteen pyyntöarvoksi.
- `Cors` vastaa koodilla `204` ennakkovalmiustarkistukseen, jossa on `OPTIONS`-pyyntö ja `Access-Control-Request-Method`-otsikko, ja ilmoittaa sallitut menetelmät ja pyyntöotsikot. Tavalliset `OPTIONS`-pyynnöt ohjautuvat normaalisti reititykseen. `Cors::new` sallii oletusarvoisesti kaikki lähteet ilman tunnisteita, joten vastauksessa on `*` eikä tunnisteita. Tunnisteet otetaan käyttöön erikseen `with_credential(true)`-kutsulla, minkä jälkeen yleinen strategia toistaa pyynnön lähteen `*`-merkin sijasta. Lähteeseen perustuva strategia lähettää aina otsikon `Vary: Origin`, vaikka pyynnössä ei olisi lähdettä. Toistuvat `Origin`-arvot hylätään: niitä ei oteta mukaan ennakkovalmiustarkistukseen eikä toisteta vastauksessa. `CorsOrigin` tukee kaikkia lähteitä, lähteen toistamista sekä kiinteää luetteloa. Oletusarvoisesti sallitaan vain `content-type`-pyyntöotsikko; muut otsikot lisätään erikseen `allow_header`-kutsulla.
- `BodyLimit` hylkää pyynnön koodilla `413`, jos ilmoitettu pituus tai vastaanotettu pyyntöruumis ylittää rajan.
- `TraceLog` käyttää `log`-moduulia tulittaakseen kohteessa `hio_srv_mw::trace` metodin, polun, lopullisen tilakoodin, analysoidun asiakasosoitteen ja keston. Lisäksi se toimittaa strukturoituna avain-arvoparina vastauksen bittimäärän `byte` sekä poikkeavan suoratoiston lopputuloksen `outcome`. Puskuroituissa, ei-suoratoistuvissa vastauksissa `byte` otetaan välitysohjelman palautuessa arvosta `Response::body_len`, eli ennen palvelimen sisäänrakennettua pakkausta ja `CompressLayer::new` / `with_cfg`-toimintojen koodausta kirjoitusvaiheessa; jos käytetään mukautettua pinonrakennetta `CompressLayer::with_stack` ja halutaan ottaa huomioon puskuroidun vastauksen koodattu pituus, tulee sijoittaa `CompressLayer::with_stack` `TraceLog`-kerroksen sisäpuolelle. Tavallisissa suoratoisto- ja viivästetyn otsikon vastauksissa loki lähetetään vasta suoratoiston päätyttyä tai keskeytyttyä, jolloin kesto, tilakoodi ja `byte` kirjataan pakatun datan todellisen verkossa lähetetyn bittimäärän perusteella; lokitasoksi valitaan tilakoodin ja suoratoiston lopputuloksen perusteella automaattisesti `Info`, `Warn`（4xx tai `aborted`）tai `Error`（5xx tai `io_err`）. Jos kohteessa `Error`-tasoa ei ole otettu käyttöön, kestoa ei mitata.

## Käyttö

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Tunnisteita sisältävät lähteet ja vahvistuskoodin otsikot on sallittava erikseen
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Myöhemmin rekisteröidyt kerrokset sijoittuvat ulommas: RealIp analysoi osoitteen ensin, jotta TraceLog voi kirjata asiakkaan todellisen IP-osoitteen
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Nämä kerrokset voidaan myös liittää suoraan `hio_srv`-projektin reitittimeen.

`Ip` integroituu RPC-ytimeen erottimen kautta:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Rajapinnat

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head` sekä `Layer`-toteutus.
- `set_real_ip`, `real_ip_of` ja `real_ip_of_attr`: tyypitetyt kirjoitus- ja lukutoiminnot. Attribuuttiavain on sisäinen vakio, ja siihen voidaan tallentaa vain `IpAddr`-arvoja.
- `Ip`: `get` sekä julkinen osoitekenttä; toteuttaa `hix::Extract`-traitin, joten sovellusfunktiot ottavat sen vastaan tyypillä `Ext<Ip>`.
- `Cors` ja `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential` ja `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
