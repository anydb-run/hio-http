# hio_h3

HTTP/3 e QPACK implementados sobre a capa de transporte [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

A crate implementa as tramas, o fluxo de control e os fluxos de solicitude bidireccionais do RFC 9114, así como a táboa estática e a táboa dinámica limitada compartida por todas as solicitudes dentro da mesma conexión do RFC 9204 QPACK. Cada conexión ocupa unha única conexión QUIC, todos os fluxos permanecen no núcleo ao que pertencen e a ruta da solicitude non contén `Arc`, bloqueos, obxectos `dyn` nin futures empaquetados.

## Avaliación do rendemento

Realízase unha comparación de extremo a extremo mediante o servidor de dobre pilha [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Execútase localmente e os valores mostrados no terminal son todos medicións reais:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Características principais

- Implementa as tramas `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` e `MAX_PUSH_ID` do RFC 9114.
- A primeira trama do fluxo de control debe ser `SETTINGS`; rexeitanse os fluxos unidireccionais críticos duplicados e rexeítanse as novas solicitudes segundo o identificador de fluxo incluído en `GOAWAY`.
- O cliente nunca declara `MAX_PUSH_ID` e, se recibe un `PUSH_PROMISE` ou un fluxo de envío, pecha a conexión con `H3_ID_ERROR`; o servidor, ao recibir un `PUSH_PROMISE`, rexeita igualmente a operación con `H3_FRAME_UNEXPECTED`.
- Os tipos de trama descoñecidos, os tipos GREASE e os elementos de configuración descoñecidos ignoranse de maneira segura; os identificadores de trama reservados por HTTP/2 rexeítanse con `H3_FRAME_UNEXPECTED`.
- Táboa estática de QPACK, enteiros de prefixo, cadeas Huffman compartidas mediante [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), fluxos unidireccionais do codificador e do descodificador, inserción na táboa dinámica, copia, eliminación circular, confirmación de segmentos, cancelación de fluxos e incremento da contaxe de inserción. Os nomes e valores de campo longos que non usan Huffman refírense directamente ao búfer da trama `HEADERS`, sen copialos campo a campo.
- Cando aínda non se alcanzou a contaxe de inserción necesaria para os segmentos de campo, agárdase o fluxo do codificador do par; en canto cheguen as entradas, descódificanse de inmediato e suxeítanse ao límite declarado de fluxos bloqueados.
- O codificador avanza a contaxe de insercións recibidas conforme se confirman os segmentos; cando se esgota a fiestra de entradas da táboa dinámica asociada a dita contaxe, deixa de inserir na táboa dinámica, e Required Insert Count non será interpretado polo extremo oposto como un valor con desbordamento.
- Os tipos de conexión do servidor e do cliente ofrecen cabeceiras de solicitude, corpo de solicitude en fluxo, trailer, resposta en fluxo e `GOAWAY`.
- O servidor analiza por separado as cabeceiras de cada fluxo de solicitude, de modo que as cabeceiras lentas non bloquean os fluxos aceptados posteriormente.
- Cando se descarta un corpo de solicitude ou de resposta non lido por completo, envíase `STOP_SENDING` ao par e libéranse os límites de control de fluxo do fluxo e da conexión.
- `read_timeout` só limita o intercambio de man dos fluxos unidireccionais e cada lectura dun fluxo de solicitude ou resposta; os fluxos de control e QPACK xa establecidos poden permanecer inactivos durante moito tempo, polo que este non é un tempo de espera de inactividade da conexión.
- `head_timeout` limita a duración total desde que comeza a lectura dunha cabeceira completa —incluída a espera do primeiro byte— ata que se completan as descodificacións dos campos, incluída a espera por bloqueo de QPACK; as cabeceiras lentas ou bloqueadas non ocupan indefinidamente a tarefa de cabeceiras. A lectura do corpo segue limitándose unicamente por `read_timeout`.
- Ao escribir a resposta, mentres se agarda o seguinte bloque, tamén se monitoriza `STOP_SENDING` do par; se se cancela o fluxo, o produtor desperta de inmediato e sae.
- As cabeceiras de solicitude compróbanse segundo o RFC 9114: os nomes das cabeceiras deben estar en minúsculas, os valores dos campos non poden comezar nin rematar con SP ou HTAB, as cabeceiras pseudo deben preceder os campos normais, non poden repetirse, están prohibidos os campos de salto a salto e compróbase `content-length`.

## Uso

O exemplo completo e executábel atópase en `examples/echo.rs`: inicia un punto final QUIC con autassinatura, procesa unha solicitude e imprime a resposta.

Unha vez completado o intercambio de man de QUIC, o servidor:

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

A configuración TLS de QUIC debe incluír `hio_h3::ALPN_H3` en `alpn_protocols`.

## Interfaces

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: configuracións procedentes das tramas `SETTINGS` do par.
- `QpackEncoder` e `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` e `static_entry`: táboa dinámica e entradas estáticas do RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` e `validate_field`: tipos de cabeceira decodificada e validación sintáctica dos campos.
- `response_from_field` e `trailer_from_field`: analizan o cabeceiro de resposta e o segmento trailer; cada campo só se percorre unha vez cun escaneo gramatical, e `content-length` analízase durante ese mesmo escaneo.
- `Error`, `Result`, `code` e `ALPN_H3`: tipos de erro e constantes do protocolo.
