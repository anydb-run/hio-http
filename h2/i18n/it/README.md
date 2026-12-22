[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Cinese semplificato](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitive per il formato di trasmissione HTTP/2 condivise tra client e server hio.

Riunisce gli elementi che le due parti devono mantenere coerenti: HPACK (RFC 7541), codifica e decodifica dei frame (RFC 9113) e un gate di broadcast generazionale su un singolo core. Tutti i buffer utilizzano `hio_buf::LocalBuf`; i campi decodificati e i payload dei frame fanno riferimento alla finestra di lettura del trasporto, senza copie aggiuntive. I moduli sono indipendenti tra loro e il chiamante importa solo le parti necessarie.

## Caratteristiche principali

- La tabella statica HPACK viene generata in fase di compilazione: per codificare i campi più comuni basta una ricerca in tabella, senza scansioni né allocazioni.
- La tabella Huffman proviene da `hio_http_base`; per la decodifica, una tabella rapida a 12 bit estrae uno o due simboli alla volta, mentre i codici lunghi ripiegano sulla decodifica bit per bit prevista dalla specifica; vengono verificati anche i bit di padding, l’EOS incorporato e il limite di espansione.
- La tabella dinamica concentra i byte delle voci in un unico `LocalBufMut` e mantiene un indice circolare solo per i descrittori; la catena di hash dei nomi consente sia la corrispondenza esatta sia quella basata sul solo nome con un’unica scansione.
- Il decodificatore consuma l’intero blocco di header anche quando viene superato il limite imposto dal chiamante, garantendo che la tabella dinamica condivisa resti sincronizzata con il peer; il superamento del limite fa fallire solo lo stream interessato.
- Il lettore di frame riutilizza la stessa finestra di lettura: i frame completi vengono suddivisi direttamente in viste della finestra, mentre i frame di piccole dimensioni non aumentano il numero di letture né richiedono allocazioni separate.
- Il gate di broadcast generazionale registra la generazione in una `Cell<u64>`; chi attende acquisisce prima la generazione e poi si registra, in modo che i cambiamenti di stato tra il controllo e la registrazione non causino la perdita di risvegli.
- Ogni attesa dispone di un nodo indipendente; più attese che condividono lo stesso waker del task non si risvegliano né si annullano a vicenda.
- Dipende solo da `hio_buf`, `hio_sync` e `hio_trait`, senza vincolarsi a un trasporto o a un event loop specifici.

## Uso

I tre moduli possono essere importati separatamente. Per leggere un frame:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx è un qualsiasi trasporto AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id e frame.payload
}
```

Per decodificare un blocco di header di richiesta:

```rust
use hio_h2::hpack::HpackDecoder;

// raw è il LocalBuf contenente l’intero blocco di header.
let mut dec = HpackDecoder::new();
// max_list_size corrisponde all’header list size definito nella sezione 6.5.2 della RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name e field.val sono viste LocalBuf.
  }
}
```

Per codificare un campo:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Per attendere una modifica dello stato condiviso:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaccia

- `frame`: `Frame` e `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, oltre ai tipi di frame, ai flag, ai codici di errore, agli identificatori delle impostazioni e alle costanti per le dimensioni.
- `head`：`PendingHead`、`HeadFragErr` e `MAX_EMPTY_FRAG`, concatenazione incrementale di blocchi di intestazione che attraversano `CONTINUATION`, basata sul limite di byte e sul budget dei frame vuoti.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ed `ENTRY_OVERHEAD`, la verifica dei trailer tramite `trailer_ok`; la codifica e la decodifica Huffman sono riesportate da `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` e `wait`.
- `mux`：macchina a stati per il multiplexing delle connessioni condivisa tra client e server (`conn::{Conn, Slot, Role, Fail}`), finestra di ricezione e misurazione del credito (`flow::{ConnFlow, StreamFlow}`), spazio di identificazione dei flussi (`id::StreamId`), coda dei frame in uscita (`out::{Out, MAX_PENDING_CTRL}`), task di scrittura batch (`pump::{Writer, write_pump}`, con fallback sequenziale automatico per `Unsupported`) e invio del corpo con controllo di flusso (`send::{Env, SendSlot, SendEnd, send_body}`).
