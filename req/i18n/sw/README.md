# hio_req

Kiyeki cha HTTP cha hio cha kila uti.

Inaweka URL pamoja na mkusanyiko wa miunganisho, ujumbe wa HTTP/1.1, utumishi wa njia nyingi wa HTTP/2, HPACK, DNS, TLS na JSON katika tabaka moja, lakini kila sehemu inajitegemea: kila muunganisho unagusurika kiini kimoja, hali inabandaliwa na `Rc`, `RefCell` na `Cell`, njia za joto hazina kizizi wala vitendo vya atomiki.

Tabaka la juu linaweza kuandika `get`, `post` na `.await` kama mteja wa kawaida, ambapo tabaka la chini bado linarejesha kutumia mkusanyiko wa miunganisho wa kiini kimoja na miunganisho ya njia nyingi; middleware huchanganyika kwa kutumia `AsyncFn` ya Rust 2024, mnyororo wote unakamilika kwa utegemezi kwa wakati wa kushika, hakipatikani `Box<dyn ...>`.

## Tathmini ya Utendaji

${ ./bench.md }

## Sifa za Msingi

- Kiini kimoja bila kizizi: mkusanyiko wa miunganisho, jedwali la mtiririko na dirisho la mtiririko vyote vimeundwa kulingana na umiliki wa ki-mstari, hawagawanyiki kwa viini nyingine.
- Kurejesha miunganisho: miunganisho ya kupumzika ya HTTP/1.1 inarejeshwa kulingana na tovuti, jibu la `keep-alive` limekamilika kupumzisha linarejea mkusanyikoni; miunganisho ya HTTP/2 inabaki kulingana na tovuti na kutumika tena.
- Kujadiliwa la kiotomatiki la protokoli: TLS inatoa `h2` na `http/1.1` kulingana na `AlpnPolicy`, baada ya msukumo yanachochaguliwa kwa `alpn_protocol` ni utumishi wa njia nyingi au muunganisho wa ujumbe; data isiyoimbwa inaweza kutumia maarifa ya awali ya HTTP/2 moja kwa moja.
- Upakiaji bila nakili: `.body_file(file, offset, len)` hutumia `send_file` kwenye miunganisho ya data isiyoimbwa au iliyoletwa nje na kiini cha mfumo; kwenye TLS ya hali ya mtumiaji inajirudi kwenye kusoma na kuandika kwa usimbaji, ikikata tamaa kabisa kuzungusha kinga ya rekodi.
- Kupokea bila nakili: `chunk_managed` ya HTTP/2 inarudisha sehemu za fremu zilizokusanywa moja kwa moja; HTTP/1.1 huchana nakili mpya kutoka dirishoni la kusoma muunganishoni na mara inarejesha dirisho.
- Middleware ya utegemezi: `AsyncFn`, `Next`, `pipe` na `Middleware` huunda mlolongo bila kupakia, mjaribio tena, muda umeisha na kichwa cha ushahidi vyote vinaingizwa kwa wakati wa kushika.
- Kinga imara ya ujumbe: hatari za kupinda ujumbe kama `Content-Length` zenye mgongano, uwiano wa `Transfer-Encoding` na `Content-Length`, na obs-fold zote zitatikizwa.
- JSON chaguzi: `sonic-rs` huingizwa tu wakati sifa ya `json` imeandikishwa, kusanisha wa chanzuri halina utegemezi wa JSON.
- Ukwatafu wa maudhui wa kawaida na kufungua data kwa mtiririko: Iwapo mpiga simu hataki tena `accept-encoding` wala kutumia `Range`/`HEAD`, hutuma kiotomatiki `zstd, br, gzip`; mwili wa jibu hufunguliwa hatua kwa hatua ndani ya `chunk_managed`, `into_buf` na `json`; `auto_decompress(false)` hunukuu baiti za awali zilizobanwa, na kushindwa kufungua data huchafua muunganisho bila kurudisha kwenye bwawa. Sifa ya `compress` inakuwa wazi kwa chaguo-msingi.

## Matumizi na Kiolesura

Mifano zifuatazo inalingana na `examples/req_basic.rs`, hufungua huduma ya kubaki hai kwenye mabackend ya uaminifu, kisha kuonyesha kwa mpangilio middleware ya mjaribio tena, middleware ya kichwa cha ushahidi, `get`/`post` ya ki-mstari na `into_buf`.

```rust
//! Onyesho la HTTP/1.1 linalofanya kazi kwenye mabackend ya uaminifu.
//!
//! Programu kwanza hufungua huduma ya kubaki hai ndani ya mchakato, ikikata adimu jibu la kwanza ili middleware ya mjaribio tena iwe na kazi,
//! kisha hutuma ombi tofauti tofauti kwa mteja wenye aina na kazi rahisi za ki-mstari.
//! Hakuna soketi halisi inayoguswa wakati wote, hivyo inaweza kumaliza papo hapo kwenye jukwaa lolote.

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

/// Idadi ya juu ya baiti huduma inayoweza kusoma mara moja.
const READ_CHUNK: usize = 4096;

/// Mwili wa jibu huduma hutaratiza baada ya muunganisho wa kawaida.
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

    // Ombi la kwanza linakutana na jibu lililotikwa, middleware ya mjaribio tena inafungua muunganisho mpya kisha inafanikiwa.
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

    // Middleware ya kichwa huingiza sehemu moja kwenye ombi la kawaida.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Njia rahisi hutumia mteja wa chanzuri wa ki-mstari.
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

    // Kujenga middleware ni thamani ya kawaida; mstari huu huonyesha tu kwamba thamani ya kichwa inaweza kujengwa bila kubadilisha mteja.
    let _mid = header_mid("x-example", "value");
  });
}

/// Kuendelea kusoma baiti zaidi kuandika kwenye `buf`, inarudisha `false` ukaribu wa vitu vya kuingiza.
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

/// Kusoma kichwa cha ombi na kutaratisha urefu wake.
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

/// Huduma ombi la kubaki hai; jibu la kwanza linatikwa kwa kusudia.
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

## Udhibiti wa Vipengele

Chanzuri hakifutii utegemezi wowote wa chaguzi.

- `json`: Huandikisha usimbaji na kutambua kwa `sonic-rs`, hufanya kuongezeka `.json_body()`, `Response::json()` na `DefaultResponse::json()`.
- `tls`: Huwezesha `hio_tls`, `rustls` na `webpki-roots`, huku ikiongeza HTTPS, cheti mizizi cha Mozilla kilichojengewa ndani, mazungumzo ya ALPN, `ClientBuilder::with_tls_cfg` na `with_root_cert`.

kTLS haina kipengele tofauti cha `hio_req`: huamuliwa na `hio_tls/ktls` katika mchoro wa utegemezi. `Client::ktls_conn_cnt()` na `user_tls_size()` hutoa taarifa kuhusu uondoaji wa muunganisho isiyo na shughuli.

Andika katika vitengwa vya `Cargo.toml` kama inavyohitajika, kama vile kuandikisha JSON na TLS pamoja: `features = ["json", "tls"]`.

## Mteja

`ClientBuilder::new(driver)` hupokea mtelemeko mmoja, baada ya kujenga hutoa `Client` anayeweza kusanishwa. Kusanisha huongeza hesabu ya rejea mara moja tu, vidhibu vyote vinagawana mkusanyiko wa miunganisho, mchambuzi na muundo wa TLS.

Kwa `Client<D, C = SystemClock>` na `ClientBuilder<D, C = SystemClock>`, saa ni kigezo cha jumla, na kwa kawaida hutumia saa ya mfumo.

Muundo wa kawaida:

- `with_timeout(Duration)`: Muda wa chanzuri wa ombi lote, `.timeout()` inaweza kugeuzwa kwa ombi lolote.
- `with_read_timeout(Duration)`: Muda wa utuvu wa usomaji mmoja; chaguo-msingi ni `None`. Hupindua mikutano ya TLS, vichwa vya jibu na upokeaji wa sehemu za mwili wa jibu; kila data inapopokelewa, muda huo hurekebishwa kiotomatiki. Muunganisho wa HTTP/2 usio na mwendelezo hufungwa na kuondolewa kiotomatiki, na `.read_timeout()` inaweza kuubadilisha kwa kila ombi.
- `with_pool_cfg(PoolCfg)`: Kikomo cha miunganisho ya kupumzika kwa kila tovuti na kwa jumla, muda wa kubaki hai wa kupumzika.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` au `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Chanzuri ni 5; ikiwa imeandikishwa 0, mwingizi haifuatiiwi.
- `with_resolver(Resolver)`: Habadilisha utatuzi wa kawaida wa DNS (kwa kawaida hupakia usanidi wa DNS wa mfumo kupitia `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Habadilisha saa inayotumiwa kwa alama za muda wa utuvu na kubadilisha kigezo cha saa cha kijenzi kuwa `C2`; katika majaribio, hii huamua kuipitisha chombo cha uigaji.
- `with_tls_cfg(ClientConfig)`: Hutumia usanidi kamili wa rustls uliojengwa na mteja (hukamilisha cheti mizizi kilichojengewa ndani); wakati wa kujenga, bado hupindua `alpn_protocols` na kuwezesha uchimbaji wa fungu la utambulisho wa trafiki.
- `with_root_cert(der)`: Huongeza kiungo kimoja cha kuaminika cha DER juu ya cheti mizizi cha Mozilla kilichojengewa ndani (`webpki-roots`).

Kwa kawaida, cheti mizizi cha Mozilla kilichojengewa ndani (`webpki-roots`) huwekwa kiotomatiki, hivyo kuweza kuomba moja kwa moja kutoka kwenye tovuti za kawaida za HTTPS bila usanidi wa ziada. Ikiwa unahitaji cheti chajiliwa mwenyewe au CA binafsi, unaweza kuita `.with_root_cert(der)` kuongeza kiungo cha kuaminika, au kutumia `.with_tls_cfg(cfg)` kufanya usanidi kamili.

```rust
// Tumia moja kwa moja cheti mizizi kilichojengewa ndani kufikia HTTPS ya mtandaoni; kwa CA binafsi, ita tena .with_root_cert(der) kuongeza kiungo cha kuaminika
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

`Client` hutoa `get`, `post`, `put`, `delete`, `head`, `patch`, `options` na `request(method, url)`. Njia zote za `RequestBuilder<'a, D, C>` zimeunganishwa kwa mnyororo; URL na viwanja hutumia `Cow` kukopa inputu ya mteja:

- `header(name, value)`: Huongeza kiwanja; jina hubadilishwa kuwa herufi ndogo. Jina na thamani vinaweza kuwa `&str`; ikiwa kuna viwanja visivyozidi 8, vinahifadhiwa ndani ya muundo.
- `body_buf(impl IoBuf)`: Huchana nakili ya awali inayonekana kwenye kiini.
- `body_local(LocalBuf)`: Huhesabu kiini chochote moja kwa moja, hakina nakili zaidi.
- `body_file(file, offset, len)`: Inatumia sehemu ya faili kama mwili wa ombi.
- `timeout(Duration)`: Hubeba muda wa ombi hili.
- `read_timeout(Duration)`: Hupindua muda wa utuvu wa usomaji kwa ombi hili.
- `json_body(&T)`: Inapanga JSON na kuweka aina ya maudhui.
- `send()`: Hutuma kwa njia ya mlolongo wa chanzuri.
- `send_with(mid)`: Huzunguka tabaka lingine la middleware nje ya `Client::execute`.
- `into_request()`: Huchambua tu URL na kutaratisha `Request`, kwa ajili ya mchanganyiko wa huduma maalum.

`Response` inaonyesha:

- `status()`: `StatusCode`; unaweza kusoma `as_u16()` na `reason()`, na kutumia `is_success()` / `is_bodyless()` kubaini kundi lake.
- `header(name)`: Inatafuta sehemu ya kwanza kulingana na jina, haijulani herufu na nyembamba.
- `header_li()`: Hurejesha itereta isiyo na ugawaji wa kumbukumbu inayopita kwenye viwanja vyote kwa mpangilio wa mistari.
- `chunk_managed()`: Inarudisha sehemu inayofuata ya `LocalBuf`, inarudisha `None` ukaribu.
- `into_buf()`: Hukusanya sehemu iliyosalia ya mwili wa jibu katika `LocalBuf`. Kwa kawaida, jibu la kiyeki tayari lina mwili wote wa jibu; `into_buf()` yake hurudisha kumbukumbu moja kwa moja bila kuliingiza ndani ya `Result`.
- `json::<T>()`: Inatambua mwili uliosalia wa jibu kuwa JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Huisoma au hubadilisha muda wa utuvu wa upokeaji wa sehemu iliyosalia ya mwili wa jibu.

Aina za mwili wa ombi, mbinu na msimamo ni `Body`, `Method`, `StatusCode` na `HeaderPair` mtawalia. `Method` na `StatusCode` hutoka katika `hio_http_base::vocab` na hutumiwa pamoja na sehemu ya kuleta huduma. Mbinu zilizopanuliwa hutumia `custom_method(name)` kuthibitisha kulingana na kanuni za token za RFC 9110, na kurejesha toleo la mbinu pamoja na token halisi; `method(name)` ya kijenzi hubadilisha mbinu moja kwa moja.

## Middleware

Middleware hutegemea `AsyncFn`: huduma ni `AsyncFn(Request) -> Result<Response>` yoyote, middleware ni `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` huunganisha viwili, `Middleware` huzunguka matokeo ya mchanganyiko, mnyororo wote haina msambazaji wa utendaji.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware inayohitaji kuhifadhi muundo hutumia `Mid`: njia yake ya `run` hufanya huduma ya ndani kama kipi chakijenzi, hivyo kazi za msaidizi hawahi hitaji kuita aina maalum ya huduma, bado ziko tayari kabisa za utegemezi.

- `retry_mid(RetryCfg)`: Hujaribu tena tu mbinu zenye utendaji usiobadilika; chaguo-msingi ni majaribio mawili. `RetryCfg` inasaidia `with_max_retry`, `with_delay` na `with_backoff`, na ina uamuzi uliojengewa ndani wa kufunuka `UnexpectedEof`, kurekebishwa kwa muunganisho, kuvunjika kwa bomba na muda uliopita. Maombi ambayo mwili wao wa jibu hauwezi kurejelewa (kama faili iliyofunguliwa) hayajaribiwi tena.
- `timeout_mid(Duration)`: Muda wa jaribio moja, ikiwa muda umeisha inarudisha `ReqError::Timeout`.
- `header_mid(name, value)`: Huingizwa ikiwa sehemu hii haijapati.
- `bearer_auth_mid(token)`: Huingiza `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` huunganya middleware ya asili ya `AsyncFn`, `Middleware::with_mid` huunganya kizinduisho cha `Mid`, viwili huweza kuchanganyika kwa mnyororo.

## Mteja wa Chanzuri wa Ki-mstari

`install_default_client(client)` huhifadhi mteja maalum kwenye ki-mstari cha sasa, `clear_default_client()` hukuta. Baadae unaweza kuita vito vya bure moja kwa moja, bila kuwa na mteja wazi:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Funkishini huru zinajumuisha `get`, `post`, `put`, `delete`, `head`, `patch`, `options` na `request(method, url)`, na hurejesha `DefaultRequestBuilder`; baada ya kutumwa, hutoa `DefaultResponse`. Nafasi ya kawaida hutumia `thread_local! { LazyCell<RefCell<Option<...>>> }` kuhifadhi data, na haigawani kumbukumbu ikiwa haijatumiwa.

Njia rahisi hii inahitaji kukata aina maalum ya mtelemeko, hivyo kila itakipokea inapaka futcha ya ndani; `Client` yenye aina na mlolongo mzima wa middleware hubaki bila kupakia. Mteja ukishakuhifadhi kutuma inarudisha `ReqError::NoDefaultClient`.

## Kurejesha Miunganisho na Kujadiliwa la Protokoli

Muunganisho wa HTTP/1.1 huingizwa katika `ConnPool` kulingana na tovuti. Baada ya mwili wa jibu kufutwa kabisa na `keep-alive` ikiwa bado halali, mkopa hurejeshwa kwenye deresi kwa `mark_reusable`. Ikiwa kichwa cha ombi kina `Connection: close`, muunganisho haurejeshwi hata kama jibu linadai muunganisho thabiti; huoondolewa mapema. Muunganisho ulioharibika, ulio na kosa la itifaki au uliopita muda hufungwa moja kwa moja. Kando ya kazi ya utekelezaji, kando ya muda wa 1 Hz huchunguza na kuondoa muunganisho ulioacha uliopita muda. `Client::idle_conn_cnt()` na `idle_site_cnt()` zinaweza kuonyesha hali ya deresi; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` na `driver` ni njia nyingine za kuangalia hali.

Muunganisho wa HTTP/2 huhifadhiwa kulingana na tovuti ndani ya ramani ya kiini kimoja; ombi kila moja kwenye muunganisho huo huwa na `H2Stream` yake ya kujitegemea. Baada ya muunganisho kupokea `GOAWAY`, kushindwa katika usafirishaji wa data, au kufungwa, utafutaji ujao hutoa muunganisho huo na kuunda mpya iwapo inahitajika; ramani ina kikomo cha idadi ya tovuti, na kikipitwa muunganisho usioweza kutumika huondolewa kwanza. Idadi ya mitiririko inayofanywa kwa wakati mmoja huhesabiwa kulingana na RFC 9113 §5.1.2 kwa mitiririko inayohesabiwa: mtiririko ambapo `END_STREAM` tayari imetumwa kutoka upande wetu bado huhesabiwa kuwa nusu-imefungwa, na unatumia nafasi ya upande wa pili hadi mwelekeo wa jibu pia uwe umekamilika. Majibu ya kati ya `1xx` hupotezwa na hayuhesabiki katika kikomo cha mitiririko inayofanywa kwa wakati mmoja; `1xx` yenye `END_STREAM` na `1xx` zaidi ya 8 zote hubaki kama hitilafu ya mtiririko; `te` hupelekwa tu iwapo thamani yake ni `trailers`, viwango vingine vinavyohusiana na muunganisho havitumwi. `DATA` zinazofika baada ya mtiririko kufungwa bado huhesabiwa katika dirisha la muunganisho; kiasi chake hurudishwa kwa makundi kulingana na nusu ya dirisha kama ilivyo katika njia ya kawaida ya kupokea, bila kuongeza `WINDOW_UPDATE` kwa kila fremu.

Kuchagua protokoli:

- Data isiyoimbwa na `H2PriorKnowledge`: Gawanya `TcpStream` moja kwa moja, tuma maarifa ya awali ya HTTP/2.
- Data isiyoimbwa na mbinu nyingine: Tumia HTTP/1.1.
- TLS: Baada ya mkutano, ALPN hufunuliwa; iwapo `h2` imekubalianwa, mtiririko wa TLS hugawanywa na kuingia kwenye HTTP/2, `H2PriorKnowledge` iwapo haijakubaliana `h2` hurudisha hitilafu ya itifaki moja kwa moja, mikakati nyingine hurudi kwenye HTTP/1.1.

Ikiwa majina ya URL ni IPv4 au IPv6 moja kwa moja, unaunganisha moja kwa moja bila kutuma utafutaji wa DNS; majina mengine hulengwa kwa RFC 8305 Happy Eyeballs v2: utafutaji wa AAAA na A pamoja, mpangilio wa mwingiliano kwa familia, kila 250 milisekunde anza muunganisho unaofuata, wa kwanza kufanikiwa anashinda na wengine waghairi. Utaratibu wa familia moja kushindwa au kupuuza hautang'atua familia nyingine.

Mwingizi wa chanzuri ni hadi hatua 5, inaruhusu 301, 302, 303, 307, 308. Ombi lisilo idempotent la 303 na 301/302 hubadilishwe `GET` na mwili wa ombi uondolewe, pamoja na sehemu zinazoelezea mwili huo zikafutwe; 307/308 hubaki mbinu na mwili wa ombi unaweza kurejeshwa, ikiwa haiwezi kurejeshwa jibu linataratishwa kama ilivyotoka. `Location` ya kimwendo inachanganyikiwa kulingana na RFC 3986, marejeleo ya kina sehemu kama `#fragment` hubaki njia ya sasa na mstari wa utafutaji, mwingizi wa kuzunguka chanzo hufuta `authorization`, `cookie`, `proxy-authorization` na sehemu ya `host` ya zamani. Hatua zikikamilika inataratisha `ReqError::TooManyRedirect`; `with_max_redirect` ikikuwa 0 haifuatwi, jibu la `3xx` linataratishwa moja kwa moja.

## Mpangilio wa faili

- `src/client/`: mteja, kiumbuzi, maombi na majibu, mteja chaguo-mwanzo na usambazaji wa protokoli. Imegawanywa kulingana na majukumu: `mod.rs` (kiini cha mteja na usambazaji wa protokoli), `builder.rs` (mkakati wa mteja na usanidi wa TLS), `h2_pool.rs` (jumla ya muungano wa multiplex na safi ya utulivu), `request.rs` (muundo wa ombi na kiumbuzi), `response.rs` (kichwa cha jibu na mwili wa jibu wa mtiririko), `conn.rs` (usafirishaji na kiraia cha muungano), `redirect.rs` (upiga upya wa mwenyesho), `default.rs` (mteja wa chaguo-mwanzo wa thread).
- `src/mid.rs`: Middleware ya `AsyncFn`, `Next`, `pipe`, `Middleware` na mjaribio tena, muda umeisha, uingizaji wa kichwa.
- `src/auth.rs`: Uchambuzi wa URL na msingi wa 24 baiti za ndani.
- `src/pool/`: pwaka ya muungano wa matarajio iliyodhibitiwa kwa tovuti na jumla, na mihindi ya uokoaji, imegawanywa kwa `mod.rs` (mkakati), `inner.rs` (jumla ya tovuti na mstari wa LRU), `lease.rs` (mlango wa pwaka na kiraia), `reclaim.rs` (mihindi ya uokoaji).
- `src/h1/`: muonekano wa kichwa cha HTTP/1.1, kusoma kwa sehemu na upakiti wa maombi, imegawanywa kwa `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; sarufi ya kawaida na dirisho la kusoma zinatoka kwa `hio_http1`, `scan.rs` inaandaa taji nyembamba tu ya kimoja kwa HTTP/1.1.
- `src/h2/`: multiplex ya mteja wa HTTP/2, udhibiti wa mtiririko wa pande mbili, mashine ya hali ya mtaada na mlango wa muungano, imegawanywa kwa `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; upakiti na uchujaji wa fremu na konstanti zinatoka kwa `hio_h2::frame`.
- `src/error.rs`: `ReqError` moja kwa moja, makosa ya utegemezi hushuhudhiwa kwa wazi.
- `tests/client.rs`: Mifano ya nchi hadi nchi ya HTTP/1.1, HTTP/2, upakiaji wa faili, mwingizi, JSON, middleware, mteja wa chanzuri na TLS.
- `tests/read_timeout.rs`: meyeni za muda umeisha wa utulivu wa kusoma, kuondosha mtaada wa polepole, ukatizi wa mwili mkubwa, urithi wa mwenyesho na kuondoa muungano wa zombie wa HTTP/2 multiplex.
- `tests/h1.rs`: meyeni za kuchunguza na kuchambua kichwa cha ripoti za HTTP/1.1.
- `tests/h2.rs`: Mifano ya mrejesho ya usimbaji na kutambua kwa HPACK, mashine ya hali ya fremu, udhibiti wa mtiririko, ughairi na kuelimishwa.
- `tests/pool.rs`: meyeni za kiraia cha pwaka ya muungano, mpaka wa tovuti na uokoaji.
- `tests/miri_mem.rs`: Ughairi, mjaribio tena wa nusu-kitongo, ughairi wa mtiririko mia, urejeshaji hadi sifuri na ukaguzi wa msongamano wa miunganisho elfu.

## Majaribio

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Sehemu ya uigaji ya `tests/miri_mem.rs` inafanyika chini ya Tree Borrows ya Miri na ukaguzi imara wa chanzo; sehemu ya mzunguko halisi kwenye Linux na macOS huunda miunganisho elfu ya kubaki hai, huchapisha `ktls_cnt`, `user_tls_size`, `rss_delta_kb` na `kb_per_conn`, na kuchunguza idadi ya maelezo kutoka hadi mwanzo. Linux ikikuwa `ktls` umeandikishwa na kiini kilichopakia moduli ya `tls`, `ktls_cnt` inapaswa kuwa 1000, `user_tls_size` inapaswa kuwa 0; kinyamchi inajirudi kwenye TLS ya hali ya mtumiaji, kila muunganisho unatumia chini ya 2 KB.

## Maelezo ya upimaji wa uendeshaji

${ ./bench/detail.md }
