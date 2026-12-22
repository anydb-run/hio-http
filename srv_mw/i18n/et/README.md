[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglise keel](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Lihtsustatud hiina keel](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) üldised HTTP-vahendid: usaldusväärne kliendi IP, CORS, päringukeha suuruse piirang ja päringu kestuse logid.

Vahetarkvara loeb ainult päringupealkirju, ühenduse vastaspoolt ja päringu atribuute; see ei tunne RPC-i raamijaotust, seadme küpsiseid ega kontrollkoode, mistõttu tavalised serverirakendused ja RPC-tuum saavad jagada sama kihti.

## Omadused

- `RealIp` lahendab kliendi aadressi järjekorras väärtustest `CF-Connecting-IP`, `X-Real-IP` ja `X-Forwarded-For` viimane. Toetatud on vormingud `ip:port` ja `[ipv6]:port`. Proxipealkirju loetakse ainult siis, kui usaldus on selgesõnaliselt lubatud; üksikväärtusega pealkiri peab esinema täpselt üks kord ja olema täisväärtusena lahendatav – korduvaid või komaga pealkirju lükatakse tagasi. Järjekorras esimene olemasolev pealkiri määrab lahenduse üksi; kui sobivat pealkirja pole või seda ei saa lahendada, kasutatakse ühenduse vastaspoolt. Kui pealkirja tuleb lahendada eraldi, kutsuge `RealIp::parse_head`.
- `set_real_ip` kirjutab lahendatud `IpAddr` päringu atribuuti; `real_ip_of` / `real_ip_of_attr` loevad selle ning vajadusel kasutavad vastaspoolt. `Ip` pakendab aadressi päringuväärtuseks.
- `Cors` vastab koodiga `204` eelkontrolli `OPTIONS`-päringutele, mis sisaldavad pealkirja `Access-Control-Request-Method`, ning avaldab lubatud meetodid ja päringupealkirjad; tavalised `OPTIONS`-päringud liiguvad tavapäraselt marsruudile. `Cors::new` lubab vaikimisi igast päritolust päringuid ilma kredentiaalideta, mistõttu vastus sisaldab väärtust `*` ja kredentiaalivälju pole. Kredentiaalid tuleb selgesõnaliselt lubada meetodiga `with_credential(true)`; seejärel kajastab üldine strateegia päringu päritolu, mitte väärtust `*`. Päritolupõhised strateegiad saadavad alati `Vary: Origin`, isegi kui päringus päritolu pole. Korduvaid `Origin`-väärtusi lükatakse tagasi: neid ei kaasata eelkontrolli ega kajastata vastuses. `CorsOrigin` toetab igasugust päritolu, päritolu kajastamist ja fikseeritud nimekirju. Vaikepäringupealkirjades on lubatud ainult `content-type`; teised pealkirjad lisatakse selgesõnaliselt meetodiga `allow_header`.
- `BodyLimit` lükkab päringu koodiga `413` tagasi, kui deklareeritud pikkus või vastu võetud päringukeha ületab piirangu.
- `TraceLog` väljastab `log` kaudu sihtmärgil `hio_srv_mw::trace` meetodi, tee, lõpliku olekukoodi, lahendatud kliendi aadressi ja kestuse ning lisab struktureeritud kv-na vastuse baitide arvu `byte` ja mitteebatavalise voolu lõpptulemuse `outcome`. Mittetorvastuse puhverdatud vastuse korral võtab `byte` vahendi tagastamisel väärtuse `Response::body_len`, mis on varasem kui serveri sisseehitatud tihendamine ning `CompressLayer::new` / `with_cfg` kodeerimine kirjutamise etapis; kui kasutate kohandatud kuhja `CompressLayer::with_stack` ja soovite arvestada puhverdatud vastuse kodeeritud pikkust, tuleb `CompressLayer::with_stack` paigutada `TraceLog` sisekihti. Tavaliste voolavate ja viivitusega päise kirjutamise vastuste korral edastatakse logi hiljem, pärast voolu lõppu või katkestamist; kestus, olekukood ja `byte` registreeritakse tihendatud tegelike veebikirjutatud baitide järgi; logi tase valitakse automaatselt vastavalt olekukoodile ja voolu lõpptulemusele: `Info`, `Warn` (4xx või `aborted`) või `Error` (5xx või `io_err`); kui sihtmärgil pole lubatud `Error`, kestust ei mõõdeta.

## Kasutamine

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Kredentiaalidega päritolu ja kontrollkoodi pealkirjad tuleb selgesõnaliselt lubada
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Hiljem registreeritud kihid asuvad väliskihis; RealIp lahendab aadressi esmalt, et TraceLog saaks registreerida tegeliku kliendi IP-d
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Neid kihte saab kinnitada ka otse `hio_srv` marsruudirile.

`Ip` ühendub RPC-tuuma ekstraktori kaudu:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Liidesed

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; rakendab `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tüüpitud kirjutamis- ja lugemisfunktsioonid; atribuudi võti on sisemine konstant, millesse saab salvestada ainult `IpAddr`.
- `Ip`: `get` ning avalikud aadressiväljad; implementeerib `hix::Extract`, et ärifunktsioonid saaksid vastu võtta `Ext<Ip>`.
- `Cors` ja `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
