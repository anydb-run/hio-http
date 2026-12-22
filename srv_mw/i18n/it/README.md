[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Cinese semplificato](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP generico di [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP client attendibili, CORS, limiti alla dimensione del corpo della richiesta e log del tempo di elaborazione.

Il middleware legge solo gli header della richiesta, l'endpoint di connessione e gli attributi della richiesta; non riconosce la frammentazione RPC, i cookie del dispositivo né i codici di verifica, pertanto le applicazioni server ordinarie e il kernel RPC possono condividere lo stesso strato.

## Caratteristiche

- `RealIp` analizza l'indirizzo del client in sequenza da `CF-Connecting-IP`, `X-Real-IP` e l'ultimo elemento di `X-Forwarded-For`, supportando `ip:port` e `[ipv6]:port`. Gli header proxy vengono letti solo se l'affidabilità è esplicitamente abilitata; un header con un singolo valore deve comparire esattamente una volta ed essere analizzato come valore intero, altrimenti, se ripetuto o contenente virgole, viene rifiutato. Il primo header esistente secondo l'ordine sopra indicato monopolizza l'analisi; in assenza di header candidati o se quest'ultimo non è analizzabile, si ricade sull'endpoint di connessione. Per analizzare un header in modo isolato, chiamare `RealIp::parse_head`.
- `set_real_ip` scrive l'`IpAddr` già analizzato negli attributi della richiesta; `real_ip_of` / `real_ip_of_attr` lo leggono e, in mancanza, ricadono sull'endpoint. `Ip` incapsula l'indirizzo in un valore di richiesta.
- `Cors` risponde con `204` alle richieste preflight `OPTIONS` contenenti `Access-Control-Request-Method` e dichiara i metodi e gli header consentiti; le normali richieste `OPTIONS` proseguono verso il routing. `Cors::new` consente per default qualsiasi origine e senza credenziali, pertanto la risposta riporta `*` e non include campi di credenziali; le credenziali vengono abilitate esplicitamente con `with_credential(true)`, dopodiché la politica del jolly restituisce l'origine della richiesta anziché `*`. Le politiche basate sull'origine della richiesta inviano sempre `Vary: Origin`, anche se la richiesta non include un'origine. Le origini duplicate vengono rifiutate: non partecipano né alla preflight né alla restituzione. `CorsOrigin` supporta origini qualsiasi, origini restituite e un elenco fisso. Per default, tra gli header di richiesta è consentito solo `content-type`; gli altri header devono essere aggiunti esplicitamente tramite `allow_header`.
- `BodyLimit` rifiuta con `413` se la lunghezza dichiarata o il corpo della richiesta già ricevuto superano il limite.
- `TraceLog` utilizza `log` per emettere sul target `hio_srv_mw::trace` il metodo, il percorso, il codice di stato finale, l'indirizzo client analizzato e il tempo di elaborazione, allegando come kv strutturati il numero di byte della risposta `byte` e l'esito anomalo del flusso `outcome`. Per le risposte non in streaming e bufferizzate, `byte` assume al ritorno del middleware il valore di `Response::body_len`, prima della compressione integrata del server e della codifica eseguita da `CompressLayer::new` / `with_cfg` nella fase di scrittura; se si usa lo stack personalizzato `CompressLayer::with_stack` e si vuole includere la lunghezza dopo la codifica della risposta bufferizzata, `CompressLayer::with_stack` va posizionato all'interno di `TraceLog`. Per le risposte in streaming ordinarie e con intestazioni scritte in ritardo, il log viene emesso al termine o all'interruzione del flusso; tempo di elaborazione, codice di stato e `byte` sono registrati in base ai byte effettivamente scritti in rete dopo la compressione; il livello di log viene scelto automaticamente in base al codice di stato e all'esito del flusso: `Info`, `Warn` (4xx o `aborted`) o `Error` (5xx o `io_err`); se sul target non è abilitato `Error`, il tempo di elaborazione non viene misurato.

## Utilizzo

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Le origini con credenziali e gli header dei codici di verifica devono essere esplicitamente autorizzati
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Gli strati registrati successivamente si trovano a livello esterno: RealIp analizza prima l'indirizzo, in modo che TraceLog possa registrare l'IP reale del client
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Questi strati possono anche essere applicati direttamente al router di `hio_srv`.

`Ip` si integra nel kernel RPC tramite un estrattore:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfacce

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementa `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funzioni di scrittura e lettura tipizzate; la chiave dell'attributo è una costante interna e può contenere solo `IpAddr`.
- `Ip`: `get` e i campi pubblici dell'indirizzo; implementa `hix::Extract`, le funzioni di business lo ricevono tramite `Ext<Ip>`.
- `Cors` e `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
