# hio_req

Cliente HTTP por hilo de hio.

Unifica URL, pool de conexiones, mensajes HTTP/1.1, multiplexación HTTP/2, HPACK, DNS, TLS y JSON en la misma capa, pero cada componente es independiente: cada conexión pertenece a un solo núcleo, el estado se gestiona con `Rc`, `RefCell` y `Cell`, y las rutas críticas no usan ni locks ni operaciones atómicas.

A nivel superior se escribe `get`, `post` y `.await` como en un cliente habitual, mientras que en la base se reutiliza un pool de conexiones single-core y conexiones multiplexadas; los middlewares se componen con `AsyncFn` de Rust 2024 y toda la cadena se monomorfiza en tiempo de compilación sin generar `Box<dyn ...>`.

## Evaluación de rendimiento

${ ./bench.md }

## Características principales

- Sin locks en un solo núcleo: el pool de conexiones, la tabla de flujos y las ventanas de tráfico se modelan según la propiedad de hilo, sin compartir entre núcleos.
- Reutilización de conexiones: las conexiones inactivas de HTTP/1.1 se recuperan por sitio; cuando una respuesta `keep-alive` se agota, vuelve al pool automáticamente; las conexiones HTTP/2 residen y se reutilizan por sitio.
- Negociación automática de protocolo: TLS ofrece `h2` y `http/1.1` según `AlpnPolicy`; tras el handshake, se elige multiplexación o conexión por mensajes según `alpn_protocol`; en texto plano se puede usar conocimiento previo de HTTP/2 directamente.
- Carga sin copias: `.body_file(file, offset, len)` usa `send_file` en conexiones en texto plano o con descarga en el kernel; con TLS en espacio de usuario retrocede automáticamente a lectura y escritura cifrada, sin eludir nunca la protección de registros.
- Recepción sin copias: `chunk_managed` de HTTP/2 devuelve directamente bloques de marcos en pool; HTTP/1.1 copia desde la ventana de lectura de la conexión y la devuelve de inmediato.
- Middlewares monomórficos: `AsyncFn`, `Next`, `pipe` y `Middleware` forman un pipeline sin cajas; reintentos, timeouts y cabeceras de autenticación se inlinan en tiempo de compilación.
- Protección estricta de mensajes: se rechazan riesgos de request smuggling como `Content-Length` en conflicto, coexistencia de `Transfer-Encoding` y `Content-Length`, obs-fold, etc.
- JSON opcional: `sonic-rs` solo se introduce al habilitar el feature `json`; la compilación por defecto no tiene dependencia de JSON.
- Negociación de contenido predeterminada y descompresión por flujo: cuando el llamador no declara explícitamente `accept-encoding` ni utiliza `Range`/`HEAD`, se envía automáticamente `zstd, br, gzip`; el cuerpo de la respuesta se decodifica de forma incremental en `chunk_managed`, `into_buf` y `json`; `auto_decompress(false)` conserva los bytes comprimidos originales, y un fallo en la descompresión contamina la conexión sin devolverla al pool. La característica `compress` está activada por defecto.

## Uso e interfaz

El siguiente ejemplo corresponde a `examples/req_basic.rs`; arranca un servidor keep-alive sobre un backend simulado determinista y demuestra en secuencia el middleware de reintentos, el middleware de cabeceras de autenticación, `get`/`post` thread-local e `into_buf`.

```rust
//! Demostración de HTTP/1.1 en un backend simulado determinista.
//!
//! El programa arranca primero un servidor keep-alive en el proceso, trunca a propósito la primera respuesta para que el middleware de reintentos tenga trabajo,
//! y luego envía peticiones tanto a través del cliente tipado como de las funciones cómodas thread-local.
//! En todo momento no se toca ningún socket real, por lo que puede ejecutarse al instante en cualquier plataforma.

use std::{
  cell::Cell,
  io::{Error as IoError, ErrorKind, Result as IoResult},
  net::Ipv4Addr,
  rc::Rc,
  time::Duration,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::mid::{RetryCfg, bearer_auth_mid, header_mid, retry_mid};
use hio_req::{ClientBuilder, get, install_default_client, post};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, Clock, DriverCfg};

/// Número máximo de bytes que el servidor de demostración lee en una sola operación.
const READ_CHUNK: usize = 4096;

/// Cuerpo de respuesta que devuelve el servidor una vez que la conexión es normal.
const BODY: &[u8] = b"hello from hio_req";

fn main() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("listener address");
    let first = Rc::new(Cell::new(true));
    let _server = spawn_local(async move {
      loop {
        let Ok((stream, _peer)) = listener.accept().await else {
          return;
        };
        let flag = Rc::clone(&first);
        drop(spawn_local(serve(stream, flag)));
      }
    });

    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .build()
      .expect("client");
    let url = format!("http://127.0.0.1:{}/demo", addr.port());

    // La primera petición se topa con una respuesta truncada; el middleware de reintentos abre otra conexión y tiene éxito.
    let resp = client
      .get(url.clone())
      .send_with(retry_mid(
        RetryCfg::new().with_delay(Duration::from_millis(1)),
      ))
      .await
      .expect("retried request");
    println!("retry status: {}", resp.status());
    let body = resp.into_buf().await.expect("retry body");
    println!("retry body: {}", String::from_utf8_lossy(body.as_slice()));

    // El middleware de cabeceras inyecta un campo en una petición normal.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // La ruta cómoda usa el cliente predeterminado thread-local.
    install_default_client(client);
    let body = get(url.clone())
      .header("x-demo", "convenience")
      .send()
      .await
      .expect("default get")
      .into_buf();
    println!("default get: {}", String::from_utf8_lossy(body.as_slice()));

    let body = post(url)
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("default post")
      .into_buf();
    println!("default post: {}", String::from_utf8_lossy(body.as_slice()));

    // El constructor de middleware es solo un valor normal; esta línea demuestra que se puede construir un valor auxiliar de cabeceras sin retener un cliente.
    let _mid = header_mid("x-example", "value");
  });
}

/// Sigue leyendo más bytes y escribiéndolos en `buf`; devuelve `false` al final de la entrada.
async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// Lee una cabecera de petición y devuelve su longitud.
async fn read_head<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> IoResult<usize> {
  loop {
    if let Some(pos) = buf.windows(4).position(|win| win == b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// Atiende peticiones keep-alive; la primera respuesta se trunca a propósito.
async fn serve<S: AsyncReadRent + AsyncWriteRent>(mut stream: S, first: Rc<Cell<bool>>) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    buf.drain(..head_end);
    if first.replace(false) {
      let _ = stream
        .write_all(LocalBuf::from_static(b"HTTP/1.1 200 OK\r\nContent-Len"))
        .await;
      return;
    }
    let mut out = format!(
      "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Demo: yes\r\n\r\n",
      BODY.len()
    )
    .into_bytes();
    out.extend_from_slice(BODY);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
```

## Control de características

Por defecto no se habilita ninguna dependencia opcional.

- `json`: habilita la codificación y decodificación de `sonic-rs`; añade `.json_body()`, `Response::json()` y `DefaultResponse::json()`.
- `tls`: activa `hio_tls`, `rustls` y `webpki-roots`, y añade HTTPS, certificados raíz de Mozilla integrados, negociación ALPN, `ClientBuilder::with_tls_cfg` y `with_root_cert`.

kTLS no tiene una característica `hio_req` independiente: la determina `hio_tls/ktls` en el grafo de dependencias. `Client::ktls_conn_cnt()` y `user_tls_size()` informan sobre la descarga de conexiones inactivas.

Se abren en las dependencias de `Cargo.toml` según se necesite, por ejemplo habilitar JSON y TLS a la vez: `features = ["json", "tls"]`.

## Cliente

`ClientBuilder::new(driver)` recibe un driver; tras la construcción se obtiene un `Client` clonable. Clonar solo incrementa un recuento de referencias; todos los handles comparten el pool de conexiones, el parser y la configuración TLS.

El reloj de `Client<D, C = SystemClock>` y `ClientBuilder<D, C = SystemClock>` es un parámetro genérico; por defecto se usa el reloj del sistema.

Configuración habitual:

- `with_timeout(Duration)`: plazo predeterminado para toda la petición; `.timeout()` lo puede sobrescribir por petición.
- `with_read_timeout(Duration)`: tiempo de espera de inactividad para una única lectura, por defecto `None`; anula el tiempo de espera del apretón de manos TLS, de los encabezados de respuesta y de la recepción por bloques del cuerpo de la respuesta. Cada vez que se reciben datos, el temporizador se reinicia automáticamente; las conexiones muertas silenciosas de HTTP/2 se cierran y eliminan automáticamente. `.read_timeout()` puede anularlo por solicitud.
- `with_pool_cfg(PoolCfg)`: límite de conexiones inactivas por sitio y global, y tiempo de vida en inactividad.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` o `H2PriorKnowledge`.
- `with_max_redirect(u32)`: 5 por defecto; si se pone en 0, no se siguen redirecciones.
- `with_resolver(Resolver)`: sustituye el analizador DNS por defecto (que por defecto carga la configuración DNS del sistema mediante `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: sustituye el reloj utilizado para las marcas de tiempo de inactividad y cambia el parámetro de reloj del constructor a `C2`; en las pruebas deterministas, se pasa un controlador simulado.
- `with_tls_cfg(ClientConfig)`: utiliza una configuración completa de rustls construida por el llamador (sustituye los certificados raíz integrados); durante la construcción, aun así se anulan `alpn_protocols` y se activa la extracción de claves de tráfico.
- `with_root_cert(der)`: añade un ancla de confianza DER a los certificados raíz de Mozilla integrados (`webpki-roots`).

Por defecto están habilitados los certificados raíz de Mozilla integrados (`webpki-roots`), por lo que se pueden solicitar directamente sitios HTTPS habituales sin configuración adicional. Si se necesitan certificados autofirmados o una CA privada, se puede llamar a `.with_root_cert(der)` para añadir una ancla de confianza, o a `.with_tls_cfg(cfg)` para personalizar por completo la configuración.

```rust
// Acceder a HTTPS público utilizando directamente los certificados raíz integrados; para una CA privada, se puede llamar a .with_root_cert(der) para añadir una ancla de confianza
let client = hio_req::ClientBuilder::new(driver.clone())
  .with_timeout(std::time::Duration::from_secs(30))
  .build()?;

let resp = client
  .post("https://example.com/api")
  .header("accept", "application/json")
  .body_buf(b"payload".as_slice())
  .send()
  .await?;
```

`Client` ofrece `get`, `post`, `put`, `delete`, `head`, `patch`, `options` y `request(method, url)`. Los métodos de `RequestBuilder<'a, D, C>` son encadenables; la URL y los campos toman prestada la entrada del llamador mediante `Cow`:

- `header(name, value)`: añade un campo; el nombre se convierte uniformemente a minúsculas. Tanto el nombre como el valor pueden ser `&str` referenciados; cuando hay como máximo 8 campos, se almacenan de forma integrada.
- `body_buf(impl IoBuf)`: copia el prefijo visible como cuerpo en memoria.
- `body_local(LocalBuf)`: transfiere el cuerpo en memoria directamente, sin copiar.
- `body_file(file, offset, len)`: usa un rango de archivo como cuerpo de la petición.
- `timeout(Duration)`: sobrescribe el plazo de esta petición.
- `read_timeout(Duration)`: anula el tiempo de espera de inactividad para la lectura de esta solicitud.
- `json_body(&T)`: serializa a cuerpo JSON y establece el tipo de contenido.
- `send()`: envía por el pipeline predeterminado.
- `send_with(mid)`: envuelve otra capa de middleware fuera de `Client::execute`.
- `into_request()`: solo resuelve la URL y devuelve `Request`, útil para composición de servicios a medida.

`Response` expone:

- `status()`: devuelve un `StatusCode`, del que se pueden obtener `as_u16()` y `reason()`, y comprobar su categoría con `is_success()` / `is_bodyless()`.
- `header(name)`: busca el primer campo por nombre, insensible a mayúsculas y minúsculas.
- `header_li()`: devuelve un iterador sin asignación que recorre todos los campos en orden de línea.
- `chunk_managed()`: devuelve el siguiente fragmento `LocalBuf`; al final devuelve `None`.
- `into_buf()`: agrupa el cuerpo de la respuesta restante en un `LocalBuf`. Por defecto, el cliente ya posee el cuerpo completo de la respuesta; su `into_buf()` devuelve el búfer de forma síncrona, sin envolverlo en un `Result`.
- `json::<T>()`: decodifica el cuerpo de respuesta restante como JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: obtiene o ajusta dinámicamente el tiempo de espera de inactividad para la recepción posterior del cuerpo de la respuesta.

Los tipos del cuerpo de la solicitud, el método, el código de estado y los pares de encabezados son, respectivamente, `Body`, `Method`, `StatusCode` y `HeaderPair`. `Method` y `StatusCode` provienen de `hio_http_base::vocab` y se comparten con el servidor. Los métodos personalizados se validan mediante `custom_method(name)` según la sintaxis de token de RFC 9110, y devuelven una variante del método y el token original; `method(name)` del constructor sustituye directamente el método.

## Middlewares

Los middlewares se basan en `AsyncFn`: un servicio es cualquier `AsyncFn(Request) -> Result<Response>`, y un middleware es `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` los compone y `Middleware` envuelve el resultado; la cadena completa no tiene despacho dinámico.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Para middlewares que guarden configuración se usa `Mid`: su método `run` toma el servicio interno como parámetro genérico, así que las funciones auxiliares no tienen que nombrar el tipo concreto de servicio y sigue estando totalmente monomórfico.

- `retry_mid(RetryCfg)`: solo reintenta métodos idempotentes; por defecto, se realizan dos reintentos. `RetryCfg` admite `with_max_retry`, `with_delay` y `with_backoff`; la evaluación integrada cubre `UnexpectedEof`, restablecimientos de conexión, conexiones rotas y tiempos de espera. Las solicitudes cuyo cuerpo de respuesta no se pueda reproducir (como archivos abiertos) no se reintentan.
- `timeout_mid(Duration)`: plazo para un solo intento; al excederlo devuelve `ReqError::Timeout`.
- `header_mid(name, value)`: inyecta el campo si falta.
- `bearer_auth_mid(token)`: inyecta `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` conecta un middleware `AsyncFn` original y `Middleware::with_mid` conecta un constructor `Mid`; ambos pueden combinarse en cadena alternando.

## Cliente predeterminado thread-local

`install_default_client(client)` instala un cliente concreto en el hilo actual; `clear_default_client()` lo elimina. Después se pueden llamar funciones libres directamente, sin retener un cliente de forma explícita:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Las funciones libres incluyen `get`, `post`, `put`, `delete`, `head`, `patch`, `options` y `request(method, url)`. Devuelven un `DefaultRequestBuilder` y, tras su envío, proporcionan un `DefaultResponse`. La ranura por defecto se almacena mediante `thread_local! { LazyCell<RefCell<Option<...>>> }` y no realiza asignaciones cuando no se utiliza.

Esta ruta cómoda necesita borrar el tipo concreto de driver, así que cada llamada encierra un future local; el `Client` tipado y todo el pipeline de middlewares mantienen cero cajas. Si no hay un cliente instalado, el envío devuelve `ReqError::NoDefaultClient`.

## Reutilización de conexiones y negociación de protocolo

Las conexiones HTTP/1.1 se almacenan en `ConnPool` por sitio. Cuando el cuerpo de la respuesta se ha vaciado por completo y `keep-alive` está activo, el alquiler se devuelve al grupo mediante `mark_reusable`. Si el encabezado de la solicitud incluye `Connection: close`, la conexión no se devuelve al grupo aunque la respuesta indique una conexión persistente; se descarta anticipadamente. Las conexiones que generen errores de protocolo o agoten el tiempo de espera se cierran directamente. Un temporizador de recuperación de 1 Hz en el ejecutor limpia las conexiones inactivas caducadas. `Client::idle_conn_cnt()` e `idle_site_cnt()` permiten observar el estado del grupo; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` y `driver` son otros puntos de observación.

Las conexiones HTTP/2 se almacenan por sitio en un mapeo de un solo núcleo; cada solicitud sobre la misma conexión posee su propio `H2Stream` independiente. Tras recibir un `GOAWAY`, un fallo de transmisión o el cierre de la conexión, la siguiente búsqueda la elimina y crea una nueva si es necesario; el mapeo tiene un límite por sitio y, al superarlo, expulsa primero las conexiones no disponibles. El número de flujos concurrentes se contabiliza según RFC 9113 §5.1.2: los flujos locales que ya enviaron `END_STREAM` siguen contándose como half-closed y ocupan una cuota del lado opuesto hasta que la dirección de respuesta también finaliza. Las respuestas intermedias `1xx` se descartan y no se incluyen en el límite concurrente; tanto los `1xx` con `END_STREAM` como los que superan los 8 se tratan como errores de flujo y reinician la conexión. El campo `te` solo se reenvía cuando su valor es `trailers`; los demás campos relacionados con la conexión no se propagan. Los `DATA` tardíos en flujos ya cerrados siguen contabilizándose en la ventana de la conexión, y su cuota se devuelve por lotes según la mitad de la ventana, igual que en la ruta de recepción normal, sin ampliar `WINDOW_UPDATE` fotograma a fotograma.

Al seleccionar el protocolo:

- Texto plano con `H2PriorKnowledge`: se divide el `TcpStream` directamente y se envía conocimiento previo de HTTP/2.
- Texto plano con otra estrategia: se usa HTTP/1.1.
- TLS: tras el handshake, se lee ALPN; si se negocia `h2`, se divide el flujo TLS y se entra en HTTP/2. Si `H2PriorKnowledge` no negocia `h2`, se devuelve directamente un error de protocolo; las demás políticas retroceden a HTTP/1.1.

Si el host de la URL es un literal IPv4 o IPv6, se conecta directamente sin consulta DNS; los demás hosts se tratan con Happy Eyeballs v2 del RFC 8305: consultas paralelas AAAA y A, ordenado por familia alternado, se inicia la siguiente conexión cada 250 ms y la primera exitosa gana y se cancelan el resto. El fallo o vacío de una familia no retrasa a la otra.

Las redirecciones admiten hasta 5 saltos por defecto; se soportan 301, 302, 303, 307 y 308. En 303 y en 301/302 para peticiones no idempotentes, se convierte a `GET` y se descarta el cuerpo, eliminando también los campos que describen dicho cuerpo; 307/308 conservan el método y el cuerpo reenviable, y si no es reenviable se devuelve la respuesta tal cual. Las `Location` relativas se combinan según RFC 3986; referencias solo de fragmento como `#fragment` conservan la ruta y cadena de consulta actuales; los saltos entre orígenes eliminan `authorization`, `cookie`, `proxy-authorization` y el campo `host` anterior. Al agotar los saltos se devuelve `ReqError::TooManyRedirect`; si se pone `with_max_redirect` en 0, no se siguen redirecciones y se devuelve la respuesta `3xx` directamente.

## Estructura de archivos

- `src/client/`: cliente, constructor, solicitudes y respuestas, cliente por defecto y distribución de protocolos. Se divide por responsabilidad en `mod.rs` (núcleo del cliente y distribución de protocolos), `builder.rs` (políticas del cliente y configuración TLS), `h2_pool.rs` (tabla de conexiones multiplexadas y limpieza de conexiones inactivas), `request.rs` (modelo de solicitud y constructor), `response.rs` (encabezados de respuesta y cuerpo de respuesta por flujo), `conn.rs` (transmisión y arrendamiento de conexión), `redirect.rs` (repetición de redirecciones) y `default.rs` (cliente por defecto por hilo local).
- `src/mid.rs`: middlewares `AsyncFn`, `Next`, `pipe`, `Middleware` y reintentos, timeout e inyección de cabeceras.
- `src/auth.rs`: parsing de URL y authority de 24 bytes en línea.
- `src/pool/`: pool de conexiones inactivas y ganchos de recuperación, controlados por sitio y por cantidad total; se divide en `mod.rs` (políticas), `inner.rs` (tabla por sitio y montículo LRU), `lease.rs` (manejador del pool y arrendamiento) y `reclaim.rs` (ganchos de recuperación).
- `src/h1/`: vista de encabezados HTTP/1.1, lectura por fragmentos y codificación de solicitudes; se divide en `scan.rs`, `head.rs`, `conn.rs` y `encode.rs`; la gramática general y la ventana de lectura provienen de `hio_http1`, y `scan.rs` solo conserva una envoltura ligera especializada en HTTP/1.1.
- `src/h2/`: multiplexación del cliente HTTP/2, control de flujo bidireccional, máquina de estados de flujos y punto de entrada a la conexión; se divide en `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` y `stream.rs`; el codificador/decodificador de tramas y las constantes provienen de `hio_h2::frame`.
- `src/error.rs`: `ReqError` unificado; los errores de dependencias se reenvían de forma transparente.
- `tests/client.rs`: casos end-to-end de HTTP/1.1, HTTP/2, carga de archivos, redirecciones, JSON, middlewares, cliente predeterminado y TLS.
- `tests/read_timeout.rs`: casos de prueba para tiempo de espera de inactividad en lectura, reinicio de flujos lentos, truncamiento de cuerpos grandes, herencia de redirecciones y expulsión de conexiones zombis de multiplexación HTTP/2.
- `tests/h1.rs`: casos de prueba para el escaneo de mensajes y el análisis de encabezados HTTP/1.1.
- `tests/h2.rs`: casos de regresión de codificación/decodificación HPACK, máquina de estados de marcos, control de flujo, cancelación y reactivación.
- `tests/pool.rs`: casos de prueba para arrendamiento del pool de conexiones, límite por sitio y recuperación.
- `tests/miri_mem.rs`: cancelación, reintento de medio paquete, cancelación de cien flujos, reciclaje a cero y auditoría de densidad con mil conexiones.

## Pruebas

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

La parte simulada de `tests/miri_mem.rs` se ejecuta bajo Tree Borrows y comprobación estricta de origen de Miri; la parte de loopback real crea mil conexiones keep-alive en Linux y macOS, imprime `ktls_cnt`, `user_tls_size`, `rss_delta_kb` y `kb_per_conn`, y verifica que el recuento de descriptores vuelva al punto de partida. En Linux con `ktls` habilitado y el módulo `tls` cargado en el kernel, `ktls_cnt` debe ser 1000 y `user_tls_size` debe ser 0; de lo contrario, retrocede a TLS en espacio de usuario, con un consumo inferior a 2 KB por conexión.

## Detalles de la evaluación de rendimiento

${ ./bench/detail.md }
