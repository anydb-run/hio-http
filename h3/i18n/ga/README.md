# hio_h3

HTTP/3 agus QPACK curtha chun feidhme bunaithe ar an tsraith iompair [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Cumhaíonn an crate frámaí RFC 9114, sruthanna rialaithe agus sruthanna iarratais dhéthreoracha, in éineacht le tábla statach QPACK de chuid RFC 9204 agus tábla dinimiciúil teoranta a roinneann gach iarratas ar an gceangal céanna. Ní ghlacann gach ceangal ach ceangal QUIC amháin; fanann gach sruth ar an gcroí lena bhaineann, agus níl aon `Arc`, aon ghlás, aon réad `dyn` ná aon future bogtha ar bhéal an iarratais.

## Measúnú feidhmíochta

Déantar comparáid cheann le ceann trí fhreastalaí dhá stac [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Rítear ar an ríomhaire áitiúil, agus is tomhaisteanna fíor iad gach uimhir san fhoirgneamh:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Príomhthréithe

- Cumhaíonn sé frámaí `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` agus `MAX_PUSH_ID` de chuid RFC 9114.
- Caithfidh an chéad fhráma ar an sruth rialaithe a bheith ina `SETTINGS`; diúltaítear do shruthanna aon-treoracha rúnda atá arís, agus diúltaítear do iarratais nua de réir uimhir an t-srutha i `GOAWAY`.
- Ní fhógraíonn an cliant `MAX_PUSH_ID` riamh; ar fháil `PUSH_PROMISE` nó sruth seolta, díonann an ceangal le `H3_ID_ERROR`. Ar fháil `PUSH_PROMISE` ag an bhfreastalaí, diúltaítear fós le `H3_FRAME_UNEXPECTED`.
- Seachnaítear go sábháilte cineálacha frámaí anaithnide, cineálacha frámaí GREASE agus eilimintí socraithe anaithnide; diúltaítear d'uimhreacha fráma a choinnítear faoi HTTP/2 le `H3_FRAME_UNEXPECTED`.
- Tábla statach QPACK, slánuimhreacha réamhfhocail, teaghráin Huffman a roinntear trí [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), sruthanna aon-treoracha don chódaitheoir agus don dhíchódaitheoir, ionsáite sa tábla dinimiciúil, cóipeáil, díothú ciorclach, deimhniú codanna, cealú srutha agus méadú ar an gcuntas ionsáite. Tagraíonn ainmneacha réimsí fada agus luachanna réimsí nach bhfuil in Huffman go díreach le buaf fráma `HEADERS` in ionad iad a chóipeáil réimse ar réimse.
- Nuair nach bhfuil an t-áireamh ionsáite atá riachtanach don tseán réimsí fágtha fós, fanar le sruth an chódaitheora ar an taobh eile; a luaithe a thagann iontrálacha isteach, dichódú láithreach, faoi réir na teorann a shoinseáiltear ar shruthanna bacaithe.
- Chuireann an códaitheoir ar aghaidh an t-uimhreacha iontrálacha a ghlacadh nuair a dhéantar gach roinn a deimhniú, agus nuair a bheidh an t-uimhreacha sin, in iúl le fuinneog na n-eintreacha sa chláir dinimiciúil, ídithe, ní chuirfidh sé aon iontrálacha dinimiciúla eile isteach; ní léifidh `Required Insert Count` ag an taobh eile mar luach timthriallta.
- Cuireann cineálacha ceangail an fhreastalaí agus an chliaint ar fáil ceannteidil iarratais, corp iarratais sruthaithe, tráilear, freagraí sruthaithe agus `GOAWAY`.
- Deighiltear ceannteidil gach sruth iarratais ar leith ag an bhfreastalaí; ní chuireann ceannteidil mall bac ar shruthanna a ghlactar ina dhiaidh sin.
- Nuair a chaithtear le corp iarratais nó freagarra nach bhfuil léite go hiomlán, seoltar `STOP_SENDING` chuig an gcéilepháirtí agus scaoiltear an sruth agus an t-airde rialaithe srutha ar an gceangal.
- Ní chuireann `read_timeout` srian ach ar lámhach aon-treorach agus ar léamh aonair ar shruth iarratais nó freagarra; féadfaidh sruthanna rialaithe agus sruthanna QPACK a bhfuil bunaithe acu fanacht ciúin ar feadh ama, mar sin ní hionann é agus srian ama suaimhnis an cheangail.
- Cuireann `head_timeout` srian ar an tréimhse iomlán ó thosú ar cheann teidil iomlán a léamh (lena n-áirítear fanacht ar an gcéad bhaitéar) go deireadh dichódú na réimsí, lena n-áirítear fanacht bhac QPACK; ní choinníonn ceann teidil mall nó bacach an tasc ceann teidil ar feadh tréimhse fhada. Ní bhíonn léamh an choirp faoi réir ach `read_timeout`.
- Agus an freagra á scríobh, féachtar ar `STOP_SENDING` ón gcéilepháirtí ag an am céanna agus an chéad píosa eile á fháil; má chealtar an sruth, cinnítear an t-ardaitheoir láithreach chun imeacht.
- Seiceáiltear ceannteidil an iarratais de réir RFC 9114: caithfidh ainmneacha ceann teidil a bheith i litreacha beaga, ní cheadaítear luachanna réimsí a bhíonn ag tosú nó ag críochnú le SP nó HTAB, caithfidh ceann teidil bhreige a bheith roimh réimsí gnátha, ní cheadaítear ceann teidil bhreige a dhúblú, tá réimsí ó phointe go pointe toirmiscthe, agus déantar `content-length` a sheiceáil.

## Úsáid

Féach ar an sampla iomlán in-imeachta in `examples/echo.rs`: tosóidh sé pointe deiridh QUIC le sainchomhartha féin, déanfaidh sé próiseáil ar iarratas amháin agus priontáilfidh sé an freagra.

Tar éis don fhreastalaí lámhach QUIC a chríochnú:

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

An cliant:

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

Caithfidh socruithe TLS de chuid QUIC `hio_h3::ALPN_H3` a bheith liostaithe in `alpn_protocols`.

## Comhéadan

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: socruithe ó fhráma `SETTINGS` an chéilepháirtí.
- `QpackEncoder` agus `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` agus `static_entry`: an tábla dinimiciúil agus iontrálacha statach de chuid an RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` agus `validate_field`: cineálacha na gceann díchódaíonta agus bailíochtú sintéise na réimsí.
- `response_from_field` agus `trailer_from_field`: parsáil na gceannteidil fhreagartha agus na m-roinní trailer; ní dhéantar ach scanadh gramadaí amháin ar gach réimse, agus déantar `content-length` a pharsáil le linn an scanadh chéanna.
- `Error`, `Result`, `code` agus `ALPN_H3`: cineálacha earráide agus tairisigh phrótacail.
