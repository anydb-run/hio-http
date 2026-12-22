# hio_h3

HTTP/3 și QPACK implementate pe baza stratului de transport [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-ul implementează cadrele, fluxul de control și fluxurile bidirecționale de cereri din RFC 9114, precum și tabelul static și tabelul dinamic limitat, partajat de toate cererile din aceeași conexiune, conform RFC 9204 QPACK. Fiecare conexiune ocupă o singură conexiune QUIC, toate fluxurile rămân pe nucleul căruia îi aparțin, iar calea cererii nu conține `Arc`, blocaje, obiecte `dyn` sau future-uri ambalate.

## Evaluarea performanței

Se realizează o comparație end-to-end prin intermediul serverului cu stivă dublă [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Rulat local, valorile din terminal sunt toate măsurate în practică:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Caracteristici principale

- Implementează cadrele `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` și `MAX_PUSH_ID` din RFC 9114.
- Primul cadru al fluxului de control trebuie să fie `SETTINGS`; fluxurile unice cheie duplicate sunt respinse, iar cererile noi sunt respinse conform ID-ului de flux din `GOAWAY`.
- Clientul nu declară niciodată `MAX_PUSH_ID` și închide conexiunea cu `H3_ID_ERROR` la primirea unui `PUSH_PROMISE` sau a unui flux de push; serverul respinge `PUSH_PROMISE` cu `H3_FRAME_UNEXPECTED`.
- Tipurile de cadre necunoscute, tipurile GREASE și elementele de setare necunoscute sunt ignorate în siguranță; numerele de cadre rezervate de HTTP/2 sunt respinse cu `H3_FRAME_UNEXPECTED`.
- Tabelul static QPACK, întregii prefix, șirurile Huffman partajate prin [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), fluxurile unice ale codificatorului și decodificatorului, inserarea în tabelul dinamic, copierea, eliminarea circulară, confirmarea pe segmente, anularea fluxului și incrementarea contorului de inserare. Numele și valorile câmpurilor lungi, ne-Huffman, sunt referite direct din bufferul cadrului HEADERS, fără copiere câmp cu câmp.
- Când contorul de inserare necesar segmentului de câmpuri nu a fost atins, se așteaptă fluxul codificator al celeilalte părți; odată ce intrările sosesc, sunt decodificate imediat, sub rezerva limitei declarate a fluxurilor blocate.
- Codificatorul avansează numărul de inserări primite odată cu confirmarea segmentului și, după ce fereastra de intrări din tabelul dinamic pentru acest număr este epuizată, nu mai inserează în tabelul dinamic; Required Insert Count nu va fi citit de celălât capăt ca o valoare de derulare.
- Tipurile de conexiune pentru server și client oferă antete de cerere, corpuri de cerere în flux, trailer-e, răspunsuri în flux și `GOAWAY`.
- Serverul analizează antetele de cerere independent pentru fiecare flux de cerere; antetele lente nu blochează fluxurile acceptate ulterior.
- Când un corp de cerere sau de răspuns necitit integral este abandonat, se trimite `STOP_SENDING` celeilalte părți, eliberând fluxul și cota de control al fluxului a conexiunii.
- `read_timeout` limitează doar negocierile fluxurilor unice și operații unice de citire a unui flux de cerere sau răspuns; fluxurile de control și QPACK deja stabilite pot rămâne inactive pe perioade lungi, deci nu este un timeout de inactivitate a conexiunii.
- `head_timeout` limitează durata totală de citire a unui antet complet, de la începutul citirii (inclusiv așteptarea primului octet) până la finalizarea decodării câmpurilor, inclusiv așteptarea de blocare QPACK; antetele lente sau blocate nu vor ocupa pe termen lung sarcina de procesare a antetelor; citirea corpului rămâne supusă doar lui `read_timeout`.
- La scrierea răspunsului, așteptarea următoarei bucăți monitorizează simultan `STOP_SENDING` de la cealaltă parte; dacă fluxul este anulat, producătorul este trezit imediat pentru a ieși.
- Antetele de cerere sunt validate conform RFC 9114: numele antetelor trebuie să fie cu litere mici, valorile câmpurilor nu pot începe sau se termina cu SP sau HTAB, pseudo-antetele trebuie să apară înainte de câmpurile obișnuite, pseudo-antetele nu pot fi duplicate, câmpurile hop-by-hop sunt interzise, iar `content-length` este verificat.

## Utilizare

Un exemplu complet și rulabil se găsește în `examples/echo.rs`: pornește un endpoint QUIC auto-semnat, procesează o cerere și afișează răspunsul.

Serverul, după finalizarea negocierii QUIC:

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

Clientul:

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

Configurația TLS a QUIC trebuie să includă `hio_h3::ALPN_H3` în `alpn_protocols`.

## Interfețe

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: setările din cadrele `SETTINGS` ale celeilalte părți.
- `QpackEncoder` și `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` și `static_entry`: tabelul dinamic și intrările statice din RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` și `validate_field`: tipurile de anteturi decodate și validarea sintaxei câmpurilor.
- `response_from_field` și `trailer_from_field`: analizează segmentul antetului de răspuns și segmentul trailer; fiecare câmp este supus unei singure scaneări gramaticale, iar `content-length` este analizat în cadrul aceleiași scaneări.
- `Error`, `Result`, `code` și `ALPN_H3`: tipuri de erori și constante de protocol.
