# hio_req

Cliente HTTP local ao fío de hio.

Coloca URL, pools de conexións, mensaxes HTTP/1.1, multiplexación HTTP/2, HPACK, DNS, TLS e JSON na mesma capa, pero cada compoente é independente entre si: cada conexión só pertence a un núcleo, o estado xérase con `Rc`, `RefCell` e `Cell`, e nas rutas quentes non hai bloqueo nin operacións atómicas.

A capa superior permite escribir `get`, `post` e `.await` como noutros clientes; a capa inferior reutiliza pools de conexións dun só núcleo e conexións multiplexadas; os intermedios combínanse con `AsyncFn` de Rust 2024, e a cadea enteira instancíase en tempo de compilación sen xerar `Box<dyn ...>`.

## Avaliación de rendemento

${ ./bench.md }

## Características principais

- Un só núcleo sen bloqueo: pools de conexións, táboas de fluxos e ventás de fluxo módelanse segundo a propiedade do fío, sen compartirse entre núcleos.
- Reutilización de conexións: as conexións HTTP/1.1 inactivas recuperanse por sitio e as respostas con `keep-alive` volven automaticamente ao pool unha vez esgotadas; as conexións HTTP/2 permáñen por sitio e reutilízanse.
- Negociación automática de protocolo: TLS ofrece `h2` e `http/1.1` segundo `AlpnPolicy`; despois do poñamento en marcha escóllese entre multiplexación ou conexión de mensaxe conforme `alpn_protocol`; en texto plano pódese usar coñecemento previo de HTTP/2 directamente.
- Carga sen copia: `.body_file(file, offset, len)` usa `send_file` en conexións de texto plano ou descargadas no núcleo; en TLS en espazo de usuario rétrocede automaticamente a lectura e escritura cifradas, sen nunca eludir a protección de rexistros.
- Recepción sen copia: `chunk_managed` de HTTP/2 devolve directamente bloques de fotogramas do pool; HTTP/1.1 copia unha vez da ventá de lectura da conexión e logo restitúe a ventá inmediatamente.
- Intermedios instanciados: `AsyncFn`, `Next`, `pipe` e `Middleware` forman un canle sen empaquetado; reintento, temporizacións e cabecillas de autenticación inlínanse en tempo de compilación.
- Protección estrita de mensaxes: riscos de contrabando de peticións como `Content-Length` en conflito, `Transfer-Encoding` xunto con `Content-Length`, obs-fold etc. rexeitanse.
- JSON opcional: `sonic-rs` só se introduce cando se activa a característica `json`; a compilación por defecto non ten dependencias de JSON.
- Negociación predeterminada de contido e descompresión en fluxo: cando o chamador non declara explicitamente `accept-encoding` nin emprega `Range`/`HEAD`, envíase automaticamente `zstd, br, gzip`; o corpo da resposta descódese de forma incremental en `chunk_managed`, `into_buf` e `json`; `auto_decompress(false)` conserva os bytes comprimidos orixinais, e un fallo na descompresión contamina a conexión sen devolvela ao grupo. A funcionalidade `compress` está activada por defecto.

## Uso e interfaces

O exemplo seguinte corresponde a `examples/req_basic.rs`; arranca un servidor con manteñemento en vida sobre un backend simulado determinista e demostra sucesivamente o intermedio de reintento, o intermedio de cabecilla de autenticación, `get`/`post` local de fío e `into_buf`.

```rust
//! Demostración HTTP/1.1 que se executa nun backend simulado determinista.
//!
//! O programa arranca primeiro un servidor con manteñemento en vida dentro do proceso, corta deliberadamente a primeira resposta para que o intermedio de reintento teña traballo,
//! e logo envía peticións tanto a través do cliente tipado coma das funcións cómodas locais de fío.
//! Non toca ningún socket real en ningún momento, polo que pode completarse inmediatamente en calquera plataforma.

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

/// Número máximo de bytes que o servidor de demostración le nunha só vez.
const READ_CHUNK: usize = 4096;

/// Corpo da resposta que devolve o servidor unha vez establecida a conexión.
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

    // A primeira petición atopa unha resposta cortada; o intermedio de reintento abre outra conexión e consegue o éxito.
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

    // O intermedio de cabecilla inxecta un campo nunha petición ordinaria.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // A ruta cómoda usa o cliente local de fío por defecto.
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

    // O construtor do intermedio é un valor ordinario; esta liña só demostra que se pode construír un valor axudante de cabecilla sen ter o cliente.
    let _mid = header_mid("x-example", "value");
  });
}

/// Continua a lectura de máis bytes e escríbeos en `buf`; devolve `false` ao rematar a entrada.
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

/// Lẽ unha cabecilla de petición e devolve a súa lonxitude.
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

/// Atende peticións con manteñemento en vida; a primeira resposta está deliberadamente cortada.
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

Por defecto non se activa ningunha dependencia opcional.

- `json`: activa a codificación/descodificación con `sonic-rs`, engade `.json_body()`, `Response::json()` e `DefaultResponse::json()`.
- `tls`: activa `hio_tls`, `rustls` e `webpki-roots`; engade HTTPS, certificados raíz de Mozilla integrados, negociación ALPN, `ClientBuilder::with_tls_cfg` e `with_root_cert`.

kTLS non ten unha característica `hio_req` independente: determínase por `hio_tls/ktls` no grafo de dependencias. `Client::ktls_conn_cnt()` e `user_tls_size()` informan sobre o estado de descarga das connexións ociosas.

Actívanse baixo demanda nas dependencias de `Cargo.toml`, por exemplo activando JSON e TLS á vez: `features = ["json", "tls"]`.

## Cliente

`ClientBuilder::new(driver)` recibe un conductor; tras a construción obtense un `Client` clonable. O clonado só incrementa unha vez a conta de referencia; todas as asas comparten o pool de conexións, o analista e a configuración TLS.

O relóx en `Client<D, C = SystemClock>` e `ClientBuilder<D, C = SystemClock>` é un parámetro xenérico; por predeterminación úsase o relóx do sistema.

Configuracións habituais:

- `with_timeout(Duration)`: prazo por defecto para a petición enteira; `.timeout()` pode superalo por petición.
- `with_read_timeout(Duration)`: tempo de espera en repouso para unha soa lectura; por predeterminación, `None`; cubre o manazo TLS, as cabeceiras da resposta e a recepción en blocs do corpo; réstase automaticamente cada vez que se recibe datos; as ligazóns mórtidas silenciosas en HTTP/2 péchanse e expúlsanse automaticamente; `.read_timeout()` permíte sobrescribir por petición.
- `with_pool_cfg(PoolCfg)`: tope de conexións inactivas por sitio e global, tempo de vida en inactividade.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ou `H2PriorKnowledge`.
- `with_max_redirect(u32)`: por defecto 5; se se pon a 0 non se seguen os rediriximentos.
- `with_resolver(Resolver)`: substitúe o analizador DNS predeterminado (por predeterminación, a configuración DNS do sistema cárgase mediante `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: substitúe o relóx usado para as marcas de tempo en repouso e cambia o parámetro de relóx do construtor a `C2`; en test deterministas, pásase un condutor simulado.
- `with_tls_cfg(ClientConfig)`: usa a configuración completa de rustls construída polo chamador (substitúe os certificados raíz integrados); na construción aínda se sobrescriben `alpn_protocols` e actívase a extracción de chaves de tráfico.
- `with_root_cert(der)`: engade unha áncla de confianza DER sobre os certificados raíz de Mozilla integrados (`webpki-roots`).

Por predeterminación actívanse os certificados raíz de Mozilla integrados (`webpki-roots`), polo que as peticións directas a sitios HTTPS comúns non precisan configuración adicional; se se precisan CAs autosignadas ou privadas, pode chamarse a `.with_root_cert(der)` para engadir unha áncla de confianza, ou a `.with_tls_cfg(cfg)` para personalizar a configuración por completo.

```rust
// Accede a HTTPS público directamente usando os certificados raíz integrados; para CAs privadas, pode chamarse a .with_root_cert(der) para engadir unha áncla de confianza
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

`Client` ofrece `get`, `post`, `put`, `delete`, `head`, `patch`, `options` e `request(method, url)`. Os métodos de `RequestBuilder<'a, D, C>` son todos encadeados; a URL e os campos usan `Cow` para tomar por referencia a entrada do chamador:

- `header(name, value)`: engade un campo; o nome convértese sempre a minúsculas; nome e valor poden tomarse por referencia como `&str`; cando os campos non superan 8, guárdanse en liña.
- `body_buf(impl IoBuf)`: copia o prefixo visible como corpo en memoria.
- `body_local(LocalBuf)`: entrega directamente o corpo en memoria sen copia.
- `body_file(file, offset, len)`: usa un tramo de ficheiro como corpo da petición.
- `timeout(Duration)`: sobreescribe o prazo desta petición.
- `read_timeout(Duration)`: sobrescribe o tempo de espera en repouso da lectura para esta petición.
- `json_body(&T)`: serializa en corpo JSON e establece o tipo de contido.
- `send()`: envía polo canle por defecto.
- `send_with(mid)`: engade outra capa de intermedio fóra de `Client::execute`.
- `into_request()`: só analiza a URL e devolve `Request`, para facer combinacións de servizo persoais.

`Response` expón:

- `status()`: `StatusCode`; pode lerse con `as_u16()` e `reason()`, e usar `is_success()` / `is_bodyless()` para determinar a categoría.
- `header(name)`: busca o primeiro campo polo nome, sen distinción entre maiúsculas e minúsculas.
- `header_li()`: devolve un iterador sen asignacións que percorre todos os campos en orde de liña.
- `chunk_managed()`: devolve o seguinte fragmento de `LocalBuf`; ao rematar devolve `None`.
- `into_buf()`: agrupa o corpo da resposta restante nun `LocalBuf`. A resposta do cliente predeterminado xa contén o corpo completo, polo que o seu `into_buf()` devolve o buffer de forma síncrona, sen envolver en `Result`.
- `json::<T>()`: descodifica o corpo restante da resposta como JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: le ou axusta dinamicamente o tempo de espera en repouso para a recepción do corpo da resposta subsecuente.

O corpo da petición, o método e o tipo de código de estado son respectivamente `Body`, `Method`, `StatusCode` e `HeaderPair`; `Method` e `StatusCode` proven de `hio_http_base::vocab` e compártese unha copia co servidor. O método de extensión usa `custom_method(name)` para validar segundo a sintaxe de tokens do RFC 9110, devolvendo a variante de método e o token orixinal; o `method(name)` do construtor substitúe o método directamente.

## Intermedios

Os intermedios baseanse en `AsyncFn`: o servizo é calquera `AsyncFn(Request) -> Result<Response>`, o intermedio é `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` combína ambos, `Middleware` segue engadindo unha capa ao resultado combinado, e a cadea enteira non ten despacho dinámico.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Os intermedios que deben gardar configuración implántanse con `Mid`: o seu método `run` toma o servizo interno como parámetro xenérico, polo que as funcións axudantes non necesitan nomear o tipo concreto do servizo e segue todo completamente instanciado.

- `retry_mid(RetryCfg)`: só reintenta con métodos idempotentes; por predeterminación reintentan dúas veces. `RetryCfg` admite `with_max_retry`, `with_delay` e `with_backoff`; a detección integrada cubre `UnexpectedEof`, reset de connexión, tubo roto e tempo esgotado. As peticións cuxo corpo non se pode reinxectar (como un ficheiro aberto) non se reintentan.
- `timeout_mid(Duration)`: prazo para un intento; ao superalo devolve `ReqError::Timeout`.
- `header_mid(name, value)`: inxecta o campo cando falta.
- `bearer_auth_mid(token)`: inxecta `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` conecta intermedios `AsyncFn` crús, `Middleware::with_mid` conecta construtores de `Mid`; poden combinarse de xeito encadeado e intercalado.

## Cliente local de fío por defecto

`install_default_client(client)` instala un cliente concreto no fío actual; `clear_default_client()` o elimina. Despois pódense chamar directamente as funcións libres sen ter que ter o cliente explicitamente:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

As funcións libres inclúen `get`, `post`, `put`, `delete`, `head`, `patch`, `options` e `request(method, url)`; devolven `DefaultRequestBuilder` e, despois de enviar, obtense `DefaultResponse`. A ranura predeterminada gárdate con `thread_local! { LazyCell<RefCell<Option<...>>> }`, sen asignación cando non se usa.

Esta ruta cómoda precisa borrar o tipo concreto do conductor, polo que cada chamada empaqueta un futuro local; o `Client` tipado e o canle de intermedios completo manteñen cero empaquetado. Se non se instalou ningún cliente, o envío devolve `ReqError::NoDefaultClient`.

## Reutilización de conexións e negociación de protocolo

As connexións HTTP/1.1 gardanse por sitio nun `ConnPool`. Cando o corpo da resposta esgótase por completo e `keep-alive` é válido, o arrendamento devólvese á piscina con `mark_reusable`; cando a cabeceira da petición leva `Connection: close`, non se devolve á piscina nin sequera se a resposta declara connexión persistente; as connexións descartadas anticipadamente, con erro de protocolo ou co tempo esgotado, péchanse directamente. Os ganchos de recuperación de 1 Hz no executor limpan as connexións ociosas expiradas; `Client::idle_conn_cnt()` e `idle_site_cnt()` permiten observar o estado da piscina; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` e `driver` son as demais portas de observación.

As conexións HTTP/2 gardanse por sitio nun mapeo mononúcleo, e cada solicitude sobre a mesma conexión posúe o seu propio `H2Stream` independente. Cando a conexión recibe un `GOAWAY`, falla a transmisión ou se pecha, a seguinte busca elimínaa e crea unha nova se é necesario; o mapeo ten un límite por sitio e, ao superalo, elimínanse primeiro as conexións indispoñibles. O número de flúos concurrentes contabiliza os flúos rexistrados segundo RFC 9113 §5.1.2: os flúos locais nos que xa se enviou `END_STREAM` seguen contándose como half-closed e ocupan prazas no extremo oposto ata que a resposta tamén remata. As respostas intermedias `1xx` descártanse e non se contan no límite de concorrencia; tanto os `1xx` con `END_STREAM` como os que superen 8 provocan un reinicio por erro de fluxo; `te` só se retransmite cando o seu valor é `trailers`, mentres que os demais campos relacionados coa conexión non se envían. Os `DATA` atrasados sobre un fluxo xa pechado seguen contabilizándose na xanela da conexión, e a súa contía devólvese en lotes segundo a metade da xanela, igual que na ruta de recepción normal, sen amplificar `WINDOW_UPDATE` fotograma a fotograma.

Ao escoller o protocolo:

- Texto plano con `H2PriorKnowledge`: divídese `TcpStream` directamente e envíase coñecemento previo de HTTP/2.
- Texto plano con outra política: úsase HTTP/1.1.
- TLS: despois do aperto de mans, léese ALPN; se se negocia `h2`, divídese o fluxo TLS para entrar en HTTP/2; se `H2PriorKnowledge` non negocia `h2`, devólvese directamente un erro de protocolo; as demais estratexias retroceden a HTTP/1.1.

Se o anfitrión da URL é un literal IPv4 ou IPv6, conéctase directamente sen consultar DNS; os demais anfitrións trátanse segundo Happy Eyeballs v2 do RFC 8305: consultas AAAA e A en paralelo, orde intercalada por familia, cada 250 milisegundos iníciase a seguinte conexión, o primeiro que logre éxito gánao e cancélase o resto de intentos. Un fallo ou baleiro nunha familia non frena á outra.

Os rediriximentos seguen por defecto un máximo de 5 saltos, admitidos 301, 302, 303, 307, 308. En 303 e 301/302 as peticións non idempotentes convértese en `GET` e o corpo descártase, eliminando tamén os campos que o describían; en 307/308 consérvase o método e o corpo reexibíbel, se non é posible reexibir devólvese a resposta sen modificación. Os `Location` relativos combínanse segundo RFC 3986; citas só de fragmento tipo `#fragment` conservan o camiño actual e a cadea de consulta; os saltos entre orixes eliminan `authorization`, `cookie`, `proxy-authorization` e o antigo `host`. Agotado o número de saltos devólvese `ReqError::TooManyRedirect`; con `with_max_redirect` a 0 non se segue e devólvese directamente a resposta `3xx`.

## Estrutura dos ficheiros

- `src/client/`: cliente, construtor, solicitudes e respostas, cliente por defecto e despache de protocolos. Divídese por responsabilidade en `mod.rs` (núcleo do cliente e despache de protocolos), `builder.rs` (políticas do cliente e configuración TLS), `h2_pool.rs` (táboa de conexións multiplexadas e limpeza de conexións ociosas), `request.rs` (modelo de solicitude e construtor), `response.rs` (cabeceiras de resposta e corpo de resposta por fluxo), `conn.rs` (transmisión e arrendamento de conexións), `redirect.rs` (repetición de redireccións) e `default.rs` (cliente por defecto local por fío).
- `src/mid.rs`: intermedios `AsyncFn`, `Next`, `pipe`, `Middleware` e reintento, temporización e inxección de cabecillas.
- `src/auth.rs`: análise de URL e autoridade enliñada de 24 bytes.
- `src/pool/`: conxunto de conexións ociosas con control por sitio e por tamaño total, e ganchos de recuperación; divídese en `mod.rs` (políticas), `inner.rs` (táboa por sitios e montón LRU), `lease.rs` (manillar do conxunto e arrendamentos) e `reclaim.rs` (ganchos de recuperación).
- `src/h1/`: vista das cabeceiras HTTP/1.1, lectura por fragmentos e codificación de solicitudes; divídese en `scan.rs`, `head.rs`, `conn.rs` e `encode.rs`; a gramática xeral e a xanela de lectura proceden de `hio_http1`, e `scan.rs` só conserva unha envoltura lixeira especializada para HTTP/1.1.
- `src/h2/`: multiplexeo do cliente HTTP/2, control de fluxo bidireccional, máquina de estados dos fluxos e punto de entrada da conexión; divídese en `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` e `stream.rs`; a codificación e decodificación de fotogramas e as constantes proceden de `hio_h2::frame`.
- `src/error.rs`: `ReqError` unificado, erros de dependencias reenviados de forma transparente.
- `tests/client.rs`: casos de extremo a extremo de HTTP/1.1, HTTP/2, carga de ficheiros, rediriximentos, JSON, intermedios, cliente por defecto e TLS.
- `tests/read_timeout.rs`: casos de proba do tempo de espera de lectura ociosa, reinicio de fluxos lentos, truncamento de corpos grandes, herdanza de redireccións e expulsión de conexións zombis do multiplexeo HTTP/2.
- `tests/h1.rs`: casos de proba do escaneo de mensaxes e da análise de cabeceiras HTTP/1.1.
- `tests/h2.rs`: casos de regresión de codificación/descodificación HPACK, máquina de estados de fotogramas, control de fluxo, cancelamento e espertar.
- `tests/pool.rs`: casos de proba do arrendamento do conxunto de conexións, do límite por sitios e da recuperación.
- `tests/miri_mem.rs`: cancelamento, reintento de medio paquete, cancelamento de cen fluxos, recollida a cero e auditoría de densidade de mil conexións.

## Probas

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

A parte simulada de `tests/miri_mem.rs` execútase baixo Tree Borrows e verificación estrita de orixe de Miri; a parte de bucle real crea mil conexións con manteñemento en vida en Linux e macOS, imprime `ktls_cnt`, `user_tls_size`, `rss_delta_kb` e `kb_per_conn`, e valida que a cantidade de descritores volva ao punto de partida. En Linux con `ktls` activado e co módulo `tls` cargado no núcleo, `ktls_cnt` debe ser 1000 e `user_tls_size` debe ser 0; en caso contrario rétrocede a TLS en espazo de usuario, con ocupación inferior a 2 KB por conexión.

## Detalles da avaliación de rendemento

${ ./bench/detail.md }
