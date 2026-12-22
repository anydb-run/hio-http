[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Català](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitius del format de fil HTTP/2 compartits entre el client i el servidor de hio.

Agrupa en un sol lloc les parts que ambdós costats han de mantenir coherents: HPACK (RFC 7541), codificació i descodificació de marcs (RFC 9113) i la porta de difusió per generació en un sol nucli. Els búfers utilitzen uniformement `hio_buf::LocalBuf`; els camps desxifrats i la càrrega dels marcs apunten a la finestra de lectura de la transmissió, sense cap còpia. Els mòduls són independents entre si; el cridador només importa el que necessita.

## Característiques principals

- La taula estàtica HPACK es genera en temps de compilació; l'encodificació de camps habituals requereix només una cerca per taula, sense escaneig ni assignació.
- La taula Huffman prové de `hio_http_base`; el descodificador utilitza una taula ràpida de 12 bits per extreure un o dos símbols d'un sol cop, i per a codis llargs es recorre al descodificat bit a bit de l'especificació; es comproven els bits de reompliment, l'EOS incrustat i el límit de desenvolupament.
- La taula dinàmica concentra els bytes de les entrades en un sol `LocalBufMut`; només es manté un índex circular per als descriptors; la cadena de hash de noms fa que tant el coincidiment exacte com el coincidiment només per nom requereixin un sol recorregut.
- El descodificador consumeix el bloc d'encapçalament complet fins i tot si excedeix el límit del cridador, garantint que la taula dinàmica compartida estigui sincronitzada amb el parell; excedir el límit només fa fallar l'esdeixida corresponent.
- El lector de marcs reutilitza la mateixa finestra de lectura; un marc complet es parteix directament en vistes de la finestra; els marcs petits no incrementen el nombre de lectures ni s'assignen per separat.
- La porta de difusió per generació registra la generació en un `Cell<u64>`; els esperadors primer substitueixen la generació i després es registren; els canvis d'estat que ocorren entre la comprovació i el registre no es perdran en cap despertarida.
- Cada espera manté un node independent; diverses esperes que comparteixen el mateix despertador de tasques no es desperten ni es cancel·len mútuament.
- Només depèn de `hio_buf`, `hio_sync` i `hio_trait`; no s'uneix a cap transmissió ni bucle d'esdeveniments concret.

## Ús

Els tres mòduls es poden importar per separat. Llegir un marc:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx és qualsevol transmissió AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id i frame.payload
}
```

Desxifrar el bloc d'encapçalament d'una petició:

```rust
use hio_h2::hpack::HpackDecoder;

// raw és el bloc d'encapçalament complet (LocalBuf).
let mut dec = HpackDecoder::new();
// max_list_size és el header list size de la secció 6.5.2 de la RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name i field.val són vistes de LocalBuf.
  }
}
```

Codificar un camp:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Esperar un canvi de l'estat compartit:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfície

- `frame`: `Frame` i `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, així com constants de tipus de marc, banderes, codis d'error, identificadors de configuració i mides.
- `head`: `PendingHead`, `HeadFragErr` i `MAX_EMPTY_FRAG`; ensambla de forma incremental blocs d'encapçalament que abracen `CONTINUATION`, segons el límit de bytes i el pressupost de trames buides.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` i `ENTRY_OVERHEAD`, comprovació del tram de rematada `trailer_ok`, codificació i descodificació Huffman reexportades per `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` i `wait`.
- `mux`: màquina d'estats de multiplexació de connexions compartida entre el client i el servidor (`conn::{Conn, Slot, Role, Fail}`), finestra de rebuda i comptabilitat de crèdits (`flow::{ConnFlow, StreamFlow}`), espai d'identificadors de flux (`id::StreamId`), cua de trames sortints (`out::{Out, MAX_PENDING_CTRL}`), tasques d'escriptura en lots (`pump::{Writer, write_pump}`, amb retrocés automàtic i seqüencial davant `Unsupported`) i enviament del cos amb control de flux (`send::{Env, SendSlot, SendEnd, send_body}`).
