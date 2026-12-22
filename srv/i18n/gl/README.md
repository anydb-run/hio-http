# hio_srv

O servidor HTTP de hio ofrece HTTP/1.1 por defecto e permite activar HTTP/2 e HTTP/3 mediante funcionalidades opcionais.

As cabeceiras de petición resólvense in situ dentro da xanela de lectura; as rutas e os intermediarios combínanse en tempo de compilación en tipos xenéricos; as respostas admiten amortización dunha vez e envío en fluxo. Cada conexión queda no núcleo que a aceptou, e na traxectoria da petición non hai `Arc`, locks, obxectos `dyn` nin futures empaquetados.

## Características principais

- Análise de cabeceiras sen copia: os nomes e valores dos campos son tramos de bytes dentro da xanela de lectura, sen copialos a `String`; o escaneo SIMD, a táboa de tokens RFC 9110 e a decodificación chunked proceden de `hio_http1` e compártese o mesmo núcleo de seguridade co cliente.
- Protección estrita contra o contrabando de peticións: rexeítase a coexistencia de `Content-Length` e `Transfer-Encoding`, lonxitudes duplicadas, obs-fold, caracteres de control, e límitase o tamaño das cabeceiras e o número de campos.
- Admítense corps de petición baleiros, con `Content-Length` e con `Transfer-Encoding: chunked`, todos decodificados uniformemente en `LocalBuf`.
- `H1Conn` pode ler o corpo da solicitude nun `LocalBuf` ou produci-lo por bloques; a ruta `Router` recolle o corpo completo da solicitude antes do despacho, polo que a manexadora sempre recibe o contido íntegro.
- As respostas admiten bufferización dunha soa pasada e envío en fluxo por bloques; a manipulación de envío en fluxo é `ChunkTx`.
- Por defecto actívase a compresión de respostas (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 e HTTP/3 comparten o mesmo sistema de decisión, reutilizan os codificadores por núcleo, engaden automaticamente `Vary: Accept-Encoding`, debilitan os `ETag` fortes e as respostas en fluxo escríbense de inmediato.
- Por defecto descódificanse os corpos de solicitude con `Content-Encoding`, baixo un dobre límite: xanela de 8 MiB e `SrvCfg::max_body_len`; os fallos devolven, respectivamente, `415`, `413` ou `400`.
- `StreamBody::deferred` e `ChunkTx::write_head` permiten a emisión diferida dos cabeceiros da resposta; o `ChunkTx::release_head` síncrono está dispoñible para gardas `Drop`; ambos permiten implementar unha barreira de escrición de cabeceiro nos niveis superiores.
- Cando falla a escritura na conexión, pégase inmediatamente o canal; o envío de `ChunkTx` xera entón un erro, e `ChunkTx::closed` pode pendurar á espera da notificación de peche do extremo de escritura para cancelar a tempo as tarefas ascendentes.
- Rexistrense callbacks de fin de fluxo mediante `StreamBody::on_done` e `Response::on_stream_done`, que reciben o estado final, os bytes escritos e `StreamOutcome` cando o fluxo remata normalmente, o outro extremo o cancela ou se produce un erro de escritura; se se rexistran varios, execútansese en cadea e por orde.
- O servidor rexistra no destino de rexistro `hio_srv::conn` o manexo a nivel de conexión, os tempos de espera esgotados na análise de cabeceiras e os erros de fragmentación do protocolo.
- O `Router` xenérico admite `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` e `layer`.
- Característica opcional `tls`; realiza o aprestamento de servidor con base en `hio_tls`.
- Característica opcional `h2`; fornece un servidor HTTP/2: HPACK, fluxos multiplexados, control de fluxo, análise de `PRIORITY`, `PING`, `RST_STREAM` e `GOAWAY`.
- Característica opcional `h3`; fornece un servidor HTTP/3 con base en `hio_quic`: tramos RFC 9114, QPACK RFC 9204, escoita de dous montos (TCP e UDP) no mesmo porto e descubrimento de `Alt-Svc`. Coa característica desactivada non se compila ningún código HTTP/3 nin QUIC.
- As conexións TLS repartense segundo ALPN; as conexións en claro detectan antes o preface de conexión h2c, e as solicitudes HTTP/1.1 poden pasarse ao analizador HTTP/1.1 sen agardar polo preface.
- As respostas en fluxo de HTTP/2 reutilizan `ChunkTx` e a barreira de cabeceiro diferido, con retroalimentación de control de fluxo; cando a outra parte restablece o fluxo, a banda de negocio interrompease de inmediato.
- Parada elegante mediante a persiana Ctrl+C/SIGTERM proporcionada por `hio_signal::ShutdownFlag` e `watch_ctrl_c`, agardando a que as conexións en proceso finalicen dentro da xanela de drenaxe.

## Uso

O seguinte exemplo corresponde a `examples/hello.rs`.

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

Este crate só ofrece o `Server::on` e o `Server::with_listener` con receptor explícito. O `bind` e o `with_ctrl_c`, que obteñen o tempo de execución actual de forma implícita, fócense no front [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) para evitar unha dependencia inversa do paquete de protocolo sobre o front.

## Interface

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parámetros do endpoint QUIC e da táboa QPACK de `serve_h3`; o límite de conexións e os temporizadores tómanse de forma unificada de `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; instálase mediante `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; capa de estratexia de compresión a nivel de ruta, pode substituír a configuración de compresión dunha subárbore ou montar unha `CodecStack` estática composta por `Codec` personalizados.
- `StreamBody`, `ChunkTx` e callbacks de finalización: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; antes de enviar as cabeceiras diferidas aínda se poden chamar `header`, `set_cookie` e `set_status`; ao rematar o fluxo pásanse a callback `StreamDone` e `StreamOutcome`.
- `Layer` e `Service`: contrato de middleware, envolta o servizo interno por valor.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: límites das cabeceiras e do corpo da solicitude, conexións persistentes, tempo de espera de lectura individual, orzamento total para cabeceiras, xanela de baleirado, `with_max_stream_limit` e `with_compress`; `with_head_timeout` establece o orzamento total de `head_timeout`, que limita respectivamente o manexo TLS, a detección de HTTP/2 en texto plano, o preface posterior ao manexo e o período desde o primeiro byte de cabeceira ata a solicitude completa; unha cabeceira de HTTP/3 tamén queda suxeita ao mesmo orzamento; a espera inactiva de keep-alive nunha conexión xa establecida segue limitada só por `read_timeout`.
## Disposición dos ficheiros

- `src/server.rs`: conexión, escuta, detención elegante e despachado de protocolo de `Server`.
- `src/router.rs`, `src/layer.rs`: enrutamento xenérico, correspondencia de métodos e capas de middleware.
- `src/ctx.rs`, `src/body.rs` e `src/http.rs`: contextos de solicitude, corpos de solicitude e tipos comúns como a versión HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: decisións de compresión, conxunto de codificadores e capa de estratexia a nivel de ruta.
- `src/response.rs` e `src/write.rs`: respostas en búfer, `StreamBody`, `ChunkTx` e a barreira de escritura de cabeceiras.
- `src/h1/`: conexións HTTP/1.1 e vistas de cabeceiras; a gramática de empaquetamento en fotogramas, a división de campos e a descodificación chunked proceden de `hio_http1`, mentres que `scan.rs` só conserva a especialización do lado do servidor.
- `src/h2/`: conexións HTTP/2 e táboas de fluxos; `conn/` divídese en reparto, fotogramas, ciclo de vida, bombeo e estados.
- `src/h3/`: vistas de cabeceiras e corrutinas de escritura para HTTP/3.

## Compresión

A funcionalidade `compress` está activada por defecto. Cada resposta negocia unha codificación entre `zstd`, `br` e `gzip` segundo a preferencia do servidor indicada en `Accept-Encoding`; as respostas máis pequenas ca `min_len`, as xa codificadas, as de rango, os tipos de medio que xa son formatos comprimidos e as marcadas con `no_compress` permanecen en texto plano. Sempre que a resposta entre na negociación de contido (non estea desactivada, a táboa de preferencias non estea baleira, alcance `min_len`, e o estado e o tipo de medio sexan codificables), engádese `Vary: Accept-Encoding` independentemente de que a solicitude declare ou coincida cunha codificación compatible co servidor; para respostas máis pequenas ca `min_len`, tipos de medio non codificables, `no_compress` e `disabled()` non se escribe ese campo. Cando se comprime realmente, os `ETag` fortes debilitanse.

`CompressLayer` só modifica a estratexia dunha subárbore: `CompressCfg::disabled()` desactiva a compresión e deixa de enviar `Vary: Accept-Encoding`, mentres que `min_len`, `pref_li` e os parámetros de codificación substitúen a configuración do servidor. `with_stack` monta unha `CodecStack` personalizada; esa capa negocia a codificación correspondente e codifica ela mesma as respostas en búfer e en fluxo, á vez que debilita os `ETag` fortes e marca a resposta; cando a canle de escritura detecta que xa hai codificación, ómtese e non se comprime unha segunda vez; se o cliente non acepta esa codificación e a resposta permanece en texto plano, segue engadíndose `Vary: Accept-Encoding`. As cabeceiras diferidas poden modificar o estado e as cabeceiras antes de liberarse, polo que as codificacións personalizadas transpásean sen alterar: non se escribe `Content-Encoding`, non se escribe `Vary` nin se debilita `ETag`.

As respostas en búfer cómprímanse integramente; se o resultado comprimido non é máis pequeno, devólvese o contido orixinal. Nas respostas en fluxo, cada vez que chega un bloque, baleírase o canal, escárregase o codificador e escríbese de inmediato; os bloques pequenos non teñen que agardar a que se encha o búfer de bloques interno; nos fluxos con cabeceiras diferidas, cando o extremo emisor pechou por completo, combínanse nun bloque único e escríbese un `Content-Length` exacto.

Os corpos de solicitude con `Content-Encoding` descódificanse antes de entrar en `Ctx::body()`. Permítense como máximo dúas capas, que se descodifican en orde inversa; a xanela declarada non pode superar os 8 MiB e a saída descodificada non pode exceder `SrvCfg::max_body_len`. As codificacións descoñecidas ou con demasiado anidamento devolven `415`, a expansión que supere o límite devolve `413` e os fotogramas danados devolven `400`; en HTTP/1.1, tras un erro pégase a conexión, mentres que en HTTP/2 e HTTP/3 só se reinicia o fluxo actual.

## TLS

Cando se activa a funcionalidade `tls`, pásase `hio_tls::TlsAcceptor` a `Server::with_tls`. Se non se activa, non se inclúe ningunha dependencia de TLS.

## HTTP/2

Actívase a funcionalidade `h2`. A compilación por defecto segue incluíndo só HTTP/1.1 e, se non se activa, non se engade ningunha dependencia.

As conexións TLS repártense segundo ALPN: se se negocia `h2`, establécese unha conexión HTTP/2; se se negocia `http/1.1` ou non se negocia ningún protocolo, establécese unha conexión HTTP/1.1; calquera outro protocolo pecha directamente. O lado do servidor declara a lista de protocolos compatibles mediante constantes integradas:

```rust
// A configuración do servidor rustls enumera os protocolos ALPN compatibles con este servizo.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

As conexións en texto plano detectan o preámbulo de conexión HTTP/2 comparando os bytes un por un e deténdose no primeiro que non coincida. Por iso, as solicitudes HTTP/1.1 curtas entregáronse ao analizador HTTP/1.1 sen agardar por bytes posteriores; os bytes lidos durante a detección retransmítense tal cal a ese analizador.

Cando unha función de procesamento detecta `Version::Http2` nunha solicitude HTTP/2, continúa usando o mesmo conxunto de `Ctx`, `Router`, `Response`, `StreamBody` e `ChunkTx`. As respostas en búfer codifícanse nun fotograma `HEADERS` e en fotogramas `DATA` suxeitos ao control de fluxo; as respostas en fluxo respectan a barreira de atraso das cabeceiras antes de envialas e, a continuación, divídense en bloques segundo o tamaño dos fotogramas do destinatario e as xanelas de envío da conexión e do fluxo. Cando o destinatario envía `RST_STREAM`, o fluxo interrupese de inmediato e a seguinte chamada a `ChunkTx::send` desde a capa de negocio retorna `StreamClosed`. `SrvCfg::with_max_stream_limit` establece o límite máximo de fluxos concurrentes anunciado externamente.

Durante o apagado, as conexións envían un `GOAWAY` que inclúe o número do primeiro fluxo rexeitado, rexeitan novos fluxos e agardan a que rematen os fluxos xa aceptados. Cando se baleira a táboa de fluxos ou expira a xanela de espera, pecha a conexión.

## HTTP/3

Activar a funcionalidade `h3` permite integrar a transmisión QUIC e a pila HTTP/3; se non se activa, a compilación non inclúe ningún código de HTTP/3 nin QUIC.

`Server::serve_h3` vincula un zócalo UDP ao mesmo enderezo que o escoitador TCP e executa simultaneamente ambos os tipos de transmisión. As conexións HTTP/1.1 e HTTP/2 usan TCP, mentres que as conexións QUIC usan UDP e convértense en fluxos de solicitudes HTTP/3. Ambos os tipos de transmisión comparten o mesmo `Router`, o mesmo interruptor de apagado e o mesmo conxunto de `Ctx`, `Response`, `StreamBody` e `ChunkTx`: cando a función de procesamento detecta `Version::Http3`, o comportamento restante é exactamente o mesmo que en HTTP/1.1 e HTTP/2. O atraso das cabeceiras de resposta e os corpos de resposta en fluxo continúan usando a mesma barreira de escritura de cabeceiras e a mesma semántica de cancelación.

Cando remata calquera bucle, `serve_h3` detén as demais transmisións e retorna o erro que provocou a finalización. Un apagado normal ou o baleirado completo de QUIC retornan `Ok`.

A configuración TLS de QUIC debe incluír `hio_h3::ALPN_H3`. Unha vez que o cliente coñece o punto final mediante `Alt-Svc`, establécese unha conexión UDP ao mesmo porto.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` e `Response::with_alt_svc` engaden `Alt-Svc: h3=":PORT"; ma=86400` ás respostas HTTP/1.1, HTTP/2 e HTTP/3. Se a resposta xa inclúe o campo `alt-svc`, consérvase o seu valor; se o porto é 0, ignórase. Se un proxy inverso finaliza QUIC, abonda con pasarlle o propio porto do proxy.

Cando un cliente envía `STOP_SENDING` a un fluxo de resposta, a corrutina de escritura de HTTP/3 actívase de inmediato. Esta descarta o extremo receptor do corpo da resposta, polo que a seguinte chamada a `ChunkTx::send` desde a capa de negocio retorna `StreamClosed`, evitando que o xerador de RPC en fluxo agarde por unha solicitude que nunca rematará.

Durante un reinicio en quente, o punto final QUIC inclúe a xeración e o número de núcleo no DCID enviado polo servidor. O programa eBPF `SK_REUSEPORT` redirixe os paquetes de cabeceira curta da xeración antiga ao zócalo que posúe a súa clave, mentres que os novos paquetes Iniciais seguen a xeración actual. Cando se activa o interruptor de apagado, o punto final antigo envía un `GOAWAY` co número do primeiro fluxo rexeitado, rexeita novas solicitudes e continúa atendendo todos os fluxos xa aceptados; unha vez baleirado, remata.
