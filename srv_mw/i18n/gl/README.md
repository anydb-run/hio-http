[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chinés simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

O middleware HTTP xeral de [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP fiable do cliente, CORS, limitación de tamaño do corpo da solicitude e rexistro da duración das solicitudes.

O middleware só le os cabeceiros, o extremo remoto da conexión e os atributos da solicitude; non recoñece a fragmentación RPC, as cookies de dispositivo nin os códigos de verificación, polo que as aplicacións de servidor convencionais e o núcleo RPC poden compartir a mesma capa.

## Características

- `RealIp` analiza sucesivamente a dirección do cliente a partir de `CF-Connecting-IP`, `X-Real-IP` e o último elemento de `X-Forwarded-For`, e admite `ip:port` e `[ipv6]:port`. Só se leen os cabeceiros de proxecto cando a confianza se activa explicitamente; un cabeceiro cun único valor debe aparecer exactamente unha vez e analizarse como un valor completo, e rexeítase se se repite ou contén comas. O primeiro cabeceiro existente segundo a orde anterior monopoliza o análisis; se non hai cabeceiros candidatos ou ningún deles se pode analizar, recorre ao extremo remoto da conexión. Cando se precise analizar un cabeceiro por separado, chámase a `RealIp::parse_head`.
- `set_real_ip` escribe o `IpAddr` xa analizado nos atributos da solicitude; `real_ip_of` / `real_ip_of_attr` léeno e, en caso de non atopalo, recorre ao extremo remoto. `Ip` envuelve a dirección nun valor de solicitude.
- `Cors` responde con `204` ás solicitudes previas `OPTIONS` que inclúan `Access-Control-Request-Method` e anuncia os métodos e cabeceiros permitidos; as solicitudes `OPTIONS` normais continúan normalmente cara ao enrutamento. `Cors::new` permite por defecto calquera orixe e sen credenciais, polo que a resposta inclúe `*` e ningún campo de credenciais; as credenciais actívanse explicitamente con `with_credential(true)`, e a partir de entón a política comodín reflicte a orixe da solicitude en lugar de `*`. As políticas que dependen da orixe da solicitude sempre envían `Vary: Origin`, mesmo cando a solicitude non inclúe orixe. Os valores duplicados de `Origin` rexeítanse: non participan na comprobación previa nin se reflicten. `CorsOrigin` admite calquera orixe, a reflexión da orixe e listas fixas. Por defecto, só se permiten os cabeceiros `content-type`; os demais engádense explicitamente con `allow_header`.
- `BodyLimit` rexeita a solicitude con `413` cando a lonxitude declarada ou o corpo xa recibido superan o límite.
- `TraceLog` emite pola meta `hio_srv_mw::trace` mediante `log` o método, a ruta, o código de estado final, a dirección do cliente resolvida e a duración, e inclúe en formato estruturado kv o número de bytes da resposta `byte` e o resultado anormal da corrente `outcome`. Para respostas non en corrente con buffer, `byte` tóma de `Response::body_len` cando o middleware devolve, antes da compresión integrada no servidor e da codificación na fase de escritura de `CompressLayer::new` / `with_cfg`; se se usa unha pila personalizada `CompressLayer::with_stack` e desexa incluír a lonxitude das respostas con buffer despois da codificación, debe colocarse `CompressLayer::with_stack` no interior de `TraceLog`. Para correntes ordinarias e respostas con escritura diferida de cabeceiras, o rexistro adíase ata que a corrente remata ou se interrumpe, e a duración, o código de estado e `byte` regristranse todos segundo os bytes reais emitidos na liña despois da compresión; o nivel do rexistro elíxese automaticamente segundo o código de estado e o resultado da corrente: `Info`, `Warn` (4xx ou `aborted`) ou `Error` (5xx ou `io_err`), e se a meta non ten `Error` activo, non se mide a duración.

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
      // As orixes con credenciais e os cabeceiros de códigos de verificación deben autorizarse explicitamente
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // As capas rexistradas despois quedan na capa externa; RealIp resolve a dirección primeiro para que TraceLog poida rexistrar o IP real do cliente
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Estas capas tamén se poden conectar directamente ao enrutador de `hio_srv`.

`Ip` intégrase no núcleo RPC mediante un extractor:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfazs

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementa `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funcións tipadas para escribir e ler; a clave do atributo é unha constante interna e só se pode almacenar nela un `IpAddr`.
- `Ip`: `get`, así como os campos de dirección públicos; implementa `hix::Extract`, e as funcións de negocio reciben mediante `Ext<Ip>`.
- `Cors` e `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
