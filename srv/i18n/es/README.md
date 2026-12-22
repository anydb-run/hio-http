# hio_srv

Servidor HTTP de hio que, por defecto, ofrece HTTP/1.1 y permite habilitar HTTP/2 y HTTP/3 mediante características.

Los encabezados de solicitud se analizan in situ dentro de la ventana de lectura; el enrutamiento y los middlewares se combinan en tiempo de compilación en un tipo genérico; las respuestas admiten almacenamiento en búfer de una sola vez y envío en flujo. Cada conexión permanece en el núcleo que la aceptó; en la ruta de la solicitud no hay `Arc`, bloqueos, objetos `dyn` ni futures empaquetados.

## Características principales

- Análisis de encabezados sin copia: tanto los nombres de campo como los valores son intervalos de bytes dentro de la ventana de lectura, sin convertirse en `String`; el escaneo SIMD, la tabla de tokens de RFC 9110 y la decodificación chunked provienen de `hio_http1` y comparten el mismo núcleo de seguridad con el cliente.
- Protección estricta contra el request smuggling: se rechaza la coexistencia de `Content-Length` y `Transfer-Encoding`, longitudes duplicadas, obs-fold y caracteres de control, además de limitarse el tamaño y el número de campos de los encabezados de solicitud.
- Admite cuerpos de solicitud vacíos, con `Content-Length` y con `Transfer-Encoding: chunked`, y los decodifica de forma unificada en un `LocalBuf`.
- `H1Conn` puede leer el cuerpo de la solicitud en un `LocalBuf` o producirlo bloque a bloque; la ruta del `Router` recopila el cuerpo completo antes de la distribución, de modo que la función de procesamiento siempre recibe el contenido completo.
- Las respuestas admiten almacenamiento en búfer de una sola vez y envío en flujo por bloques; el manejador de envío en flujo es `ChunkTx`.
- La compresión de respuestas está activada por defecto (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 y HTTP/3 comparten el mismo mecanismo de decisión, reutilizan el codificador por núcleo y añaden automáticamente `Vary: Accept-Encoding`, debilitan los `ETag` fuertes y envían las respuestas en streaming de forma inmediata.
- Por defecto, se descomprimen los cuerpos de solicitud que incluyan `Content-Encoding`, con un límite doble de una ventana de 8 MiB y `SrvCfg::max_body_len`. En caso de fallo, se devuelven `415`, `413` o `400`, respectivamente.
- `StreamBody::deferred` y `ChunkTx::write_head` permiten el envío diferido de los encabezados de respuesta; `ChunkTx::release_head`, síncrona, está pensada para guardias `Drop`, y ambas permiten implementar una barrera de escritura de encabezados en el nivel superior.
- Cuando falla la escritura en la conexión, se cierra el canal de inmediato y el envío de `ChunkTx` genera un error. `ChunkTx::closed` permite suspender la ejecución hasta recibir la notificación de cierre del extremo emisor, a fin de cancelar a tiempo las tareas del upstream.
- Se registran callbacks al final del flujo mediante `StreamBody::on_done` y `Response::on_stream_done`. Cuando el flujo finaliza correctamente, sea abortado por el otro extremo o falle durante la escritura, se reciben el estado final, el número de bytes escritos y el `StreamOutcome`. Si se registran varios callbacks, se ejecutan en cadena y en orden.
- El servidor registra en el destino de logs `hio_srv::conn` los errores de nivel de conexión relacionados con el handshake, el agotamiento del tiempo de análisis de encabezados y la fragmentación del protocolo.
- El genérico `Router` admite `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` y `layer`.
- Funcionalidad opcional `tls` que realiza la negociación del servidor mediante `hio_tls`.
- Funcionalidad opcional `h2` que proporciona un servidor HTTP/2: HPACK, multiplexación de flujos, control de flujo, análisis de `PRIORITY`, `PING`, `RST_STREAM` y `GOAWAY`.
- Funcionalidad opcional `h3` que proporciona un servidor HTTP/3 mediante `hio_quic`: tramas RFC 9114, QPACK RFC 9204, escucha dual TCP y UDP en el mismo puerto, y descubrimiento de `Alt-Svc`. Al deshabilitar esta funcionalidad no se compila ningún código HTTP/3 ni QUIC.
- Las conexiones TLS se distribuyen por ALPN; las conexiones en texto plano primero detectan el preámbulo de conexión h2c, y las peticiones HTTP/1.1 se entregan al analizador HTTP/1.1 sin necesidad de esperar el preámbulo.
- Las respuestas por flujo de HTTP/2 utilizan `ChunkTx` y la barrera de cabeceras diferidas, con retroalimentación de control de flujo; cuando la contraparte reinicia un flujo, se interrumpe de inmediato el lado de la aplicación.
- Parada elegante mediante el cerrojo de Ctrl+C/SIGTERM proporcionado por `hio_signal::ShutdownFlag` y `watch_ctrl_c`, esperando a que las conexiones en curso finalicen dentro de la ventana de drenado.

## Uso

El siguiente ejemplo corresponde a `examples/hello.rs`.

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

Este crate solo ofrece `Server::on` y `Server::with_listener`, controlados de forma explícita por recepción. Los métodos implícitos `bind` y `with_ctrl_c`, que capturan el entorno de ejecución actual, los proporciona la fachada [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), evitando que el paquete de protocolo dependa de forma inversa de la fachada.

## Interfaz

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parámetros del endpoint QUIC y la tabla QPACK de `serve_h3`; el límite de conexiones y los temporizadores se toman uniformemente de `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; se instala mediante `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; capa de política de compresión a nivel de ruta que puede sobrescribir la configuración de compresión de un subárbol o montar una `CodecStack` estática compuesta por `Codec` personalizados.
- `StreamBody`, `ChunkTx` y callbacks de finalización: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; antes de enviar los encabezados diferidos aún se pueden llamar a `header`, `set_cookie` y `set_status`. Al finalizar el flujo, se pasa a los callbacks `StreamDone` y `StreamOutcome`.
- `Layer` y `Service`: contrato de middleware que envuelve el servicio interno por valor.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: límites máximos de encabezados y cuerpos de solicitud, conexiones persistentes, tiempo de espera para cada lectura, presupuesto total para encabezados, ventana de vaciado, `with_max_stream_limit` y `with_compress`; `with_head_timeout` establece el presupuesto total `head_timeout` para los encabezados, que restringe por separado el handshake TLS, la detección de HTTP/2 en texto plano, el preface posterior al handshake y el intervalo desde el primer byte de encabezado hasta el encabezado completo; en HTTP/3, un único encabezado de solicitud también está sujeto a este presupuesto. En conexiones ya establecidas, la espera inactiva de keep-alive sigue estando limitada únicamente por `read_timeout`.
## Estructura de archivos

- `src/server.rs`: vinculación, escucha
- `src/router.rs`, `src/layer.rs`: Ruteo genérico, coincidencia de métodos y capa de middleware.
- `src/ctx.rs`, `src/body.rs` y `src/http.rs`: tipos comunes como el contexto de la solicitud, el cuerpo de la solicitud y la versión HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: decisión de compresión, pool de codificadores y capa de política a nivel de ruta.
- `src/response.rs` y `src/write.rs`: respuesta con búfer, `StreamBody`, `ChunkTx` y barrera de escritura de encabezados.
- `src/h1/`: conexión y vista de encabezados de HTTP/1.1; la gramática de segmentación, la división de campos y la decodificación chunked provienen de `hio_http1`, y `scan.rs` solo conserva la especialización para el servidor.
- `src/h2/`: conexión y tabla de flujos de HTTP/2; `conn/` se divide en despacho, tramas, ciclo de vida, bombeo y estado.
- `src/h3/`: vista de encabezados y corutina de escritura de HTTP/3.

## Compresión

La funcionalidad `compress` está activada por defecto. Para cada respuesta, se negocia un codificador entre `zstd`, `br` y `gzip` según la preferencia del servidor, basándose en `Accept-Encoding`. Las respuestas inferiores a `min_len`, las ya codificadas, las respuestas por rangos, los tipos de medio que ya son formatos comprimidos y las respuestas marcadas con `no_compress` se envían sin comprimir. Siempre que la respuesta entre en la negociación de contenido (no esté desactivada, la tabla de preferencias no esté vacía, alcance `min_len` y el estado y el tipo de medio sean codificables), se incluye `Vary: Accept-Encoding`, independientemente de que la solicitud lo declare o coincida con algún codificador compatible con el servidor. Este campo no se añade cuando la respuesta es inferior a `min_len`, tiene un tipo de medio no codificable, está marcada con `no_compress` o se usa `disabled()`. Durante la compresión real, los `ETag` fuertes se debilitan.

`CompressLayer` solo modifica la política de un subárbol: `CompressCfg::disabled()` desactiva la compresión y deja de enviar `Vary: Accept-Encoding`, mientras que `min_len`, `pref_li` y los parámetros de codificación sobrescriben la configuración del servidor. `with_stack` monta una `CodecStack` personalizada, que negocia el codificador correspondiente y gestiona por sí misma la codificación de respuestas en búfer y en streaming; además, debilita los `ETag` fuertes y marca la respuesta. Si el pipeline de escritura detecta que ya existe una codificación, omite la operación y no vuelve a comprimir. Cuando el cliente no acepta dicho codificador y se mantiene el texto plano, sigue añadiéndose `Vary: Accept-Encoding`. Antes de liberar los encabezados diferidos, todavía se pueden modificar el estado y los encabezados; por tanto, los codificadores personalizados los transmiten sin alteraciones: no escriben `Content-Encoding` ni `Vary` y no debilitan los `ETag`.

Las respuestas en búfer se comprimen en su totalidad; si el resultado no es más pequeño, se restaura el contenido original. En las respuestas en streaming, cada bloque recibido vacía el canal, descarga el codificador y se envía de inmediato; los bloques pequeños no necesitan esperar a que se complete el búfer interno. Cuando el extremo emisor ha cerrado por completo un flujo con encabezados diferidos, estos se fusionan en un único bloque y se escribe un `Content-Length` exacto.

Los cuerpos de solicitud con `Content-Encoding` se descomprimen antes de entrar en `Ctx::body()`. Se aceptan como máximo dos capas, que se descomprimen en orden inverso; la ventana declarada no puede superar los 8 MiB y la salida descomprimida no puede exceder `SrvCfg::max_body_len`. Los codificadores desconocidos o con demasiadas capas anidadas devuelven `415`; el descomprimido que exceda el límite devuelve `413`, y los fotogramas dañados devuelven `400`. En HTTP/1.1, un error cierra la conexión; en HTTP/2 y HTTP/3, solo se reinicia el flujo actual.

## TLS

Al activar la característica `tls`, pase `hio_tls::TlsAcceptor` a `Server::with_tls`. Si no se activa, no se incluyen dependencias de TLS.

## HTTP/2

Active la característica `h2`. La compilación por defecto sigue incluyendo solo HTTP/1.1; si no se activa, no se añade ninguna dependencia.

Las conexiones TLS se distribuyen según ALPN: al negociar `h2` se entra en una conexión HTTP/2; al negociar `http/1.1` o sin protocolo negociado se entra en HTTP/1.1; cualquier otro protocolo se cierra directamente. El servidor declara la lista de protocolos compatibles mediante constantes integradas:

```rust
// La configuración del servidor de rustls enumera los protocolos ALPN compatibles con este servicio.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

En conexiones en texto plano se detecta el preámbulo de conexión HTTP/2 comparando byte a byte y deteniéndose en el primer desajuste; por ello, las solicitudes HTTP/1.1 breves se entregan al analizador HTTP/1.1 sin esperar bytes adicionales. Los bytes leídos durante la detección se reenvían tal cual a dicho analizador.

La función de procesamiento lee `Version::Http2` en una solicitud HTTP/2 y continúa utilizando el mismo conjunto de `Ctx`, `Router`, `Response`, `StreamBody` y `ChunkTx`. La respuesta con búfer se codifica como una trama `HEADERS` y tramas `DATA` sujetas al control de flujo; la respuesta en streaming respeta la barrera de retraso de encabezados antes de enviar los encabezados y, a continuación, divide cada bloque de datos según el tamaño de trama del par y las ventanas de envío a nivel de conexión y de flujo. Cuando el par envía `RST_STREAM`, el flujo se interrumpe de inmediato y la siguiente llamada a `ChunkTx::send` desde la capa de negocio devuelve `StreamClosed`. `SrvCfg::with_max_stream_limit` establece el límite máximo de flujos concurrentes publicado externamente.

Durante el apagado, la conexión envía un `GOAWAY` con el número del primer flujo rechazado, deniega nuevos flujos y espera a que finalicen los flujos ya aceptados; una vez vaciada la tabla de flujos o expirado el tiempo de espera de la ventana de vaciado, se cierra la conexión.

## HTTP/3

Al activar la característica `h3`, se puede integrar la capa de transporte QUIC y el protocolo HTTP/3; si no se activa, la compilación no incluye ningún código de HTTP/3 ni QUIC.

`Server::serve_h3` vincula un socket UDP a la misma dirección que el escuchador TCP y gestiona simultáneamente ambos transportes. Las conexiones HTTP/1.1 y HTTP/2 utilizan TCP, mientras que las conexiones QUIC utilizan UDP y se convierten en flujos de solicitudes HTTP/3. Ambos transportes comparten el mismo `Router`, el mismo interruptor de apagado y el mismo conjunto de `Ctx`, `Response`, `StreamBody` y `ChunkTx`: la función de procesamiento lee `Version::Http3` y el resto del comportamiento es idéntico al de HTTP/1.1 y HTTP/2. El retraso de los encabezados de respuesta y el cuerpo de respuesta en streaming conservan la misma barrera de escritura de encabezados y la misma semántica de cancelación.

Al finalizar cualquier bucle, `serve_h3` detiene los demás transportes y devuelve el error que provocó la finalización. Un apagado normal o el vaciado completo de QUIC devuelven `Ok`.

La configuración TLS de QUIC debe incluir `hio_h3::ALPN_H3`. Una vez que el cliente conoce el punto final mediante `Alt-Svc`, se conecta al mismo puerto a través de UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` y `Response::with_alt_svc` añaden `Alt-Svc: h3=":PORT"; ma=86400` a las respuestas HTTP/1.1, HTTP/2 y HTTP/3. Si la respuesta ya incluye un campo `alt-svc`, se conserva su valor original; si el puerto es 0, se ignora. Si un proxy inverso finaliza QUIC, basta con pasar el puerto del propio proxy.

Cuando el cliente envía `STOP_SENDING` a un flujo de respuesta, la corutina de escritura de HTTP/3 se despierta de inmediato. La corutina de escritura descarta el extremo receptor del cuerpo de la respuesta y la siguiente llamada a `ChunkTx::send` desde la capa de negocio devuelve `StreamClosed`, de modo que el generador de RPC en streaming no tiene que esperar a una solicitud que nunca finalizará.

Durante un reinicio en caliente, el punto final QUIC incluye la generación y el número de núcleo en el DCID emitido por el servidor. El programa eBPF `SK_REUSEPORT` reenvía los paquetes de encabezado corto de la generación anterior al socket que posee su clave, mientras que los nuevos paquetes Initial siguen la generación actual. Tras activarse el interruptor de apagado, el punto final antiguo envía un `GOAWAY` con el número del primer flujo rechazado, deniega nuevas solicitudes, continúa atendiendo todos los flujos ya aceptados y se cierra una vez que el punto final se ha vaciado.
