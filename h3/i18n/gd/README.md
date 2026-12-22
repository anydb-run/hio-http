# hio_h3

HTTP/3 agus QPACK air an cur an gnìomh stèidhichte air an t-sreath-tar-chuir [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Tha an crate a' cur an gnìomh frèaman, sruthan-smachd agus sruthan iarrtais dà-thaobhach a rèir RFC 9114, a bharrachd air an t-seata statach QPACK RFC 9204 agus an t-seata dhinimigeach le crìoch a cho-roinneas gach iarrtas air an aon cheangal. Chan eil gach ceangal a' gabhail ach aon cheangal QUIC, fuiricheas na sruthan uile air a' chridhe aca, agus chan eil `Arc`, glas, oibseact `dyn` no future air a phasgadh ann an slighe nan iarrtasan.

## Deuchainn coileanaidh

Thèid coimeas ceann-ri-ceann a dhèanamh tro fhrithealaiche dà-sreath [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Ruithte air an inneal seo fhèin, tha na luachan san teirminail uile stèidhichte air tomhasan fìor:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Prìomh fheartan

- Tha e a' cur an gnìomh frèaman `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` agus `MAX_PUSH_ID` a rèir RFC 9114.
- Feumaidh a' chiad fhrèam den t-sruth-smachd a bhith na `SETTINGS`; thèid sruthan aon-taobhach càileachdaichte dùbailte a dhiùltadh, agus thèid iarrtasan ùra a dhiùltadh a rèir àireamh an t-srutha ann an `GOAWAY`.
- Cha dhearbhaich an neach-dèiligidh `MAX_PUSH_ID` riamh; ma gheibh e `PUSH_PROMISE` no ma thèid sruth putaidh a dhùnadh le `H3_ID_ERROR`, thèid an ceangal a dhùnadh. Ma gheibh am frithealaiche `PUSH_PROMISE`, thèid a dhiùltadh fhathast le `H3_FRAME_UNEXPECTED`.
- Thèid seòrsaichean frèaim neo-aithnichte, seòrsaichean frèaim GREASE agus roghainnean `SETTINGS` neo-aithnichte a leigeil seachad gu sàbhailte; thèid àireamhan frèaim a chaidh a ghlèidheadh ann an HTTP/2 a dhiùltadh le `H3_FRAME_UNEXPECTED`.
- Tha QPACK a' toirt a-steach an t-seata statach, slàna-àireamhan ro-làimh, sreathan Huffman a cho-roinnear tro [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), sruthan aon-taobhach airson an neach-èideadh agus an neach-dhì-èideadh, a-steach don t-seata dhinimigeach, lethbhreac, cur às cearcallach, dearbhadh seata-fiachain, cur às do shruthan agus àrdachadh cunntairean a-steach. Airson ainmean fiachan fada agus luachan fiachan nach eil ann an Huffman, thèid iomraidh dhìreach a dhèanamh air bhufair frèam `HEADERS`, gun lethbhreac a dhèanamh airson gach fiachan fa leth.
- Nuair nach eil an àireamh a-steach a dh'fheumas seata-fiachan air a ruighinn fhathast, thèid feitheamh ri sruth neach-èideadh an taobh eile; cho luath 's a ruigeas an earrann, thèid a dhì-èideadh sa bhad, fo chuingealachadh na h-ìre as àirde de shruthan bacadh a chaidh a dhearbhadh.
- Tha an t-encodair a' gluasad air adhart an àireamh earrannan a chaidh a ghabhail le dearbhadh gach segment, agus nuair a bhios an t-uinneag airson earrannan a' chlàir dhinimich ris an àireamh seo air a lìonadh, cha chuirear earrannan ris a' chlàr dhinimich tuilleadh; cha leugh an taobh eile Required Insert Count mar luach air a chur timcheall.
- Tha seòrsaichean ceangail an fhrithealaiche agus an neach-dèiligidh a' toirt taic do cheann-latha iarrtais, corp iarrtais sruthach, trailer, freagairt sruthach agus `GOAWAY`.
- Bidh am frithealaiche a' parsachadh cheann-latha gach iarrtais fa leth; cha chuir ceann-latha slaodach bacadh air na sruthan a ghabhas e ris às dèidh sin.
- Ma thèid corp iarrtais no freagairt nach deach a leughadh gu tur a chaitheamh, thèid `STOP_SENDING` a chur chun an taobh eile, agus thèid an sruth agus an cead smachd-srutha aig an ceangal a leigeil ma sgaoil.
- Tha `read_timeout` a' cuingealachadh dìreach greimleachadh sruth aon-taobhach agus gach leughadh fa leth de shruth iarrtais no freagairt; faodaidh sruthan-smachd agus sruthan QPACK a chaidh a stèidheachadh fuireach sàmhach fad ùine mhòr, agus mar sin chan e ùine-falaichte ceangail a th' ann.
- Tha `head_timeout` a' cuingealachadh an ùine iomlan a bheir e do cheann-latha slàn bho thòiseachadh leughaidh (a' gabhail a-steach feitheamh ris a' chiad bhait) gus na fiachan a bhith air an dì-èideadh, a' gabhail a-steach feitheamh air sgàth bacadh QPACK. Cha ghlèidh ceann-latha slaodach no air a bhacadh an ghnìomh cheann-latha fad ùine mhòr; tha leughadh a' chuirp fhathast fo chuingealachadh `read_timeout` a-mhàin.
- Nuair a tha sgrìobhadh freagairt a' feitheamh ris a' bhloca eile, bidh e cuideachd a' coimhead airson `STOP_SENDING` bhon taobh eile; ma thèid an sruth a chur às, thèid am pròduiseant a dhùsgadh sa bhad gus falbh.
- Thèid ceann-latha iarrtais a dhearbhadh a rèir RFC 9114: feumaidh ainmean ceann-latha a bhith ann an litrichean beaga, chan fhaod luachan fiachan tòiseachadh no crìochnachadh le SP no HTAB, feumaidh pseudo-cheann-latha a bhith ron fhiaclan àbhaisteach, chan fhaod pseudo-cheann-latha ath-aithris, tha fiachan hop-by-hop toirmisgte, agus thèid `content-length` a sgrùdadh.

## Cleachdadh

Chithear eisimpleir iomlan a ghabhas ruith ann an `examples/echo.rs`: tòisichidh e ceann-uidhe QUIC le dearbhadh fhèin, làimhsichidh e aon iarrtas agus clò-bhualaidh e am freagairt.

Às dèidh don fhrithealaiche greimleachadh QUIC a chrìochnachadh:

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

Neach-dèiligidh:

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

Feumaidh socrachadh TLS airson QUIC `hio_h3::ALPN_H3` a liostadh ann an `alpn_protocols`.

## Eadar-aghaidhean

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: na roghainnean ann am frèam `SETTINGS` an taobh eile.
- `QpackEncoder` agus `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` agus `static_entry`: an seata dhinimigeach agus earrannan statach RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` agus `validate_field`: seòrsaichean ceann fo-dhèanta agus dheimhneachadh cinneas raon.
- `response_from_field` agus `trailer_from_field`: mìneachadh seòrsan ceann-riaghailtean an fhreagairt agus seòrsan trailer; chan eil ach aon sgrùdadh gramadaich air gach raon, agus thèid `content-length` a mhìneachadh san aon sgrùdadh sin.
- `Error`, `Result`, `code` agus `ALPN_H3`: seòrsaichean mearachd agus cunbhalan pròtacail.
