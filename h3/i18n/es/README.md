# hio_h3

Implementación de HTTP/3 y QPACK basada en la capa de transporte [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

El crate implementa los marcos, el flujo de control y los flujos de solicitud bidireccionales del RFC 9114, así como la tabla estática y la tabla dinámica acotada compartida por todas las solicitudes dentro de una misma conexión según el RFC 9204 (QPACK). Cada conexión ocupa solo una conexión QUIC; todos los flujos permanecen en su núcleo correspondiente y la ruta de solicitud no contiene `Arc`, bloqueos, objetos `dyn` ni futures empaquetados.

## Evaluación del rendimiento

Se realiza una comparación de extremo a extremo mediante el servidor de doble pila de [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Ejecutado en local, los valores mostrados en la terminal son mediciones reales:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Características principales

- Implementa los marcos `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` y `MAX_PUSH_ID` del RFC 9114.
- El primer marco del flujo de control debe ser `SETTINGS`; se rechazan los flujos unidireccionales clave duplicados y se deniegan las nuevas solicitudes según el número de flujo indicado en `GOAWAY`.
- El cliente nunca declara `MAX_PUSH_ID`; si recibe un `PUSH_PROMISE` o un flujo de push, cierra la conexión con `H3_ID_ERROR`. El servidor, al recibir un `PUSH_PROMISE`, lo rechaza igualmente con `H3_FRAME_UNEXPECTED`.
- Los tipos de marco desconocidos, los tipos de marco GREASE y los elementos de configuración desconocidos se ignoran de forma segura; los números de marco reservados de HTTP/2 se rechazan con `H3_FRAME_UNEXPECTED`.
- La tabla estática de QPACK, los enteros de prefijo, las cadenas Huffman compartidas a través de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), los flujos unidireccionales del codificador y el decodificador, la inserción en la tabla dinámica, la copia, la eliminación circular, la confirmación de segmentos, la cancelación de flujos y el incremento del contador de inserciones. Los nombres de campo y valores de campo largos que no usan Huffman se refieren directamente al búfer del marco `HEADERS`, sin volver a copiarlos campo por campo.
- Cuando el contador de inserciones requerido por un segmento de campos aún no se ha alcanzado, se espera el flujo del codificador del par; en cuanto llegan las entradas, se decodifican inmediatamente y quedan sujetas al límite de flujos bloqueados ya declarado.
- El codificador avanza el recuento de inserciones recibidas conforme a la confirmación de cada segmento, y cesa de insertar en la tabla dinámica una vez que la suma de dicho recuento y la ventana de entradas de la tabla dinámica se agota; el Required Insert Count no será interpretado por el extremo remoto como un valor con desbordamiento circular.
- Los tipos de conexión del servidor y del cliente admiten encabezados de solicitud, cuerpo de solicitud por flujo, trailers, respuesta por flujo y `GOAWAY`.
- El servidor analiza los encabezados de solicitud por separado en cada flujo de solicitud; un encabezado lento no bloquea los flujos aceptados posteriormente.
- Cuando un cuerpo de solicitud o respuesta sin leer por completo se descarta, se envía `STOP_SENDING` al par y se liberan el flujo y la cuota de control de flujo de la conexión.
- `read_timeout` solo limita el apretón de manos de los flujos unidireccionales y cada lectura individual de un flujo de solicitud o respuesta; los flujos de control y QPACK ya establecidos pueden permanecer inactivos durante largo tiempo, por lo que no constituye un tiempo de espera de inactividad de la conexión.
- `head_timeout` limita la duración total de la lectura de un encabezado completo, desde su inicio (incluida la espera del primer byte) hasta la decodificación final de los campos, incluyendo la espera por bloqueo de QPACK. Un encabezado lento o bloqueado no ocupa indefinidamente la tarea de procesamiento de encabezados; la lectura del cuerpo sigue estando limitada únicamente por `read_timeout`.
- Al escribir la respuesta, mientras se espera el siguiente bloque se supervisa simultáneamente el `STOP_SENDING` del par; si se cancela el flujo, se despierta de inmediato al productor para que finalice.
- Los encabezados de solicitud se validan según el RFC 9114: los nombres de encabezados deben estar en minúsculas, los valores de campo no pueden comenzar ni terminar con SP o HTAB, los encabezados pseudo deben preceder a los campos normales, no pueden repetirse, se prohíben los campos de salto a salto y se comprueba `content-length`.

## Uso

El ejemplo completo y ejecutable se encuentra en `examples/echo.rs`: inicia un punto final QUIC autofirmado, procesa una solicitud e imprime la respuesta.

Una vez completado el apretón de manos de QUIC, el servidor:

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

Cliente:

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

La configuración TLS de QUIC debe incluir `hio_h3::ALPN_H3` en `alpn_protocols`.

## Interfaz

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: los ajustes contenidos en los marcos `SETTINGS` del par.
- `QpackEncoder` y `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` y `static_entry`: la tabla dinámica y las entradas estáticas del RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` y `validate_field`: tipos de encabezado decodificados y validación sintáctica de los campos.
- `response_from_field` y `trailer_from_field`: analizan el segmento de encabezados de respuesta y el segmento trailer; cada campo se escanea gramaticalmente una sola vez, y `content-length` se resuelve en el mismo barrido.
- `Error`, `Result`, `code` y `ALPN_H3`: tipos de error y constantes del protocolo.
