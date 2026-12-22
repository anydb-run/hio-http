[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chino simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP genérico de [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP de clientes fiables, CORS, límites de tamaño del cuerpo de solicitud y registro del tiempo de ejecución de la solicitud.

El middleware solo lee los encabezados de la solicitud, el extremo de la conexión y los atributos de la solicitud; no reconoce el enmarcado RPC, las cookies de dispositivo ni los códigos de verificación, por lo que las aplicaciones de servidor convencionales y el núcleo RPC pueden compartir la misma capa.

## Características

- `RealIp` analiza sucesivamente la dirección del cliente a partir de `CF-Connecting-IP`, `X-Real-IP` y el último elemento de `X-Forwarded-For`, y admite `ip:port` y `[ipv6]:port`. Solo lee los encabezados de proxy cuando la confianza se habilita explícitamente; un encabezado de valor único debe aparecer exactamente una vez y analizarse como un valor completo, y si se repite o contiene comas se rechaza. El primer encabezado existente según el orden anterior se analiza de forma exclusiva; si no hay encabezados candidatos o no se puede analizar, se recurre al extremo de la conexión. Cuando se necesite analizar un encabezado por separado, llame a `RealIp::parse_head`.
- `set_real_ip` escribe el `IpAddr` ya analizado en los atributos de la solicitud; `real_ip_of` / `real_ip_of_attr` lo leen y, en caso de no encontrarlo, recurren al extremo de la conexión. `Ip` envuelve la dirección en un valor de solicitud.
- `Cors` responde con `204` a las solicitudes preflight `OPTIONS` que incluyan `Access-Control-Request-Method` y publica los métodos y encabezados permitidos; las solicitudes `OPTIONS` normales siguen su curso hacia el enrutamiento. `Cors::new` permite por defecto cualquier origen y sin credenciales, por lo que la respuesta incluye `*` y ningún campo de credenciales; las credenciales se habilitan explícitamente con `with_credential(true)`, y a partir de entonces la política comodín reflejará el origen de la solicitud en lugar de `*`. Las políticas que dependen del origen de la solicitud siempre envían `Vary: Origin`, incluso si la solicitud no incluye origen. Los `Origin` duplicados se rechazan: no participan en la preflight ni se reflejan. `CorsOrigin` admite cualquier origen, reflejo del origen y listas fijas. Por defecto solo se permiten los encabezados `content-type`; los demás deben agregarse explícitamente mediante `allow_header`.
- `BodyLimit` rechaza con `413` cuando la longitud declarada o el cuerpo de la solicitud ya recibido superan el límite.
- `TraceLog` emite mediante `log` en el objetivo `hio_srv_mw::trace` el método, la ruta, el código de estado final, la dirección del cliente resuelta y el tiempo transcurrido, y adjunta en formato kv estructurado el número de bytes de la respuesta `byte` y el resultado anormal del flujo `outcome`. Para las respuestas no basadas en flujo y almacenadas en búfer, `byte` toma el valor de `Response::body_len` en el momento en que el middleware devuelve la respuesta, antes de la compresión integrada del servidor y de la codificación de `CompressLayer::new` / `with_cfg` en la fase de escritura; si se utiliza la pila personalizada `CompressLayer::with_stack` y se desea incluir la longitud codificada de la respuesta almacenada en búfer, `CompressLayer::with_stack` debe colocarse en una capa interna a `TraceLog`. Para las respuestas basadas en flujo normales y las que difieren la escritura de encabezados, el registro se emite de forma diferida hasta que el flujo termina o se interrumpe; el tiempo transcurrido, el código de estado y `byte` se registran según los bytes efectivamente escritos en línea tras la compresión. El nivel de registro se elige automáticamente según el código de estado y el resultado del flujo: `Info`, `Warn` (4xx o `aborted`) o `Error` (5xx o `io_err`); si el objetivo no tiene activado `Error`, no se mide el tiempo transcurrido.

## Uso

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Los orígenes con credenciales y los encabezados de código de verificación deben autorizarse explícitamente
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Las capas registradas posteriormente se ubican en el exterior; RealIp resuelve primero la dirección para que TraceLog pueda registrar la IP real del cliente
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Estas capas también pueden aplicarse directamente al enrutador de `hio_srv`.

`Ip` se integra en el núcleo RPC mediante un extractor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaz

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementa `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funciones tipadas para escribir y leer; la clave del atributo es una constante interna y solo puede almacenar `IpAddr`.
- `Ip`: `get`, así como el campo de dirección público; implementa `hix::Extract`, de modo que las funciones de negocio lo reciben como `Ext<Ip>`.
- `Cors` y `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
