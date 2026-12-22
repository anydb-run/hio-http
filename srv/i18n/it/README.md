# hio_srv

Il server HTTP di hio offre per default HTTP/1.1 e consente di abilitare HTTP/2 e HTTP/3 tramite feature.

L'header della richiesta viene analizzato in loco all'interno della finestra di lettura; routing e middleware vengono combinati in fase di compilazione in un tipo generico, mentre le risposte supportano sia il buffering completo che l'invio in streaming. Ogni connessione rimane associata al core che l'ha accettata e, nel percorso della richiesta, non sono presenti `Arc`, lock, oggetti `dyn` o future impacchettati.

## Caratteristiche principali

- Analisi degli header di richiesta senza copie: i nomi dei campi e i valori sono rappresentati come intervalli di byte all'interno della finestra di lettura, senza essere copiati in `String`. La scansione SIMD, la tabella dei token RFC 9110 e la decodifica chunked provengono da `hio_http1` e condividono con il client lo stesso nucleo di sicurezza.
- Protezione rigorosa contro il request smuggling: vengono respinte la coesistenza di `Content-Length` e `Transfer-Encoding`, le lunghezze duplicate, gli obs-fold e i caratteri di controllo; inoltre vengono limitate la dimensione e il numero di campi degli header di richiesta.
- Supporta corpi di richiesta vuoti, con `Content-Length` o con `Transfer-Encoding: chunked`, decodificandoli uniformemente in `LocalBuf`.
- `H1Conn` può leggere il corpo della richiesta in un `LocalBuf` oppure produrlo a blocchi; il percorso del `Router` raccoglie l'intero corpo prima della distribuzione, in modo che la funzione di elaborazione riceva sempre il contenuto completo.
- Le risposte supportano il buffering completo e l'invio in streaming a blocchi; il gestore per l'invio in streaming è `ChunkTx`.
- Per impostazione predefinita è abilitata la compressione delle risposte (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 e HTTP/3 condividono lo stesso meccanismo decisionale, gli encoder vengono riutilizzati per core, si aggiunge automaticamente `Vary: Accept-Encoding`, si indeboliscono gli `ETag` forti e le risposte in streaming vengono scaricate immediatamente.
- Per impostazione predefinita, i corpi delle richieste con `Content-Encoding` vengono decodificati, con un limite doppio basato sulla finestra di 8 MiB e su `SrvCfg::max_body_len`; in caso di fallimento vengono restituiti rispettivamente `415`, `413` o `400`.
- `StreamBody::deferred` e `ChunkTx::write_head` consentono di ritardare l'invio degli header di risposta; la versione sincrona `ChunkTx::release_head` è destinata ai guardiani `Drop` e, insieme, permettono di implementare a livello superiore una barriera per la scrittura degli header.
- In caso di errore di scrittura sulla connessione, il canale viene chiuso immediatamente, l'invio tramite `ChunkTx` genera un errore e `ChunkTx::closed` può essere agganciato per attendere la notifica di chiusura del lato scrittura, consentendo di annullare tempestivamente le attività upstream.
- Le callback di fine streaming si registrano tramite `StreamBody::on_done` e `Response::on_stream_done`; esse ricevono lo stato finale, i byte scritti e `StreamOutcome` al completamento normale del flusso, all'interruzione del peer o in caso di errore di scrittura; in caso di registrazioni multiple, le callback vengono eseguite in sequenza a catena.
- Il server registra tramite il target di log `hio_srv::conn` l'handshake a livello di connessione, i timeout nell'analisi degli header e gli errori di framing del protocollo.
- Il `Router` generico supporta `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` e `layer`.
- Feature opzionale `tls` per completare l'handshake del server tramite `hio_tls`.
- Feature opzionale `h2` per offrire un server HTTP/2: HPACK, multiplexing dei flussi, controllo del flusso, analisi di `PRIORITY`, `PING`, `RST_STREAM` e `GOAWAY`.
- Feature opzionale `h3` per offrire un server HTTP/3 basato su `hio_quic`: frame RFC 9114, QPACK RFC 9204, ascolto dual-stack TCP e UDP sulla stessa porta e scoperta tramite `Alt-Svc`. Disattivando questa feature non viene compilato alcun codice relativo a HTTP/3 o QUIC.
- Le connessioni TLS vengono instradate in base ad ALPN; per le connessioni in chiaro viene prima rilevato il prefisso h2c, mentre le richieste HTTP/1.1 possono essere passate direttamente al parser HTTP/1.1 senza attendere il prefisso.
- Le risposte in streaming HTTP/2 mantengono `ChunkTx` e la barriera per il ritardo degli header, con backpressure basata sul controllo del flusso; quando il peer resetta un flusso, l'elaborazione lato applicativo viene interrotta immediatamente.
- Lo shutdown elegante tramite Ctrl+C/SIGTERM è gestito dal latch fornito da `hio_signal::ShutdownFlag` e `watch_ctrl_c`, che attende la conclusione delle connessioni in corso entro la finestra di svuotamento.

## Utilizzo

L'esempio seguente corrisponde a `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Questo crate fornisce solo le versioni esplicite guidate da ricezione `Server::on` e `Server::with_listener`. Le versioni implicite `bind` e `with_ctrl_c`, che attingono al runtime corrente, sono fornite dalla facciata [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), per evitare che il pacchetto di protocollo dipenda a ritroso dalla facciata.

## Interfacce

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; i parametri relativi all'endpoint QUIC e alla tabella QPACK di `serve_h3`, nonché il limite massimo di connessioni e i timeout, sono tutti derivati da `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; si installa tramite `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; strato di policy di compressione a livello di routing, in grado di sovrascrivere la configurazione di compressione per un sottoalbero oppure di montare uno `CodecStack` statico composto da `Codec` personalizzati.
- `StreamBody`, `ChunkTx` e callback di completamento: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; prima dell'invio ritardato degli header è ancora possibile chiamare `header`, `set_cookie` e `set_status`; al termine del flusso vengono passate alla callback `StreamDone` e `StreamOutcome`.
- `Layer` e `Service`: contratto per i middleware, che incapsulano il servizio sottostante per valore.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: limiti massimi per header e corpo della richiesta, connessioni persistenti, timeout per singola lettura, budget complessivo per gli header, finestra di svuotamento, `with_max_stream_limit` e `with_compress`; `with_head_timeout` imposta il budget complessivo `head_timeout`, che vincola rispettivamente l'handshake TLS, il rilevamento HTTP/2 in chiaro, il preface successivo all'handshake e il periodo dal primo byte dell'header all'header completo; anche un singolo header di richiesta HTTP/3 è soggetto allo stesso budget; l'attesa inattiva per il keep-alive su una connessione già stabilita rimane vincolata unicamente a `read_timeout`.
## Struttura dei file

- `src/server.rs`: binding di `Server`, ascolto, shutdown elegante e instradamento dei protocolli.
- `src/router.rs`, `src/layer.rs`: routing generico, corrispondenza dei metodi e livelli di middleware.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: tipi comuni quali contesto della richiesta, corpo della richiesta e versione HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: decisioni di compressione, pool di encoder e strato di policy a livello di routing.
- `src/response.rs`, `src/write.rs`: bufferizzazione della risposta, `StreamBody`, `ChunkTx` e barriera di scrittura degli header.
- `src/h1/`: connessioni HTTP/1.1 e viste degli header; la grammatica di framing, la suddivisione dei campi e la decodifica chunked provengono da `hio_http1`, mentre `scan.rs` conserva solo le specializzazioni per il server.
- `src/h2/`: connessioni HTTP/2 e tabelle dei flussi; `conn/` è suddiviso per dispatch, frame, ciclo di vita, pump e stato.
- `src/h3/`: viste degli header e coroutine di scrittura per HTTP/3.

## Compressione

La feature `compress` è abilitata per impostazione predefinita. Per ogni risposta, in base a `Accept-Encoding`, si negozia una codifica tra le preferenze del server `zstd`, `br` e `gzip`; le risposte più piccole di `min_len`, quelle già codificate, le risposte a intervalli, i tipi di media già in formato compresso e le risposte contrassegnate con `no_compress` vengono mantenute in chiaro. Qualsiasi risposta che entri nella negoziazione del contenuto (non disabilitata, con tabella delle preferenze non vuota, pari o superiore a `min_len` e con stato e tipo di media codificabili) include `Vary: Accept-Encoding`, indipendentemente dal fatto che la richiesta dichiari o meno una codifica supportata dal server; le risposte più piccole di `min_len`, i tipi di media non codificabili, `no_compress` e `disabled()` non aggiungono questo campo. Durante la compressione effettiva, gli `ETag` forti vengono indeboliti.

`CompressLayer` modifica solo la policy di un sottoalbero: `CompressCfg::disabled()` disabilita la compressione e non invia più `Vary: Accept-Encoding`, mentre `min_len`, `pref_li` e i parametri di codifica sovrascrivono la configurazione del server. `with_stack` monta uno `CodecStack` personalizzato, che negozia la codifica corrispondente e gestisce autonomamente la codifica dei buffer e delle risposte in streaming, indebolendo al contempo gli `ETag` forti e contrassegnando la risposta; la pipeline di scrittura, rilevando una codifica già presente, salta senza comprimere una seconda volta; se il client non accetta tale codifica e la risposta rimane in chiaro, viene comunque aggiunto `Vary: Accept-Encoding`. Gli header ritardati possono ancora modificare lo stato e gli header prima del rilascio; pertanto, le codifiche personalizzate li trasmettono in modo trasparente: non scrivono `Content-Encoding`, non scrivono `Vary` e non indeboliscono `ETag`.

Le risposte in buffer vengono compresse come blocco unico; se la versione compressa non è più piccola, si ripristina il testo originale. Per le risposte in streaming, a ogni blocco ricevuto si svuota il canale, si scarica l'encoder e si scrive immediatamente; i blocchi piccoli non devono attendere che il buffer interno si riempia. Per gli streaming con header ritardati, una volta che il lato mittente ha chiuso completamente, i dati vengono uniti in un unico blocco e viene scritto un `Content-Length` esatto.

I corpi delle richieste con `Content-Encoding` vengono decodificati prima di entrare in `Ctx::body()`. Sono consentite al massimo due annidamenti, con decodifica in ordine inverso; la finestra dichiarata non supera gli 8 MiB e l'output decodificato non supera `SrvCfg::max_body_len`. Le codifiche sconosciute o con troppi annidamenti restituiscono `415`, l'espansione oltre il limite restituisce `413` e i frame danneggiati restituiscono `400`; in caso di errore su HTTP/1.1 la connessione viene chiusa, mentre su HTTP/2 e HTTP/3 viene ripristinato solo lo stream corrente.

## TLS

Con la feature `tls` abilitata, si passa `hio_tls::TlsAcceptor` a `Server::with_tls`. Se non è abilitata, non si introduce alcuna dipendenza TLS.

## HTTP/2

Abilitare la feature `h2`. La build di default include comunque solo HTTP/1.1 e, se la feature non è abilitata, non aggiunge alcuna dipendenza.

Le connessioni TLS vengono instradate in base ad ALPN: se viene negoziato `h2`, si entra in una connessione HTTP/2; se viene negoziato `http/1.1` o non viene negoziato alcun protocollo, si entra in HTTP/1.1; per gli altri protocolli la connessione viene chiusa direttamente. Il server dichiara l'elenco dei protocolli supportati tramite una costante integrata:

```rust
// La configurazione TLS rustls elenca i protocolli ALPN supportati da questo servizio.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Le connessioni in chiaro rilevano il preamble di una connessione HTTP/2 confrontando i byte uno per uno e fermandosi al primo disallineamento; pertanto una breve richiesta HTTP/1.1 viene consegnata al parser HTTP/1.1 senza attendere byte successivi. I byte letti durante il rilevamento vengono riprodotti integralmente a tale parser.

La funzione di elaborazione, rilegando `Version::Http2` in una richiesta HTTP/2, continua a utilizzare lo stesso `Ctx`, `Router`, `Response`, `StreamBody` e `ChunkTx`. La risposta bufferizzata viene codificata come un frame `HEADERS` e frame `DATA` soggetti al controllo di flusso; per le risposte in streaming, prima dell'invio degli header viene rispettata la barriera di ritardo, dopodiché ogni data chunk viene suddiviso in base alla dimensione del frame del client e alle finestre di invio a livello di connessione e di flusso. Se il client invia `RST_STREAM`, il flusso viene interrotto immediatamente e il successivo `ChunkTx::send` dal lato applicativo restituisce `StreamClosed`. `SrvCfg::with_max_stream_limit` imposta il limite massimo di flussi concorrenti annunciato esternamente.

Durante lo spegnimento, la connessione invia un `GOAWAY` contenente il numero del primo flusso rifiutato, nega nuovi flussi e attende il completamento di quelli già accettati; la connessione viene chiusa una volta svuotata la tabella dei flussi o scaduto il tempo di svuotamento delle finestre.

## HTTP/3

Abilitando la feature `h3` è possibile integrare il trasporto QUIC e lo stack HTTP/3; in caso contrario, la build non include alcun codice relativo a HTTP/3 o QUIC.

`Server::serve_h3` associa un socket UDP allo stesso indirizzo utilizzato per l'ascolto TCP e gestisce contemporaneamente entrambi i trasporti. Le connessioni HTTP/1.1 e HTTP/2 utilizzano TCP, mentre quelle QUIC utilizzano UDP e vengono convertite in flussi di richieste HTTP/3. I due trasporti condividono lo stesso `Router`, lo stesso interruttore di spegnimento e lo stesso insieme di `Ctx`, `Response`, `StreamBody` e `ChunkTx`: quando la funzione di elaborazione rileva `Version::Http3`, il comportamento rimanente è identico a quello di HTTP/1.1 e HTTP/2. Per il ritardo degli header di risposta e i corpi in streaming vengono mantenute le stesse barriere di scrittura e le stesse semantiche di annullamento.

Al termine di ciascun ciclo, `serve_h3` interrompe gli altri trasporti e restituisce l'errore che ha causato la conclusione. Uno spegnimento normale o il completamento dello svuotamento QUIC restituiscono `Ok`.

La configurazione TLS di QUIC deve includere `hio_h3::ALPN_H3`. Una volta appreso l'endpoint tramite `Alt-Svc`, il client si connette allo stesso porto tramite UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` e `Response::with_alt_svc` aggiungono `Alt-Svc: h3=":PORT"; ma=86400` alle risposte HTTP/1.1, HTTP/2 e HTTP/3. Se la risposta contiene già un campo `alt-svc`, il suo valore viene mantenuto; se il porto è 0, l'header viene ignorato. Se il QUIC viene terminato da un reverse proxy, è sufficiente passare il porto del proxy stesso.

Quando il client invia `STOP_SENDING` a un flusso di risposta, la coroutine di scrittura HTTP/3 viene risvegliata immediatamente. La coroutine scarta il lato ricevente del corpo della risposta e il successivo `ChunkTx::send` dal lato applicativo restituisce quindi `StreamClosed`, evitando che il generatore di RPC in streaming attenda una richiesta che non verrà mai completata.

Durante un riavvio a caldo, l'endpoint QUIC include la generazione e il numero del core nel DCID fornito dal server. Il programma eBPF `SK_REUSEPORT` reindirizza i pacchetti a header breve della generazione precedente al socket che ne detiene la chiave, mentre i nuovi pacchetti Initial seguono la generazione corrente. Una volta attivato l'interruttore di spegnimento, l'endpoint precedente invia un `GOAWAY` con il numero del primo flusso rifiutato, nega nuove richieste, continua a servire tutti i flussi già accettati e termina dopo aver svuotato l'endpoint.
