# hio_srv

Seva ya HTTP ya hio hutoa HTTP/1.1 kiotomatiki, na inaweza kuwezesha HTTP/2 na HTTP/3 kupitia vipengele.

Maheadeka ya ombi huchanganuliwa mahali pamoja ndani ya dirisha la usomaji; uendeshaji na middleware huunganishwa wakati wa kutungwa kuwa aina za jumla, na majibu yanaweza kutumia uhifadhi wa mara moja au utoaji wa mtiririko. Kila muunganisho hubaki kwenye kiini kilichoukaribu; njia ya ombi haikuwa na `Arc`, kufuli, vitu vya `dyn` wala future zilizopakizwa.

## Sifa kuu

- Uchanganuzi wa maheadeka ya ombi bila kuiga data: majina ya viwango na thamani zake ni vipindi vya byte ndani ya dirisha la usomaji, bila kuigwa kuwa `String`; utafutaji wa SIMD, jedwali la tokeni la RFC 9110 na uondoaji wa chunked hutokana na `hio_http1`, na kutumia kiini kilekile cha usalama na mteja.
- Ulinzi mkali dhidi ya ununuzi wa ombi: hukataa kuwepo kwa pamoja kwa `Content-Length` na `Transfer-Encoding`, urefu unaojirudia, obs-fold na herufi za udhibiti, huku ukizuia ukubwa wa maheadeka ya ombi na idadi ya viwango.
- Inaunga mkono mwili wa ombi usiokuwapo, `Content-Length` na mwili wa `Transfer-Encoding: chunked`, kisha kuyatafsiri yote kuwa `LocalBuf`.
- `H1Conn` inaweza kusoma mwili wa ombi na kuuhifadhi katika `LocalBuf` moja, au kuutoa kando kando; njia ya `Router` hukusanya mwili wote wa ombi kabla ya kuutuma, hivyo kazi ya utendaji hupata yote daima.
- Majibu yanaweza kutumia uhifadhi wa mara moja au utoaji wa kando kwa mtiririko; kifaa cha utoaji wa mtiririko ni `ChunkTx`.
- Kwa utegemezi, ukandamizaji wa majibu huwashwa (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 na HTTP/3 wanautumia mofiti mmoja wa maamuzi, vikandamizaji hurududiwa kwa kila kiini, `Vary: Accept-Encoding` hupunguzwa kiotomatiki, `ETag` kali hudhoofishwa, na majibu ya mtiririko hutolewa mara moja.
- Kwa utegemezi, mwili wa ombi wenye `Content-Encoding` huchongwa; mipaka miwili inatumika — dirisha la MiB 8 na `SrvCfg::max_body_len` — na kushindwa kunarudisha `415`, `413` au `400` tofauti.
- `StreamBody::deferred` na `ChunkTx::write_head` zinaendeleza utoaji wa maheadeka ya jibu; `ChunkTx::release_head` ya ulinganifu hutumiwa na kinga ya `Drop`, na zote mbili zinaweza kutekeleza kizuizi cha uandikaji wa maheadeka katika tabaka la juu.
- Uandikisho wa kiungo unaposhindwa, njia hufungwa mara moja; `ChunkTx` ya kutuma kisha hutoa hitilafu; `ChunkTx::closed` inaweza kusimama ikisubiri taarifa ya kufungwa kwa upande wa kuandika ili kutaifuta kazi za juu kwa wakati.
- Kwa kutumia `StreamBody::on_done` na `Response::on_stream_done`, vigeuzo vya kumalizia mtiririko husajilishwa; mtiririko unapokamilika kwa kawaida, upande mwingine unapokatiza, au uandikisho unapokosa, hupokea hali ya mwisho, idadi ya baiti zilizowekwa na `StreamOutcome`; usajilisho mara kadiri hufanyika kwa mfuatano.
- Seva hurekodi mikutano ya kiungo, muda uliopita wa uchanganuzi wa vichwa, na makosa ya usambazaji wa protokoli kupitia lishe la `hio_srv::conn`.
- `Router` ya jumla inaunga mkono `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` na `layer`.
- Vipengele vya hiari vya `tls` vinakamilisha mkutano wa seva kwa kutumia `hio_tls`.
- Vipengele vya hiari vya `h2` hutoa seva ya HTTP/2: HPACK, mitiririko ya uunganishaji wa pamoja, udhibiti wa mtiririko, uchanganuzi wa `PRIORITY`, `PING`, `RST_STREAM` na `GOAWAY`.
- Vipengele vya hiari vya `h3` hutoa seva ya HTTP/3 kwa kutumia `hio_quic`: fremu za RFC 9114, QPACK ya RFC 9204, kusikiliza kwa tabaka mbili za TCP na UDP kwenye bandari ileile, na ugunduzi wa `Alt-Svc`. Ukifungwa, hakuna msimbo wa HTTP/3 au QUIC utakapotungwa.
- Muunganisho wa TLS hugawanywa kulingana na ALPN; muunganisho wa maandishi ya wazi huanza kwa kuchunguza awali ya muunganisho wa h2c, na ombi la HTTP/1.1 halihitaji kusubiri awali hiyo kabla ya kupelekwa kwa changanuzi wa HTTP/1.1.
- Majibu ya mtiririko ya HTTP/2 bado hutumia `ChunkTx` na kizuizi cha maheadeka cha kuchelewa, pamoja na shinikizo la nyuma la udhibiti wa mtiririko; upande wa biashara huhitimishwa mara moja muunganisho unapopanguliwa na upande mwingine.
- Kwa kutumia `hio_signal::ShutdownFlag` na `watch_ctrl_c` iliyoandaliwa, Ctrl+C/SIGTERM hufungwa ili kuzima kwa utulivu, huku ikisubiri muunganisho uliokuwa kwenye njia ukamilike ndani ya dirisha la utoaji.

## Matumizi

Mfano huu unaendana na `examples/hello.rs`.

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

Crate hii hutoa tu `Server::on` na `Server::with_listener` zinazoendeshwa kwa ukaribisho dhahiri. `bind` na `with_ctrl_c` zinazochukua mazingira ya sasa kwa njia isiyo dhahiri hutolewa na uso wa [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), ili kuepuka kuzitegemea kwa kinyume vifurushi vya protokoli uso huo.

## Vizio

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; vigezo vya ncha ya QUIC na jedwali la QPACK vya `serve_h3`, pamoja na kikomo cha juu cha muunganisho na muda wa kusubiri, vinachukuliwa vyote kutoka `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; huwekwa kwa `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; tabaka la mikakati ya ukandamizaji la kiwango cha njia, linaloweza kufunika usanidi wa ukandamizaji wa mti fulani wa chini, au kung'ang'ania `CodecStack` thabiti iliyo na `Codec` zilizobuniwa na mtumiaji.
- `StreamBody`, `ChunkTx` na vigeuzo vya kukamilika: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; kabla ya kutuma vichwa vilivyosubiri, bado inawezekana kuita `header`, `set_cookie` na `set_status`; mtiririko unapokamilika, `StreamDone` na `StreamOutcome` hupelekwa kwa vigeuzo.
- `Layer` na `Service`: mkataba wa middleware, unaozungusha huduma ya ndani kwa kutumia thamani.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: mipaka ya vichwa na mwili wa ombi, viungo vya muda mrefu, muda wa kusubiri wa usomaji mmoja, bajeti ya jumla ya vichwa, dirisha la kutosha, `with_max_stream_limit` na `with_compress`; `with_head_timeout` huweka bajeti ya jumla ya vichwa kwa `head_timeout`, ikizuia tofauti: mkutano wa TLS, utambuzi wa HTTP/2 ya maandishi ya kawaida, preface baada ya mkutano, na muda kutoka baiti ya kwanza ya kichwa hadi vichwa vyote vya ombi; ombi moja la vichwa la HTTP/3 pia linazingatiwa na bajeti ile ile; muda wa kusubiri bila shughuli wa keep-alive kwenye kiungo kilichoundwa tayari bado unazingatiwa na `read_timeout` pekee.
## Mpangilio wa faili

- `src/server.rs`: uunganishaji wa `Server`, kusikiliza, kuzima kwa utulivu na ugawaji wa protokoli.
- `src/router.rs`, `src/layer.rs`: uendeshaji wa jumla, ulinganishaji wa mbinu na tabaka za middleware.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: aina za pamoja kama muktadha wa ombi, mwili wa ombi na toleo la HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: maamuzi ya ukandamizaji, hazina ya vikandamizaji na tabaka la mikakati la kiwango cha njia.
- `src/response.rs`, `src/write.rs`: majibu yaliyokaririwa, `StreamBody`, `ChunkTx` na kizuizi cha kuandika vichwa.
- `src/h1/`: muunganisho wa HTTP/1.1 na maoni ya vichwa; muundo wa fremu, ugawaji wa viambajengo na uchambuzi wa chunked hutokana na `hio_http1`, huku `scan.rs` ikihifadhi ubora maalumu wa seva.
- `src/h2/`: muunganisho wa HTTP/2 na jedwali la mitiririko; `conn/` imegawanywa kulingana na ugawaji, fremu, mzunguko wa maisha, pampu na hali.
- `src/h3/`: maoni ya vichwa vya HTTP/3 na korutini za uandishi.

## Ukandamizaji

Sifa ya `compress` huwashwa kwa utegemezi. Kila jibu, kwa kutumia `Accept-Encoding`, huchagua ukandamizaji mmoja kutoka kwenye upendeleo wa seva wa `zstd`, `br`, `gzip`; majibu yaliyo chini ya `min_len`, yaliyokandamizwa tayari, majibu ya masafa, aina za media zilizo tayari katika umbo lililokandamizwa, na majibu yaliyowekewa alama ya `no_compress` hubaki katika maandishi ya kawaida. Kila jibu linapoingia katika usuluhishaji wa maudhui (halijafungwa, orodha ya upendeleo si tupu, limefikia `min_len`, hali na aina ya media zinaweza kukandamizwa), `Vary: Accept-Encoding` huongezwa bila kujali kama ombi lilitangaza au lilikubaliana na ukandamizaji unaotolewa na seva; chini ya `min_len`, aina za media zisizoweza kukandamizwa, `no_compress` na `disabled()` haziiandiki sehemu hiyo. Ukandamizaji halisi unapotokea, `ETag` kali hudhoofishwa.

`CompressLayer` hubadilisha mikakati ya mti fulani wa chini tu: `CompressCfg::disabled()` hufunga ukandamizaji na kuzuia `Vary: Accept-Encoding` kutumwa tena; `min_len`, `pref_li` na vigezo vya ukandamizaji vinafunika usanidi wa seva. `with_stack` huung'ang'ania `CodecStack` iliyobuniwa na mtumiaji; tabaka hilo huchagua ukandamizaji unaolingana na kukandamiza kumbukumbu na majibu ya mtiririko, pia kidhoofisha `ETag` kali na kuweka alama kwenye jibu. Ukanda wa uandikisho unapogundua ukandamizaji uliopo, huuacha bila kuukandamiza mara ya pili; kama mteja anakataa ukandamizaji huo na jibu linabaki katika maandishi ya kawaida, `Vary: Accept-Encoding` bado huandikwa. Vichwa vilivyosubiri kabla ya kuleta bado vinaweza kubadilisha hali na vichwa; kwa hiyo, ukandamizaji uliobuniwa na mtumiaji huvihamisha bila kubadilisha: hakiandiki `Content-Encoding`, hakiandiki `Vary`, wala hakidhoofishi `ETag`.

Majibu ya kumbukumbu hukandamizwa kama kizima; ikiwa baada ya ukandamizaji hayakuwa madogo zaidi, yanarudishwa katika umbo la awali. Kwa majibu ya mtiririko, kila kipande kinapopokelewa, njia hutolewa kabisa, kikandamizaji hutolewa na kuandikwa mara moja; vipande vidogo havihitaji kusubiri hadi kumbukumbu ya ndani ijaze. Mtiririko wenye vichwa vilivyosubiri baada ya upande wa kutuma kufungwa kabisa hujumuishwa kuwa kizima na `Content-Length` sahihi huandikwa.

Mwili wa ombi wenye `Content-Encoding` huchongwa kabla ya kuingia katika `Ctx::body()`. Tabaka zaidi ya mbili hazikubaliwi; uchunguzaji hufanywa kwa mpangilio uliopinduliwa, dirisha lililotangazwa halizidi MiB 8, na matokeo ya uchunguzaji hayazidi `SrvCfg::max_body_len`. Ukandamizaji usiojulikana au wenye vifungu vingi vya ndani hukurudisha `415`; kupindua mpaka hukurudisha `413`, na fremu iliyoharibika hukurudisha `400`; HTTP/1.1 hitilafu hufunga kiungo, HTTP/2 na HTTP/3 huwasilisha upya mtiririko wa sasa tu.

## TLS

Baada ya kuwezesha kipengele cha `tls`, `hio_tls::TlsAcceptor` inapitishwa kwa `Server::with_tls`. Ikiwa hakijawezeshwa, tegemeo la TLS halitangazwi.

## HTTP/2

Wezesha kipengele cha `h2`. Ujenzi wa chaguo-msingi bado unajumuisha HTTP/1.1 pekee; ikiwa hakijawezeshwa, hakuna tegemeo jingine litakalongozwa.

Muunganisho wa TLS hugawanywa kulingana na ALPN: ikiwa `h2` inakubalianwa, muunganisho wa HTTP/2 huanzishwa; ikiwa `http/1.1` inakubalianwa au hakuna itifaki iliyokubalianwa, muunganisho wa HTTP/1.1 huanzishwa; itifaki nyingine hufungwa moja kwa moja. Seva hutumia konstanti zilizojengewa ndani kutangaza orodha ya itifaki zinazoungwa mkono:

```rust
// Mikono ya seva ya rustls inataja itifaki za ALPN zinazoungwa mkono na seva hii.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Muunganisho wa maandishi ya wazi huchunguza kauli ya awali ya muunganisho wa HTTP/2, huku ukilinganisha baiti kwa baiti na kusimama pale baiti ya kwanza isiyoendana; kwa hiyo, ombi fupi la HTTP/1.1 halihitaji kusubiri baiti zinazofuata kabla halitolewa kwa uchambuzi wa HTTP/1.1; baiti zilizosomwa wakati wa uchunguzi hurejeshwa kama zilivyo kwa uchambuzi huo.

Katika ombi la HTTP/2, funksi ya ushughulikia inaposoma `Version::Http2`, inaendelea kutumia seti hiyo hiyo ya `Ctx`, `Router`, `Response`, `StreamBody` na `ChunkTx`. Majibu yaliyokaririwa hupakiliwa kama fremu moja ya `HEADERS` na fremu za `DATA` zinazodhibitiwa na udhibiti wa mtiririko; majibu yanayotiririka huzingatia kizuizi cha kuchelewesha vichwa kabla ya kutuma vichwa, kisha kila kipande cha data hugawanywa kulingana na ukubwa wa fremu ya upande wa pamoja na madirisha ya utumaji ya kiwango cha muunganisho na mtiririko. Upande wa pamoja ukituma `RST_STREAM`, mtiririko huo huhitimishwa mara moja, na `ChunkTx::send` ya upande wa programu itakaporudi tena itatoa `StreamClosed`. `SrvCfg::with_max_stream_limit` huweka kikomo cha juu cha mitiririko inayoweza kufanywa kwa wakati mmoja kinachotangazwa kwa nje.

Wakati wa kuzima, muunganisho hutuma `GOAWAY` yenye nambari ya kwanza ya mtiririko uliokataliwa, hukataza mitiririko mipya na kusubiri mitiririko iliyokubaliwa ikamilike; baada ya jedwali la mitiririko kufutwa au muda wa madirisha yaliyosalia kumalizika, muunganisho hufungwa.

## HTTP/3

Kuwezesha kipengele cha `h3` kunaruhusu kuunganishwa na usafirishaji wa QUIC na safu ya itifaki ya HTTP/3; ikiwa hakijawezeshwa, ujenzi hautajumuisha msimbo wowote wa HTTP/3 au QUIC.

`Server::serve_h3` huingiza soketi ya UDP kwenye anwani ileile inayosikiliza kwa TCP, na kuendesha aina zote mbili za usafirishaji kwa wakati mmoja. Muunganisho wa HTTP/1.1 na HTTP/2 hutumia TCP, huku muunganisho wa QUIC ukitumia UDP na kubadilishwa kuwa mtiririko wa ombi la HTTP/3. Aina zote mbili za usafirishaji zushiriki `Router` ileile, kiwango kilekile cha kuzima, pamoja na seti ileile ya `Ctx`, `Response`, `StreamBody` na `ChunkTx`: funksi ya ushughulikia inaposoma `Version::Http3`, tabia nyingine zote huwa sawa kabisa na HTTP/1.1 na HTTP/2. Kizuizi cha kuandika vichwa na semantiki ya kughairi kwa majibu yaliyocheleweshwa na miili ya mitiririko bado hutumiwa.

Mzunguko wowote ukimalizika, `serve_h3` huyacha usafirishaji mwingine na kurudisha hitilafu iliyosababisha kumalizika. Kuzima kwa kawaida na kukamilika kwa kutosha kwa QUIC hurudisha `Ok`.

Mikono ya TLS ya QUIC lazima itaje `hio_h3::ALPN_H3`. Baada ya mteja kujua nukta kupitia `Alt-Svc`, anatumia UDP kuunganisha kwenye lango hilo hilo.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` na `Response::with_alt_svc` huongeza `Alt-Svc: h3=":PORT"; ma=86400` kwenye majibu ya HTTP/1.1, HTTP/2 na HTTP/3. Ikiwa jibu tayari lina uga wa `alt-svc`, thamani yake ya awali hudumishwa; ikiwa lango ni 0, uga huo hupuuzwa. Ikiwa proxy ya kinyume ndiyo inayomaliza QUIC, lango la proxy yenyewe linaweza kupitishwa.

Mteja ukituma `STOP_SENDING` kwa mtiririko wa jibu, korutini ya uandishi ya HTTP/3 huamshwa mara moja. Korutini hiyo huyatupa upande wa kupokea mwili wa jibu, na `ChunkTx::send` ya upande wa programu itakaporudi tena hutoa `StreamClosed`; kizalishaji cha RPC kinachotiririka hakihitaji kusubiri ombi ambalo halitakamilika kamwe.

Wakati wa kuanzisha upya huku seva ikiendelea kufanya kazi, nukta ya QUIC huleta idadi ya kizazi na nambari ya kiini katika DCID inayotolewa na seva. Programu ya eBPF `SK_REUSEPORT` hurudisha pakiti fupi za kizazi cha zamani kwenye soketi inayomiliki ufunguo wake, huku pakiti mpya za Initial zikifuata kizazi cha sasa. Baada ya kiwango cha kuzima kichochezwa, nukta ya zamani hutuma `GOAWAY` yenye nambari ya kwanza ya mtiririko uliokataliwa, hukataza maombi mapya na kuendelea kuhudumia mitiririko yote iliyokubaliwa; baada ya nukta hiyo kutosha, huhama.
