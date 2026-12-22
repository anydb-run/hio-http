# hio_h3

HTTP/3 na QPACK zilizotekelezwa kwa kutumia tabaka la uhamishaji la [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate hii inatekeleza fremu, mitiririko ya udhibiti na mitiririko ya maombi ya pande mbili ya RFC 9114, pamoja na jedwali tuli na jedwali dinamik yenye kikomo linaloshirikiwa na maombi yote katika muunganisho mmoja wa RFC 9204 QPACK. Kila muunganisho hutumia muunganisho mmoja tu wa QUIC, na mitiririko yote hubaki kwenye kiini chake; katika njia ya ombi hakuna `Arc`, kufuli, vitu vya `dyn` wala future zilizopakizwa.

## Tathmini ya utendaji

Kulinganisha mwisho-kwa-mwisho kwa kutumia seva ya safu mbili ya [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Majaribio yamefanywa kwenye kompyuta ya ndani, na thamani zote zilizoonyeshwa kwenye terminal ni za kipimo halisi:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Sifa kuu

- Inatekeleza fremu za `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` na `MAX_PUSH_ID` za RFC 9114.
- Fremu ya kwanza ya mtiririko wa udhibiti lazima iwe `SETTINGS`; mitiririko muhimu ya upande mmoja inayorudiwa hupuuzwa, na maombi mapya hupuuzwa kulingana na nambari ya mtiririko iliyomo katika `GOAWAY`.
- Kiembeba kamwe hakitangazi `MAX_PUSH_ID`; ikiwa kinapokea `PUSH_PROMISE` au mtiririko wa usafirishaji, hufunga muunganisho kwa `H3_ID_ERROR`; ikiwa seva inapokea `PUSH_PROMISE`, bado hukataa kwa `H3_FRAME_UNEXPECTED`.
- Aina zisizojulikana za fremu, aina za fremu za GREASE na vipengele visivyojulikana vya mipangilio hupuuzwa kwa usalama; nambari za fremu zilizohifadhiwa kwa ajili ya HTTP/2 hukataliwa kwa `H3_FRAME_UNEXPECTED`.
- QPACK inatekeleza jedwali tuli, nambari kamili za kiambishi, mifuatano ya Huffman inayoshirikiwa kupitia [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), mtiririko wa upande mmoja wa kifaa cha uwekaji na kifaa cha utatuzi, kuingiza kwenye jedwali dinamik, kunakili, kuondoa kwa mzunguko, kuthibitisha vipande, kufuta mtiririko na kuongeza idadi ya vuingizio. Majina marefu ya viambishi na thamani za viambishi zisizotumia Huffman hurejelewa moja kwa moja kwenye kumbukumbu ya fremu ya HEADERS, badala ya kunakili kila kiambishi kimoja kimoja.
- Ikiwa idadi ya vuingizio inayohitajika kwa vipande vya viambishi bado haijafikiwa, mtiririko wa kifaa cha uwekaji wa upande mwingine unasubiriwa; mara tu vipengele vinapofika, vinatatuliwa papo hapo, na huzuiwa na kikomo kilichotangazwa cha mitiririko iliyozuia.
- Kikodi huendeleza idadi ya vichujio vilivyopokelewa kwa uthibitisho wa sehemu; baada ya idadi hiyo pamoja na dirisha la vinyegezo vya jedwali la dinamikia kugwa, hakiwezi tena kuweka vinyegezo katika jedwali la dinamikia, na Required Insert Count haitasomwa na upande mwingine kama thamani ya mzunguko.
- Aina za muunganisho za seva na kiembeba hutoa vichwa vya ombi, mwili wa ombi unaoletwa kwa mtiririko, trailer, mwili wa jibu unaoletwa kwa mtiririko na `GOAWAY`.
- Seva huchanganua vichwa vya ombi kwa kila mtiririko wa ombi kando; vichwa vya ombi vinavyochukua muda haviizuizi mitiririko inayokubaliwa baadaye.
- Ikiwa mwili wa ombi au jibu ambao haujasomwa kikamilifu unatupwa, `STOP_SENDING` hupelekwa kwa upande mwingine ili kuachia mtiririko na mpaka wa udhibiti wa mtiririko wa muunganisho.
- `read_timeout` huzuia tu mikutano ya mtiririko wa upande mmoja na usomaji wa mara moja wa mtiririko wa ombi au jibu; mitiririko ya udhibiti na QPACK iliyoundwa tayari inaweza kubaki kimya kwa muda mrefu, kwa hiyo si muda wa utulivu wa muunganisho.
- `head_timeout` huzuia muda wote unaotumika kusoma kichwa kikamilifu tangu mwanzo wa usomaji (ukiwa pamoja na kusubiri byte ya kwanza) hadi viambishi vitatuliwe, ukiwa pamoja na kusubiri kwa QPACK iliyozuia; vichwa vinavyosonga polepole au vilivyozuia havitabaki kwa muda mrefu kwenye kazi ya vichwa; usomaji wa body bado unazuiliwa na `read_timeout` pekee.
- Wakati wa kuandika jibu huku ukisubiri kipande kinachofuata, `STOP_SENDING` ya upande mwingine hupangiliwa wakati huohuo; mtiririko unapofutwa, mtayarishaji huamshwa mara moja na kutoka.
- Vichwa vya ombi huthibitishwa kwa mujibu wa RFC 9114: majina ya vichwa lazima yawe herufi ndogo, thamani za viambishi hazipaswi kuanza wala kumalizia kwa SP au HTAB, vichwa vya uongozi lazima viwe kabla ya viambishi vya kawaida, vichwa vya uongozi havipaswi kurudiwa, viambishi vya hop-by-hop haviruhusiwi, na `content-length` huchunguzwa.

## Matumizi

Mfano kamili unaoweza kutekelezwa unapatikana katika `examples/echo.rs`: huanzisha kiungo cha QUIC chenye saini ya kujitosheleza, hushughulikia ombi moja na kuchapisha jibu.

Seva, baada ya mkutano wa QUIC kukamilika:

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

Kiembeba:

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

Mipangilio ya TLS ya QUIC lazima iwe na `hio_h3::ALPN_H3` katika `alpn_protocols`.

## Vizio

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: mipangilio iliyomo katika fremu ya `SETTINGS` ya upande mwingine.
- `QpackEncoder` na `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` na `static_entry`: jedwali dinamik na vipengele tuli vya RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` na `validate_field`: aina za vichwa baada ya ufumbuzi na uthibitishaji wa muundo wa viwanja.
- `response_from_field` na `trailer_from_field`: huchambua sehemu ya kichwa cha jibu na sehemu ya trailer; kila uga hukaguliwa sintaksia mara moja tu, na `content-length` huchambuliwa katika ukaguzi huo huo.
- `Error`、`Result`、`code` na `ALPN_H3`: aina za makosa na vigezo vya protokoli.
