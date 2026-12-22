[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleză](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chineză simplificată](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP generic pentru [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP client de încredere, CORS, limitarea dimensiunii corpului cererii și jurnalizarea duratei cererilor.

Middleware-ul citește doar antetele cererii, adresa de la capătul conexiunii și atributele cererii; nu recunoaște cadrele RPC, cookie-urile de dispozitiv sau codurile de verificare, astfel încât aplicațiile server obișnuite și nucleul RPC pot partaja același set de straturi.

## Caracteristici

- `RealIp` analizează succesiv adresa clientului din `CF-Connecting-IP`, `X-Real-IP` și ultima valoare din `X-Forwarded-For`, acceptând formatele `ip:port` și `[ipv6]:port`. Antetele de proxy sunt citite doar dacă încrederea este activată explicit; un antet cu o singură valoare trebuie să apară exact o dată și să fie analizat ca valoare întreagă, iar dacă este duplicat sau conține virgule, este respins. Primul antet existent în secvența de mai sus este analizat exclusiv; dacă niciun antet candidat nu există sau nu poate fi analizat, se revine la adresa de la capătul conexiunii. Când este necesară analiza separată a unui antet, apelați `RealIp::parse_head`.
- `set_real_ip` scrie `IpAddr`-ul deja analizat în atributele cererii, iar `real_ip_of` / `real_ip_of_attr` îl citesc și revin la adresa de la capătul conexiunii. `Ip` încapsulează adresa ca valoare a cererii.
- `Cors` răspunde cu `204` la cererile preflight `OPTIONS` care conțin `Access-Control-Request-Method` și publică metodele și antetele permise; cererile `OPTIONS` obișnuite intră în rutare conform normalității. `Cors::new` permite implicit orice sursă și fără acreditări, motiv pentru care răspunsul conține `*` și nu are câmpuri de acreditare; acreditările sunt activate explicit prin `with_credential(true)`, după care politica wildcard va reflecta sursa cererii în loc de `*`. Politicile care depind de sursa cererii trimit întotdeauna `Vary: Origin`, chiar dacă cererea nu include o sursă. `Origin`-urile duplicate sunt respinse: nu participă la preflight și nici nu sunt reflectate. `CorsOrigin` acceptă orice sursă, reflectarea sursei și o listă fixă. Antetul implicit al cererii permite doar `content-type`; alte antete trebuie adăugate explicit prin `allow_header`.
- `BodyLimit` respinge cererea cu `413` dacă lungimea declarată sau corpul cererii deja primit depășește limita.
- Pe ținta `hio_srv_mw::trace`, `TraceLog` emite prin `log` metoda, calea, codul de stare final, adresa clientului rezolvată și durata, atașând ca perechi structurate cheie-valoare numărul de octeți ai răspunsului `byte` și rezultatul neobișnuit al fluxului `outcome`. Pentru răspunsuri tamponate, ne-streamate, `byte` preia valoarea `Response::body_len` la returnarea middleware-ului, anterior compresiei integrate a serverului și codificării de etapă de scriere realizate de `CompressLayer::new` / `with_cfg`; dacă se utilizează stiva personalizată `CompressLayer::with_stack` și se dorește includerea lungimii post-codificare a răspunsului tamponat, `CompressLayer::with_stack` trebuie plasat în stratul interior al `TraceLog`. Pentru răspunsurile streamate obișnuite și cele cu antet scris întârziat, jurnalizarea este amânată până la finalizarea sau întreruperea fluxului, iar durata, codul de stare și `byte` sunt înregistrate pe baza numărului real de octeți emiși pe rețea după compresie; nivelul de jurnalizare este selectat automat în funcție de codul de stare și rezultatul fluxului: `Info`, `Warn` (4xx sau `aborted`) sau `Error` (5xx sau `io_err`); dacă pe țintă nu este activat nivelul `Error`, durata nu este măsurată.

## Utilizare

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Sursele cu acreditări și antetele cu coduri de verificare trebuie permise explicit
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Straturile înregistrate ulterior se află la exterior; RealIp rezolvă mai întâi adresa, astfel încât TraceLog să poată înregistra IP-ul real al clientului
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Aceste straturi pot fi, de asemenea, atașate direct routerului `hio_srv`.

`Ip` se conectează la nucleul RPC prin intermediul unui extractor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfețe

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, implementează `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funcții de scriere și citire tipizate; cheia atributei este o constantă internă și poate stoca doar `IpAddr`.
- `Ip`: `get`, precum și câmpul public al adresei; implementează `hix::Extract`, iar funcțiile de afaceri îl primesc sub forma `Ext<Ip>`.
- `Cors` și `CorsOrigin`：`new`、`with_origin`、`allow_method`、`allow_header`、`with_credential`、`with_max_age`。
- `BodyLimit`：`new`。
- `TraceLog`：`new`。
