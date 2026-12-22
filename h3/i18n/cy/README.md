# hio_h3

HTTP/3 a QPACK wedi'u gweithredu ar haen cludo [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Mae'r crate yn gweithredu fframiau, llifau rheoli a llifau cais dwygyfeiriadol RFC 9114, yn ogystal â thabl statig QPACK RFC 9204 a thabl ddeunol cyfyngedig a gyfathreir gan bob cais ar yr un cysylltiad. Mae pob cysylltiad yn cymryd un cysylltiad QUIC yn unig, mae pob llif yn aros ar y craidd sydd ar ei gyfer, ac nid oes `Arc`, clo, eitem `dyn`, na ffyriau wedi'u blasio yn y llwybr cais.

## Arholiad Perfformiad

Cymhariaeth pen i ben drwy gweithredydd stack dwbl [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Wedi'i weithredu ar y peiriant lleol; mae pob gwerth yn y terminal yn fesur union:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Nodweddion Craidd

- Gweithredu fframiau `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ac `MAX_PUSH_ID` RFC 9114.
- Rhaid i'r fraim cyntaf llif rheoli fod yn `SETTINGS`; gwrthod llifau ungyfeiriadol allweddol ddyblyg; ac gwrthod cais newydd yn un â rhif y llif mewn `GOAWAY`.
- Nid yw'r gwsmer byth yn datgelygu `MAX_PUSH_ID`; ar dderbyn `PUSH_PROMISE` neu lif gwyliw, cau'r cysylltiad gyda `H3_ID_ERROR`; mae'r gweinydd wrth dderbyn `PUSH_PROMISE` yn dal i'w wrthod gyda `H3_FRAME_UNEXPECTED`.
- Caew mathau ffram anhysbys, mathau ffram GREASE ac eitemau gosodiad anhysbys yn ddiogel; gwrthod rhifau ffram a gadewyd ar gyfer HTTP/2 gyda `H3_FRAME_UNEXPECTED`.
- Tabl statig QPACK, cyfanrifau rhagosod, llythrennau Huffman a gyfathreir drwy [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), llifau ungyfeiriadol codwr ac dadgwr, mewnosod tabl ddeunol, copi, ateb cylchol, cadarnhau segment, canslo llif a chynydd cyfrif mewnosod. Mae enwau maes hir a gwerthoedd maes sydd heb eu Huffmanio yn cyfeirio'n union at bwffrâu ffram HEADERS, heb eu copi feld-feld.
- Pan nad yw cyfrif mewnosod a ofynnir gan segment maes wedi cyrraedd eto, aros am lif codwr y cyferbyniwr; dadcod yn syth wrth i'r eitem gyrraedd, yn isgeint i ffin uchaf llifau gwaharddal a ddatgelydwyd.
- Mae'r codiwr yn gorgyffwrdd y cyfrif ychwanegiad a dderbynnir yn ôl cadarnhad y darn, ac ar ôl i'r cyfrif hwnn a'r ffenestr eitemau tabl dinamig gael eu defnyddio'n llawn, nid yw'n ychwanegu mwyach at y tabl dinamig; ni fydd y gwrthran yn darllen `Required Insert Count` fel gwerth troelli.
- Mae mathau cysylltiad gweinydd a gwsmer yn darparu pen cais, corff cais straen, trailer, ymateb straen ac `GOAWAY`.
- Mae'r gweinydd yn daddecrifo pen cais yn annibynnol ar gyfer pob llif cais; nid bydd pen cais araf yn gwaharddu llifau a dderystir yn ddiweddarach.
- Pan fo corff cais neu ymateb heb eu darllen i'r diwed yn cael eu gadael, anfonir `STOP_SENDING` at y cyferbyniwr, ac rhyddheir cymariau rheoli llif a chysylltiad.
- Mae `read_timeout` yn cyfyngu dim ond ar lawelwaith llif ungyfeiriadol a darllen unwaith llif cais neu ymateb; gall llifau rheoli a llifau QPACK a sefydlwyd fod yn dawel am gyfnod hir, felly nid yw'n amser terfyn anweithredol cysylltiad.
- Mae `head_timeout` yn cyfyngu cyfanswm amser pen cyfan o'i ddechrau darllen (gan gynnwys aros am y byt cyntaf) hyd at ddadcodiad maes wedi'i gwblhau, gan gynnwys arosiadau gwaharddal QPACK; nid bydd pen araf neu wedi'i gwaharddalu yn meddian y tasg pen am gyfnod hir; mae darllen corff yn parhau i fod yn cael ei gyfyngi dim ond gan `read_timeout`.
- Wrth ysgrifennu ymateb, wrth aros am y darn nesaf, mae'n gwrando ar `STOP_SENDING` y cyferbyniwr; pan gansloir y llif, caiff y cynhyrchwr ei waker yn unllaw i'w adael.
- Gwirio pen cais yn un â RFC 9114: rhaid i enwau pen fod mewn llythyrau bach; ni chaiff gwerthoedd maes ddechrau na orffen gyda SP na HTAB; rhaid i ffug-bennau fod cyn maes safonol; ni ellir ailadrodd ffug-bennau; gwahardd matheg maes hop-i-hop; a gwirio `content-length`.

## Defnyddio

Gweler `examples/echo.rs` ar gyfer enghraifft lawn a all cael ei gweithredu: mae'n lansio pwynt terfyn QUIC â arwyddlun ei hun, yn prosesu un cais ac yn hrintio'r ymateb.

Ar ôl i lawelwaith QUIC y gweinydd orffen:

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

Gwsmer:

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

Rhaid i gonffurddiad TLS QUIC fewnosod `hio_h3::ALPN_H3` yn `alpn_protocols`.

## Rhyngwyneb

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: gosodiadau mewn ffram `SETTINGS` y cyferbyniwr.
- `QpackEncoder` ac `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ac `static_entry`: tabl ddeunol a rhain statig RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` a `validate_field`: mathau pen dadgodedig a dilysu gramadeg y meysydd.
- `response_from_field` a `trailer_from_field`: dadansodd y darn penbannol ymateb a'r darn trailer, gan wneud un sgan gramadegol yn unig ar bob maes; dadansoddir `content-length` yn ystod yr un sgan.
- `Error`, `Result`, `code` a `ALPN_H3`: mathau camgwn ac cysonion protocol.
