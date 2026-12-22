# hio_h3

Implementació d'HTTP/3 i QPACK basada en la capa de transport [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

El crate implementa les trames, el flux de control i els fluxos de sol·licitud bidireccionals de l'RFC 9114, així com la taula estàtica i la taula dinàmica acotada compartida per totes les sol·licituds dins d'una mateixa connexió, tal com estableix l'RFC 9204 per a QPACK. Cada connexió només ocupa una connexió QUIC; tots els fluxes es mantenen al nucli corresponent, i la ruta de la sol·licitud no conté `Arc`, pèrquies, objectes `dyn` ni futures empaquetats.

## Avaluació del rendiment

Es fa una comparació de cap a cap mitjançant el servidor de doble pila de [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Les proves s'executen localment i els valors mostrats al terminal són resultats reals:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Característiques principals

- Implementa les trames `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` i `MAX_PUSH_ID` de l'RFC 9114.
- La primera trama del flux de control ha de ser `SETTINGS`; es rebutgen els fluxos unidireccionals clau duplicats i es rebutgen les noves sol·licituds segons l'identificador de flux indicat a `GOAWAY`.
- El client mai no declara `MAX_PUSH_ID`; si rep una trama `PUSH_PROMISE` o un flux d'enviament, tanca la connexió amb `H3_ID_ERROR`. Si el servidor rep una trama `PUSH_PROMISE`, la rebutja amb `H3_FRAME_UNEXPECTED`.
- Els tipus de trama desconeguts, els tipus GREASE i els elements de configuració desconeguts s'ignoren de manera segura; els identificadors de trama reservats per a HTTP/2 es rebutgen amb `H3_FRAME_UNEXPECTED`.
- QPACK inclou la taula estàtica, els enteros de prefix, les cadenes Huffman compartides mitjançant [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), els fluxos unidireccionals del codificador i el descodificador, la inserció a la taula dinàmica, la còpia, l'eliminació circular, la confirmació de segments, la cancel·lació de fluxos i l'increment del recompte d'insercions. Els noms i valors de camp llargs que no utilitzen Huffman es refereixen directament al búfer de la trama `HEADERS`, sense copiar-los camp per camp.
- Quan encara no s'ha assolit el recompte d'insercions necessari per als segments de camp, s'espera el flux del codificador de l'altre extrem; tan bon punt arriben les entrades, es descodifiquen immediatament i queden subjectes al límit màxim de fluxos bloquejats declarat.
- L'encoder fa avançar el recomptador d'insercions rebudes segons la confirmació de cada segment i, un cop s'esgota la finestra d'entrades de la taula dinàmica per a aquest recomptador, deixa d'insereir-hi entrades; el Required Insert Count no es llegirà com a valor de rebobinada per part de l'extrem remot.
- Les connexions de servidor i de client proporcionen capçaleres de sol·licitud, cossos de sol·licitud en flux, traillers, respostes en flux i `GOAWAY`.
- El servidor analitza les capçaleres de sol·licitud per separat per a cada flux; les capçaleres lentes no bloquegen els fluxos acceptats posteriorment.
- Quan es descarten cossos de sol·licitud o resposta no llegits del tot, s'envia `STOP_SENDING` a l'altre extrem i es lliuren els recursos del flux i la quota de control de flux de la connexió.
- `read_timeout` només limita l'intercanvi de mà dels fluxos unidireccionals i cada lectura d'un flux de sol·licitud o resposta; els fluxos de control i QPACK ja establerts poden romandre inactius durant molt de temps, de manera que no constitueix un temps d'espera d'inactivitat de la connexió.
- `head_timeout` limita el temps total necessari per llegir una capçalera completa —inclosa l'espera del primer byte— i completar-ne la descodificació dels camps, inclosa l'espera per bloqueig de QPACK. Les capçaleres lentes o bloquejades no mantenen ocupada la tasca de capçaleres durant molt de temps; la lectura del cos continua estant limitada únicament per `read_timeout`.
- Mentre escriu la resposta i espera el següent bloc, es monitoritza simultàniament el `STOP_SENDING` de l'altre extrem; quan es cancel·la el flux, es desperta immediatament el productor perquè finalitzi.
- Les capçaleres de sol·licitud es validen segons l'RFC 9114: els noms de les capçaleres han d'estar en minúscules, els valors no poden començar ni acabar amb SP o HTAB, les capçaleres pseudo han d'anar abans que els camps normals, no n'hi pot haver cap repetida, es prohibeixen els camps de salt a salt i es comprova `content-length`.

## Ús

L'exemple complet i executable es troba a `examples/echo.rs`: inicia un punt final QUIC amb signatura pròpia, processa una sol·licitud i imprimeix la resposta.

Un cop completat l'intercanvi de mà QUIC, el servidor:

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

Client:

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

La configuració TLS de QUIC ha d'incloure `hio_h3::ALPN_H3` a `alpn_protocols`.

## Interfícies

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: els valors de configuració de les trames `SETTINGS` de l'altre extrem.
- `QpackEncoder` i `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` i `static_entry`: la taula dinàmica i les entrades estàtiques de l'RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` i `validate_field`: tipus d'encapçalament descodificats i validació sintàctica dels camps.
- `response_from_field` i `trailer_from_field`: analitzen el segment de capçaleres de resposta i el segment de trailer; cada camp només es passa un cop per l'escaneig gramatical, i `content-length` s'analitza dins del mateix escaneig.
- `Error`, `Result`, `code` i `ALPN_H3`: tipus d'error i constants del protocol.
