# hio_h3

HTTP/3 og QPACK byggð á flutningslag [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate-útfærslan innheimar ramma, stýriflæði og tvíhliða beiðniflæði samkvæmt RFC 9114, auk stöðuga ramma og takmarkaðs, sameiginlegs kvikuramma fyrir allar beiðnir á sömu tengingu samkvæmt RFC 9204 QPACK. Hver tenging notar aðeins eina QUIC-tengingu, öll flæði haldast á sínum kjarna og beiðnisleiðin inniheldur hvorki `Arc`, læsingar, `dyn`-hluti né boxaðar future.

## Afkastamælingar

Enda-til-enda-samanburður með tvístakkþjóni [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Keyrt á eigin véli, allir tölur í línunni eru mældar:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Helstu eiginleikar

- Útfærir ramma RFC 9114: `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` og `MAX_PUSH_ID`.
- Fyrsti rammi stýriflæðisins verður að vera `SETTINGS`; endurtekin lykil-einhliða flæði eru hafnað og nýjar beiðnir eru hafnaðar samkvæmt flæðisnúmerinu í `GOAWAY`.
- Viðskiptavinur lýsir aldrei yfir `MAX_PUSH_ID` og lokar tengingunni með `H3_ID_ERROR` ef hann fær `PUSH_PROMISE` eða senda flæði; þjónninn hafnar `PUSH_PROMISE` með `H3_FRAME_UNEXPECTED`.
- Óþekktar rammategundir, GREASE-rammategundir og óþekktar stillingar eru örugglega hunsaðar; varðvöruð ramanúmer HTTP/2 eru hafnað með `H3_FRAME_UNEXPECTED`.
- Stöðuga QPACK-tafla, forskeytital, Huffman-strengir deilðir með í gegnum [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), einhliða streymar kóðara og afkóðara, innsetning í breytilega töflu, afritun, hringlaga útrýming, kaflastaðfesting, streymisaflögun og aukning innsetningartals. Langir sviðsnefndir og sviðsgildi sem eru ekki Huffman-vætt vísa beint í HEADERS-rammabuffert; þau eru ekki afturkrifuð svið fyrir svið.
- Þegar innsetningartalettið sem sviðskaflinn krefst hefur ekki enn borist er bíðið eftir streymi kóðara gagnstæðrar aðila; færslan er afkóðuð um leið og hún berst og er háð tilkynntu hámarki lokaðra streyma.
- Hleðslan ýtir talinum yfir móttakar innskráningar áfram í takt við staðfestingu hluta og hætta innskráningu í stöðvafræðitafluna þegar talið plús gluggi stöðvafræðitarita er kominn að takmörkunum; Required Insert Count mun ekki vera lesið af mótlaganum sem upphrófsgildi.
- Tengingartegundir þjóns og viðskiptavinar bjóða fram fyrirspurnarhaus, streymandi fyrirspurnarlíkami, trailer, streymandi svörf og `GOAWAY`.
- Þjónninn greinir fyrirspurnarhaus fyrir sig fyrir hvert fyrirspurnarstreymi; hægir fyrirspurnarhausar loka ekki streymum sem tekin er við á eftir.
- Þegar ólesinn líkami fyrirspurnar eða svars er hafnaður er `STOP_SENDING` sent til gagnstæðrar aðila og streymi ásamt streymistjórnunarfé til tengingarinnar leyst.
- `read_timeout` takmarkar aðeins einhliða streymisviðskipti og eina lesturaraðgerð fyrirspurnar- eða svarstreyms; stofnuð stjórnunarelnir og QPACK-streymi mega vera hljóðlát lengi, þess vegna er þetta ekki tómstundartímamörk tengingar.
- `head_timeout` takmarkar heildartíma heils hausar frá því að lesa byrjar (innifalið bið eftir fyrsta bíta) og þar til sviðin hafa verið afkóðuð, innifalið QPACK-lokun; hægir eða lokaðir hausar halda ekki hausavinnunni upptekinni lengi; lestur líkama er samt aðeins háður `read_timeout`.
- Þegar skrifað er svar og bíðið er eftir næsta blokki er jafnframt fylgst með `STOP_SENDING` frá gagnstæðri aðila; þegar streymi er aflúkt er framleiðandinn vaknaður strax og hættir.
- Fyrirspurnarhausar eru sýndir samkvæmt RFC 9114: hausnefndir verða að vera með litlum stöfum, sviðsgildi mega ekki byrja eða enda á SP eða HTAB, gervisvið verða að koma fyrir venjuleg svið, gervisvið mega ekki endurtakast, svið sem gilda aðeins á næstu stöðvar eru bönnuð og `content-length` er skoðað.

## Notkun

Fullkomið keyrslubært dæmi er í `examples/echo.rs`: það ræður sjálfvottuðum QUIC-endapunkti, afgreir eina fyrirspurn og prentar svarið.

Þjónninn, þegar QUIC-viðskipti hafa verið lokið:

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

Viðskiptavinur:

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

TLS-stillingin fyrir QUIC verður að innihalda `hio_h3::ALPN_H3` í `alpn_protocols`.

## Viðmót

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: stillingar í `SETTINGS`-ramma gagnstæðrar aðila.
- `QpackEncoder` og `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` og `static_entry`: breytileg tafla og stöðugar RFC-færslur.
- `HeaderField`, `RequestHead`, `ResponseHead` og `validate_field`: afkóðuðar headagerðir og málfræðistaðfesting reita.
- `response_from_field` og `trailer_from_field`: greinir svarhauspart og afslutningspart, hvert svið fæst safngreint aðeins einu sinni, `content-length` er safngreint í sömu skrun.
- `Error`, `Result`, `code` og `ALPN_H3`: villugerðir og fastar samskiptareglunnar.
