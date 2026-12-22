[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Cinese semplificato](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Il framing a livello di byte HTTP/1.1 condiviso tra client e server di hio.

Entrambe le direzioni analizzano lo stesso formato di linea; pertanto il nucleo di analisi sensibile alla sicurezza ne mantiene una sola copia: suddivisione delle righe di campo, finestra di prelettura, decodifica del trasferimento chunked e compressione dei campi di connessione/frame. La tabella dei token di RFC 9110 e la scansione dei byte di controllo provengono da [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) e sono condivise con HTTP/2 e HTTP/3. Ogni livello di protocollo conserva solo la propria riga iniziale, le proprie strategie di direzione e le proprie mappature degli errori.

## Caratteristiche principali

- La scansione condivisa dei byte di controllo valuta otto byte alla volta in base alla parola macchina; la tabella dei token viene generata in fase di compilazione.
- Sia i nomi che i valori dei campo sono intervalli di byte all'interno della finestra di lettura; la suddivisione dei campi non copia il contenuto.
- La finestra di lettura avanza solo fino alla posizione già consumata, senza spostare i byte; l'intestazione completa viene suddivisa direttamente in viste zero-copy dello stesso blocco.
- L'unico scanner incrementale delle intestazioni mantiene il cursore di riga, i flag per CRLF e righe vuote, il conteggio dei campi e due limiti massimi; client e server forniscono solo la riga iniziale, le strategie di direzione e la costruzione degli errori.
- La compressione dei campi `Connection`, `Content-Length` e `Transfer-Encoding` viene eseguita una sola volta in questo crate; le due estremità scelgono solo le strategie relative a lunghezze duplicate e codifiche sconosciute.
- Il decodificatore chunked conserva solo la macchina a stati; la finestra di lettura, il trasferimento e i timeout sono forniti dalla connessione.
- Un unico tipo di errore distingue smuggling, protocolli, campi, superamenti di limite, EOF, timeout e fallimenti di trasferimento; ciascuna estremità lo mappa ai propri errori.
- Dipende solo da `hio_buf`, `hio_exec` e `hio_trait`, senza legarsi a un trasporto o a un event loop specifici.

## Utilizzo

Suddividere le righe di un campo:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name e field.val prendono in prestito i byte di input.
```

Leggi l'intestazione su un qualsiasi trasporto `AsyncReadRent`, quindi leggi il corpo chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Continua a riempire la finestra di lettura finché non contiene l'intestazione completa, quindi estraila.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Consegna i byte al chiamante e consumali.
  body.consume(cnt);
}
```

## Interfacce

- Grammatica: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalli: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Compressione dei frame: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Finestra di lettura: `Recv`.
- Scansione delle intestazioni: `HeadScan`, `HeadLine`.
- Corpo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Errori: `FrameErr`, `TXT_BARE_LF` e i testi `text` condivisi tra client e server.
