[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chinés simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivas de formato de liña HTTP/2 compartidas entre o cliente e o servidor de hio.

Reúne as partes que ambas as partes deben manter sincronizadas: HPACK segundo RFC 7541, codificación e decodificación de tramas segundo RFC 9113, e a porta de difusión por xeración nun único núcleo. Os búferes usan de forma unificada `hio_buf::LocalBuf`; os campos decodificados e as cargas útiles das tramas apuntan á xanela de lectura da transmisión, sen realizar copias adicionais. Os módulos son independentes entre si, e o chamador só importa as partes que necesita.

## Características principais

- A táboa estática de HPACK xérase en tempo de compilación; a codificación dos campos máis habituais só require unha consulta na táboa, sen escaneo nin asignación.
- A táboa de Huffman procede de `hio_http_base`; a decodificación usa unha táboa rápida de 12 bits para resolver dunha vez un ou dous símbolos, e os códigos longos recurren á decodificación bit a bit especificada; comprábanse os bits de recheo, o EOS incorporado e o límite de expansión.
- A táboa dinámica concentra os bytes das entradas nun único `LocalBufMut` e mantén un índice circular unicamente para os descritores; a cadea de hash dos nomes permite que tanto a coincidencia exacta como a coincidencia só polo nome requiran unha única percorrida.
- Aínda que se supere o límite establecido polo chamador, o decodificador consome o bloque de cabeceiros completo para garantir que a táboa dinámica compartida permaneza sincronizada coa contraparte; o exceso de límite fai fallar unicamente o fluxo correspondente.
- O lector de tramas reutiliza a mesma xanela de lectura; as tramas completas divídense directamente en vistas da xanela, as tramas pequenas non incrementan o número de lecturas nin reciben asignacións separadas.
- A porta de difusión por xeración usa `Cell<u64>` para rexistrar a xeración; os agardantes substitúen primeiro a xeración e despois rexístranse, de modo que os cambios de estado producidos entre a comprobación e o rexistro non perden o espertar.
- Cada espera mantén un nó independente; varias agardas que comparten o mesmo espertador de tarefas non se espertan nin se cancelan entre si.
- Só depende de `hio_buf`, `hio_sync` e `hio_trait`, sen quedar vinculado a unha transmisión ou a un bucle de eventos concretos.

## Uso

Os tres módulos poden importarse por separado. Ler unha trama:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx é calquera transmisión AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id e frame.payload
}
```

Decodificar un bloque de cabeceiros de solicitude:

```rust
use hio_h2::hpack::HpackDecoder;

// raw é o bloque de cabeceiros completo nun LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size corresponde ao header list size do punto 6.5.2 de RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name e field.val son vistas de LocalBuf.
  }
}
```

Codificar un campo:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Agardar un cambio no estado compartido:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaz

- `frame`: `Frame` e `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, así como constantes para os tipos de trama, indicadores, códigos de erro, identificadores de configuración e tamaños.
- `head`：`PendingHead`、`HeadFragErr` e `MAX_EMPTY_FRAG`, concatenación incremental de bloques de cabeceira que cruzan `CONTINUATION` segundo o límite de bytes e o orzamento de fotogramas baleiros.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` e `ENTRY_OVERHEAD`; a comprobación do segmento de peche `trailer_ok`; a codificación e decodificación Huffman reexportan desde `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len` e `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` e `wait`.
- `mux`：máquina de estados de multiplexeo de conexión compartida entre cliente e servidor (`conn::{Conn, Slot, Role, Fail}`), xanela de recepción e medición de crédito (`flow::{ConnFlow, StreamFlow}`), espazo de identificadores de fluxo (`id::StreamId`), cola de fotogramas de saída (`out::{Out, MAX_PENDING_CTRL}`), tarefas de escritura por lotes (`pump::{Writer, write_pump}`, con retroceso automático secuencial para `Unsupported`) e envío do corpo con control de fluxo (`send::{Env, SendSlot, SendEnd, send_body}`).
