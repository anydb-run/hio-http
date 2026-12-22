[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chino simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Enmarcado a nivel de bytes HTTP/1.1 compartido entre el cliente y el servidor de hio.

Ambas direcciones analizan el mismo formato en línea, por lo que el núcleo de análisis sensible a la seguridad se mantiene en una única instancia: división de líneas de campo, ventana de prelectura, decodificación de transferencia chunked y plegado de campos de conexión y enmarcado. La tabla de tokens y el escaneo de bytes de control de RFC 9110 provienen de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) y se comparten con HTTP/2 y HTTP/3. Cada capa de protocolo conserva únicamente su propia línea inicial, su política de dirección y su mapeo de errores.

## Características principales

- El escaneo compartido de bytes de control evalúa ocho bytes a la vez según la palabra de máquina; la tabla de tokens se genera en tiempo de compilación.
- Tanto los nombres como los valores de los campos son intervalos de bytes sobre la ventana de lectura; al dividir los campos no se copia su contenido.
- La ventana de lectura solo avanza la posición ya consumida sin mover bytes; el encabezado completo se divide directamente en vistas sin copia sobre el mismo bloque.
- El único escáner incremental de encabezados mantiene el cursor de línea, la detección de CRLF y de líneas en blanco, el recuento de campos y dos límites; el cliente y el servidor solo proporcionan la línea inicial, la política de dirección y la construcción de errores.
- El plegado de los campos `Connection`, `Content-Length` y `Transfer-Encoding` se implementa una sola vez en este crate; ambos extremos solo eligen la política ante longitud repetida y codificación desconocida.
- El decodificador chunked solo conserva la máquina de estados; la ventana de lectura, la transferencia y los tiempos de espera los proporciona la conexión.
- Un único tipo de error distingue entre contrabando, protocolo, campo, límite excedido, EOF, tiempo de espera y fallo de transferencia; cada lado lo mapea a sus propios errores.
- Solo depende de `hio_buf`, `hio_exec` y `hio_trait`, sin vincularse a un transporte ni a un bucle de eventos concreto.

## Uso

Dividir los campos de una línea:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name y field.val toman prestados los bytes de entrada.
```

Leer el encabezado sobre cualquier transporte `AsyncReadRent` y a continuación leer el cuerpo chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Seguir rellenando la ventana de lectura hasta que contenga el encabezado completo y a continuación extraerlo.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Entregar los bytes al llamador y luego consumirlos.
  body.consume(cnt);
}
```

## Interfaz

- Gramática: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalos: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Plegado de enmarcado: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Ventana de lectura: `Recv`.
- Escaneo de encabezados: `HeadScan`, `HeadLine`.
- Cuerpo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Errores: `FrameErr`, `TXT_BARE_LF` y los textos `text` compartidos entre el cliente y el servidor.
