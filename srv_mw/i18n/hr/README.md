[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Hrvatski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) — opći HTTP middleware: pouzdani IP klijenta, CORS, ograničenje veličine tijela zahtjeva i logiranje trajanja zahtjeva.

Posrednik čita isključivo zaglavlja zahtjeva, vršnu točku veze i osobine zahtjeva; ne prepoznaje RPC okvire, kolačiće uređaja niti kodove provjere, pa obični poslužiteljski poslovi i RPC jezgra mogu dijeliti isti skup slojeva.

## Značajke

- `RealIp` redom iz `CF-Connecting-IP`, `X-Real-IP` i zadnje stavke `X-Forwarded-For` raspačava adresu klijenta; podržava `ip:port` i `[ipv6]:port`. Zaglavlja posrednika se čitaju tek kada je povjerenje eksplicitno uključeno; jednozrednosno zaglavlje mora se pojaviti točno jednom i u potpunosti raspačiti, ponovljeno ili s zarezom se odbija. Prvo postojeće zaglavlje u navedenom slijedu ima isključivo pravo raspačavanja; ako kandidatskog zaglavlja nema ili ga se ne može raspačiti, prebacuje se na vršnu točku veze. Za pojedinačno raspačavanje zaglavlja pozove se `RealIp::parse_head`.
- `set_real_ip` upisuje raspačenu `IpAddr` u osobine zahtjeva; `real_ip_of` / `real_ip_of_attr` čitaju i prebacuju se na vršnu točku. `Ip` omotava adresu u vrijednost zahtjeva.
- `Cors` na prethodni `OPTIONS` s `Access-Control-Request-Method` odgovara s `204` i otkriva dopuštene metode i zaglavlja; obični `OPTIONS` ulazi u usmjeravanje kao i inače. `Cors::new` zadano dopušta bilo koje podrijetlo bez vjerodajnica, pa odgovar sadrži `*` i nema polja vjerodajnica; vjerodajnice se eksplicitno uključuju s `with_credential(true)`, nakon čega wildcard strategija ponavlja podrijetlo zahtjeva umjesto `*`. Strategija ovisna o podrijetlu zahtjeva uvijek šalje `Vary: Origin`, čak i kad zahtjev nema podrijetlo. Dvostruko `Origin` se odbija: ni ne sudjeluje u prethodnom, ni se ne ponavlja. `CorsOrigin` podržava bilo koje podrijetlo, ponavljanje podrijetla i fiksni popis. Zadano zaglavlje dopušta samo `content-type`; ostala zaglavlja se eksplicitno dodaju putem `allow_header`.
- `BodyLimit` odbija s `413` kad deklarirana duljina ili primljeno tijelo zahtjeva premaši ograničenje.
- `TraceLog` putem `log` na cilju `hio_srv_mw::trace` ispisuje metodu, putanju, konačni statusni kod, analiziranu adresu klijenta i trajanje te struktuiranim ključ–vrijednost dodaje broj bajtova odgovora `byte` i ishod nepravilnog toka `outcome`. Kod nestrimingovanih, predbuferiranih odgovora `byte` pri povratku middlewarea uzima vrijednost `Response::body_len`, prije nego što se aktiviraju ugrađena kompresija servera te `CompressLayer::new` / `with_cfg` tijekom faze ispisivanja; ako se koristi prilagođeni stupac `CompressLayer::with_stack` i želi se uračunati duljina predbuferiranog odgovora nakon kodiranja, `CompressLayer::with_stack` treba postaviti unutar `TraceLog`. Kod običnih streamingovanih odgovora i odgovora s odgođenim ispisom zaglavlja log se šalje tek nakon završetka ili prekida toka, a trajanje, statusni kod i `byte` bilježe se prema stvarnom broju bajtova ispisanih na mrežu nakon kompresije; razina loga automatski se određuje prema statusnom kodu i ishodu toka: `Info`, `Warn` (4xx ili `aborted`) ili `Error` (5xx ili `io_err`); ako cilj ne uključuje `Error`, trajanje se ne mjeri.

## Upotreba

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Podrijetlo s vjerodajnicama i zaglavlje kodova provjere zahtijevaju eksplicitno dopuštenje
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Slojevi registrirani kasnije nalaze se vanjski; RealIp prvo analizira adresu kako bi TraceLog mogao zabilježiti stvarni IP klijenta
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Ovi slojevi mogu se i izravno priključiti na rutier `hio_srv`.

`Ip` pristupa RPC jezgri kroz izdvašivač:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Sučelje

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementira `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tipizirane funkcije za pisanje i čitanje; ključ osobe je internih konstanta, dopuštena je samo pohrana `IpAddr`.
- `Ip`: `get` te javna polja adrese; implementira `hix::Extract`, poslovne funkcije primaju `Ext<Ip>`.
- `Cors` i `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
