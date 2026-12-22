# hio_h3

HTTP/3 e QPACK implementati sul livello di trasporto [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

La crate implementa i frame, i flussi di controllo e i flussi di richiesta bidirezionali di RFC 9114, nonché la tabella statica e la tabella dinamica limitata condivisa da tutte le richieste nella stessa connessione di RFC 9204 QPACK. Ogni connessione occupa una sola connessione QUIC, tutti i flussi rimangono sul core di appartenenza e nel percorso della richiesta non sono presenti `Arc`, lock, oggetti `dyn` o future impacchettati.

## Valutazione delle prestazioni

Confronto end-to-end tramite il server a doppio stack di [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). I test vengono eseguiti in locale; i valori nel terminale sono tutti risultati misurati:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Caratteristiche principali

- Implementa i frame `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` e `MAX_PUSH_ID` di RFC 9114.
- Il primo frame del flusso di controllo deve essere `SETTINGS`; i flussi unidirezionali chiave duplicati vengono rifiutati e le nuove richieste vengono respinte in base al numero di flusso indicato in `GOAWAY`.
- Il client non dichiara mai `MAX_PUSH_ID` e, in caso di `PUSH_PROMISE` o flusso di push, chiude la connessione con `H3_ID_ERROR`; il server, ricevendo un `PUSH_PROMISE`, lo rifiuta comunque con `H3_FRAME_UNEXPECTED`.
- I tipi di frame sconosciuti, i tipi GREASE e le impostazioni non note vengono ignorati in modo sicuro; i numeri di frame riservati da HTTP/2 vengono rifiutati con `H3_FRAME_UNEXPECTED`.
- Tabella statica QPACK, interi di prefisso, stringhe Huffman condivise tramite [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), flussi unidirezionali di codificatore e decodificatore, inserimento nella tabella dinamica, copia, eliminazione circolare, conferma dei segmenti, annullamento del flusso e incremento del conteggio degli inserimenti. I nomi e i valori di campo lunghi non Huffman vengono referenziati direttamente dal buffer del frame `HEADERS`, senza più copia campo per campo.
- Quando il conteggio degli inserimenti richiesto per i segmenti dei campi non è ancora stato raggiunto, si attende il flusso del codificatore del peer; non appena le voci arrivano vengono decodificate immediatamente, nel rispetto del limite massimo dichiarato per i flussi bloccati.
- L'encoder avanza il conteggio delle inserzioni ricevute a ogni conferma di segmento; una volta esaurita la finestra di voci della tabella dinamica corrispondente a tale conteggio, non vengono più effettuate inserzioni nella tabella dinamica. Il Required Insert Count non verrà interpretato dalla controparte come un valore in wrap-around.
- I tipi di connessione per server e client supportano intestazioni di richiesta, corpo della richiesta in streaming, trailer, risposta in streaming e `GOAWAY`.
- Il server analizza separatamente le intestazioni per ogni flusso di richiesta; le intestazioni lente non bloccano i flussi accettati successivamente.
- Quando un corpo della richiesta o della risposta non completamente letto viene scartato, viene inviato `STOP_SENDING` al peer, liberando il flusso e la quota di controllo del flusso della connessione.
- `read_timeout` limita solo la singola lettura durante l'handshake di un flusso unidirezionale e nei flussi di richiesta o risposta; i flussi di controllo e QPACK già stabiliti possono rimanere inattivi per lungo tempo, quindi non costituisce un timeout di inattività della connessione.
- `head_timeout` limita la durata complessiva per la lettura di un'intestazione completa, dall'inizio della lettura (inclusa l'attesa del primo byte) al completamento della decodifica dei campi, includendo l'attesa per blocco QPACK; le intestazioni lente o bloccate non occuperanno a lungo il task di elaborazione delle intestazioni. La lettura del corpo rimane soggetta unicamente a `read_timeout`.
- La scrittura della risposta, durante l'attesa del blocco successivo, monitora contemporaneamente il `STOP_SENDING` del peer; se il flusso viene annullato, il produttore viene risvegliato immediatamente per terminare.
- Le intestazioni di richiesta vengono convalidate secondo RFC 9114: i nomi delle intestazioni devono essere in minuscolo, i valori dei campi non devono iniziare né terminare con SP o HTAB, le pseudo-intestazioni devono precedere i campi normali, le pseudo-intestazioni non possono essere duplicate, i campi hop-by-hop sono vietati e viene controllato `content-length`.

## Utilizzo

L'esempio completo ed eseguibile si trova in `examples/echo.rs`: avvia un endpoint QUIC con certificato autofirmato, elabora una richiesta e stampa la risposta.

Dopo il completamento dell'handshake QUIC, il server:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Il client:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

La configurazione TLS di QUIC deve elencare `hio_h3::ALPN_H3` in `alpn_protocols`.

## Interfacce

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: impostazioni nel frame `SETTINGS` del peer.
- `QpackEncoder` e `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` e `static_entry`: tabella dinamica e voci statiche dell'RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` e `validate_field`: tipi di intestazione decodificati e validazione sintattica dei campi.
- `response_from_field` e `trailer_from_field`: analizzano rispettivamente il segmento di intestazione di risposta e il segmento trailer; per ogni campo viene eseguita una sola scansione sintattica, e `content-length` viene analizzato nella stessa scansione.
- `Error`, `Result`, `code` e `ALPN_H3`: tipi di errore e costanti del protocollo.
