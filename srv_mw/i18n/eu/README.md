[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingelesa](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Txineraz sinplifikatua](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv)-aren HTTP orokorreko middleware: bezeroen fidagarriko IPa, CORS, eskaeren gorputzaren tamainaren muga eta eskaeren iraupenaren egunkaria.

Bitartekariak eskaera-buruak, konexioaren muturra eta eskaeraren atributuak baino ez ditu irakurtzen; ez ditu ezagutzen RPCren markaketa, gailuen cookieak edo egiaztapen-kodeak. Horregatik, zerbitzari-aplikazio arruntek eta RPCren nukleoak geruza bera parteka dezakete.

## Ezaugarriak

- `RealIp`-k bezeroaren helbidea, hurrenez hurren, `CF-Connecting-IP`, `X-Real-IP` eta `X-Forwarded-For` buruetako azken elementutik analizatzen du; `ip:port` eta `[ipv6]:port` formatuak onartzen ditu. Proxien buruak fidagarritzat adierazita daudenetan baino ez ditu irakurtzen; balio bakarreko buruak behin bakarrik agertu behar du eta osorik analizatu, eta bikoiztuta agertuz gero edo konak baditu, baztertzen da. Aurreko ordenan existitzen den lehen buruak bakarrik erabiltzen da; hautagarri bat ere ez badago edo ezin bada analizatu, konexioaren muturrera itzultzen da. Buru bat bereizita analizatu behar denean, deitu `RealIp::parse_head` funtzioari.
- `set_real_ip`-k analizatutako `IpAddr` eskaeraren atributuan idazten du; `real_ip_of` / `real_ip_of_attr` funtzioek irakurtzen dute eta, behar izanez gero, konexioaren muturrera itzultzen dira. `Ip`-k helbidea eskaeraren balio gisa piztutzen du.
- `Cors`-k `204` erantzunarekin erantzuten dio `Access-Control-Request-Method` duen aurre-eskaera `OPTIONS` bati, eta baimendutako metodoak eta eskaera-buruak argitaratzen ditu; `OPTIONS` arruntek, berriz, ohiko moduan bideratzearengana sartzen dira. `Cors::new`-k, berez, edozein jatorri onartzen du kredentzialik gabe; beraz, erantzunak `*` dakar eta ez du kredentzialerik. Kredentzialak `with_credential(true)` bidez adieraziz aktibatzen dira; ondoren, jatorri orokorreko politikak eskaeraren jatorria islatuko du `*`-ren ordez. Eskaeraren jatorrian oinarritutako politikek beti bidaltzen dute `Vary: Origin`, eskaerak jatorririk ez badakar ere. `Origin` bikoiztuak baztertzen dira: ez dira aurre-eskaeretan sartzen, eta ez dira islatzen. `CorsOrigin`-k edozein jatorri, jatorria islatzea eta zerrenda finkoak onartzen ditu. Eskaera-buru onartuak, berez, `content-type` baino ez dira; gainerako buruak `allow_header` bidez adieraziz gehitzen dira.
- `BodyLimit`-k `413` erantzuna ematen du adierazitako luzera edo jasotako eskaera-gorputza mugatik gainditzen denean.
- `TraceLog`-ek `log` bidez `hio_srv_mw::trace` helburuan metodoa, bidea, azken egoera-kodea, deskonposatutako bezeroaren helbidea eta iraupena erakusten ditu, eta KV egituratuan erantzunaren byte kopurua `byte` eta fluxuaren amaiera ezohikoa `outcome` erantsiz. Fluxurik gabeko erantzun buferizatuetarako, `byte`-k middlewareak itzultzean `Response::body_len` balioa hartzen du, zerbitzariaren konpresio integratua eta `CompressLayer::new` / `with_cfg`-en idazte-faseko kodetzea baino lehen; `CompressLayer::with_stack` pile kuxtu bat erabiltzen bada eta erantzun buferizatuaren kodetze ondorengo luzera kontuan hartu nahi bada, `CompressLayer::with_stack` `TraceLog`-en barruko geruzan jarri behar da. Fluxuko erantzun arruntetarako eta buruak atzeratuta idazteko erantzunetarako, egunkaria fluxua amaitu edo eten ondoren igortzen da; iraupena, egoera-kodea eta `byte` konpresio ondorengo linean benetan idatzitako byteen arabera erregistratzen dira. Egunkari-maila egoera-kodearen eta fluxuaren amaieraren arabera automatikoki aukeratzen da: `Info`, `Warn` (4xx edo `aborted`) edo `Error` (5xx edo `io_err`); helburuak `Error` maila gaituta ez badu, ez da iraupena neurtzen.

## Erabilera

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Kredentzialak dituzten jatorriak eta egiaztapen-kodeko buruak argi eta garbi baimendu behar dira
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Azken erregistratutako geruza kanpoko geruza da; RealIp-ek lehenik helbidea deskonposatu behar du TraceLog-ek benetako bezeroaren IPa erregistratu ahal izateko.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Geruza hauek zuzenean `hio_srv`-ren bideratzaileari ere gehitu zaitezke.

`Ip` erauzle baten bidez RPC nukleora sartzeko:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfazeak

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` inplementatzen du.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: idazteko eta irakurtzeko funtzio motatuta; atributuaren giltza barneko konstantea da, eta `IpAddr` baino ezin da gordetzen.
- `Ip`: `get`, baita helbidearen eremu publikoak ere; `hix::Extract` implementatzen du, eta negozio-funtzioek `Ext<Ip>` bidez jasotzen dute.
- `Cors` eta `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
