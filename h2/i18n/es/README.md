[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chino simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivas del formato de línea HTTP/2 compartidas entre el cliente y el servidor de hio.

Agrega las partes que ambas partes deben mantener en sincronía: HPACK según RFC 7541, codificación y decodificación de tramas según RFC 9113, y la puerta de difusión por generaciones en un solo núcleo. Los búferes utilizan de forma unificada `hio_buf::LocalBuf`; los campos decodificados y la carga útil de las tramas apuntan a la ventana de lectura de la transmisión, sin copias adicionales. Los módulos son independientes entre sí y el llamador solo importa las partes que necesita.

## Características principales

- La tabla estática de HPACK se genera en tiempo de compilación; la codificación de los campos habituales requiere una sola consulta a la tabla, sin escaneo ni asignación.
- La tabla Huffman proviene de `hio_http_base`; la decodificación emplea una tabla rápida de 12 bits para resolver de uno a dos símbolos en una sola pasada, y los códigos largos caen en la decodificación bit a bit especificada. Se verifican los bits de relleno, el EOS incrustado y el límite de expansión.
- La tabla dinámica concentra los bytes de las entradas en un único `LocalBufMut` y solo mantiene un índice circular para los descriptores; la cadena de hash de nombres permite que tanto la coincidencia exacta como la coincidencia solo por nombre se resuelvan en un solo recorrido.
- El decodificador consume el bloque de cabecera completo incluso si excede el límite del llamador, garantizando que la tabla dinámica compartida permanezca sincronizada con el par; solo se marca el flujo correspondiente como fallido.
- El lector de tramas reutiliza la misma ventana de lectura; las tramas completas se fragmentan directamente como vistas de la ventana, las tramas pequeñas no incrementan el número de lecturas ni generan asignaciones por separado.
- La puerta de difusión por generaciones registra la generación mediante `Cell<u64>`; los esperantes primero obtienen la generación y luego se registran, de modo que los cambios de estado ocurridos entre la comprobación y el registro no pierden la notificación.
- Cada espera mantiene un nodo independiente; las múltiples esperas que comparten el mismo despertador de tareas no se despiertan ni se cancelan entre sí.
- Depende únicamente de `hio_buf`, `hio_sync` y `hio_trait`, sin vincularse a una transmisión ni a un bucle de eventos concretos.

## Uso

Los tres módulos pueden importarse por separado. Para leer una trama:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx es cualquier transmisión que implemente AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id y frame.payload
}
```

Para decodificar un bloque de cabecera de solicitud:

```rust
use hio_h2::hpack::HpackDecoder;

// raw es el bloque de cabecera completo como LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size corresponde al header list size definido en la sección 6.5.2 de RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name y field.val son vistas de tipo LocalBuf.
  }
}
```

Para codificar un campo:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Para esperar un cambio en el estado compartido:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaz

- `frame`: `Frame` y `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, así como constantes para los tipos de trama, banderas, códigos de error, identificadores de configuración y tamaños.
- `head`: `PendingHead`, `HeadFragErr` y `MAX_EMPTY_FRAG`, concatenación incremental de bloques de encabezado que cruzan `CONTINUATION` según el límite de bytes y el presupuesto de tramas vacías.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` y `ENTRY_OVERHEAD`; comprobación del segmento de cola mediante `trailer_ok`; la codificación y decodificación Huffman se reexportan desde `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len` y `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` y `wait`.
- `mux`: máquina de estados de multiplexación de conexiones compartida entre cliente y servidor (`conn::{Conn, Slot, Role, Fail}`), ventana de recepción y medición de crédito (`flow::{ConnFlow, StreamFlow}`), espacio de identificadores de flujo (`id::StreamId`), cola de tramas salientes (`out::{Out, MAX_PENDING_CTRL}`), tareas de escritura por lotes (`pump::{Writer, write_pump}`, con retroceso secuencial automático para `Unsupported`) y envío del cuerpo con control de flujo (`send::{Env, SendSlot, SendEnd, send_body}`).
