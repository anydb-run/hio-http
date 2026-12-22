# hio_req

Línulegt HTTP-viðskiptavinur fyrir hio.

Það leggur URL, tengistofu, HTTP/1.1 boð, HTTP/2 fjölleiðun, HPACK, DNS, TLS og JSON á sama lág, en hverur hluti er sjálfstæður: hvert tengi á eiga til einn kjarna, ástand er stjórnað af `Rc`, `RefCell`, `Cell`, og heita ferillinn er léslausur án atóma atburða.

Efri lág getur notað `get`, `post` og `.await` eins og í venjulegum viðskiptum, neðri lág endurnýtir samt ein-kjarna tengistofu og fjölleiðað tengi; miðlari er settur saman með `AsyncFn` úr Rust 2024, heildarkeðjan er stökkuð við samsetningartíma og skapar ekki `Box<dyn ...>`.

## Afköstamatsferli

${ ./bench.md }

## Kjarnaþættir

- Ein-kjarna léslausur: tengistofa, straumatöflur og umferðarrúmið eru all módeluð eftir þráðeigendur, ekki deilt milli kjarna.
- Tengiafnotun: HTTP/1.1 hliðró tengi er endurheimt eftir vefsvæði, `keep-alive` svörum er alveg tæmt og farin til baka í stofu sjálfkrafa; HTTP/2 tengi eru varanleg eftir vefsvæði og endurnýtt.
- Sjálfvirk samstilling samræmda: TLS veitir `h2` og `http/1.1` í gegnum `AlpnPolicy`, eftir hrenging er valið fjölleiðun eða boðatengi í samræmi við `alpn_protocol`; opnu tengi geta notað HTTP/2 forkunnáttur beint.
- Núllafritunarpóstrun: `.body_file(file, offset, len)` fer `send_file` í opnum eða kjarnanum afturvarinnum tengjum; á notendaþarsta TLS er sjálfkrafið afturvara krypteraðri les- og skrifskeyti, aldrei umskurður skrárnaröryggi.
- Núllafritunarupptaka: HTTP/2 `chunk_managed` skilar beint pöppulkaðum rammarhöfum; HTTP/1.1 afritar eina úr tengi lesarúma og skilar strax rúminu.
- Stökkuð miðlari: `AsyncFn`, `Next`, `pipe` og `Middleware` mynda núllpakkunarrás, endurprófun, frek og auðkennsluhorn eru öll stökkuð inn í samsetningartíma.
- Strangt boðavörn: ósamhæft `Content-Length`, `Transfer-Encoding` með `Content-Length` samtímis, obs-fold og önnur ófrið í beiðni verða hýfð.
- Valfrjálst JSON: `sonic-rs` er innleidd einungis þegar `json` eiginleikur er virkjaður, sjálfgefin bygging hefur engin JSON-höml.
- Sjálfgefin efnisviðsamþykki og streymisafþjöppun: Ef kallandinn tilgreinir `accept-encoding` ekki skýrt og notar hvorki `Range` né `HEAD`, er `zstd, br, gzip` sent sjálfkrafa; svarið er afþjappað smám saman í `chunk_managed`, `into_buf` og `json`. `auto_decompress(false)` varðveitir upprunalegu þjappaðu báitana, en ef afþjöppun mistekst er tengingin eyðlögð í stað þess að skila henni aftur í safnið. Eiginleikinn `compress` er virkjaður sjálfgefið.

## Notkun og viðmót

Eftirfarandi dæmi samsvarar `examples/req_basic.rs`, hefur virkjað keep-alive þjónustandi á ákveðinnar hermunar bakenda, sýnir í raðfylgju endurprófsmiðlari, auðkennsluhornsmiðlari, þráðtengt `get`/`post` og `into_buf`.

```rust
//! HTTP/1.1 kynning sem keyrir á ákveðinnar hermunar bakenda.
//!
//! Forritið hefur fyrst inn í ferlinu keep-alive þjónustandi, skertar vitið fyrsta svarið svo endurprófsmiðlarinn hafi vinnu,
//! og sendur síðan beiðnir með staðbundnum viðskiptum og þráðtengjum hægferðum í sögu.
//! Engin raunveruleg sötka er snúð í gegnum ferlið, svo það keyrir strax á öllum kerfum.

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

/// Hámarkstala byggnæði sem þjónustandi les í einu í kynnslunni.
const READ_CHUNK: usize = 4096;

/// Svardeð sem þjónustandi skilar eftir gild tengi.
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

    // Fyrsta beiðnin lentir í skertu svari; endurprófsmiðlarinn opnar nýtt tengi og tekst.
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

    // Hornamiðlarinn setur inn eitt horn í venjulega beiðni.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Hægferðin notar þráðtengd sjálfgefin viðskipti.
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

    // Miðlaramyndari er einfalt gildi; þessi lína sýnir að hornaauka gildi má mynda án viðskipta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Les fleiri byggnæði í `buf`, skilar `false` þegar inntak lokar.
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

/// Les eitt beiðnahorn og skilar lengd á þessu.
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

/// Þjónusta keep-alive beiðna; fyrsta svar er skert vitið.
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

## Eiginleikastýring

Enginn valfrjálst höfundur er virkjaður sjálfgefið.

- `json`: virkjar `sonic-rs` rassa og afliðara, bætir `.json_body()`, `Response::json()` og `DefaultResponse::json()`.
- `tls`: Virkjar `hio_tls`, `rustls` og `webpki-roots`, bætir við HTTPS, innbyggðum rótarskírteinum frá Mozilla, ALPN-samráðningu, `ClientBuilder::with_tls_cfg` og `with_root_cert`.

kTLS hefur ekki sjálfstæðan `hio_req`-eiginleika: hann er ákvarðaður af `hio_tls/ktls` í háðatrénu. `Client::ktls_conn_cnt()` og `user_tls_size()` greina frá afbyrðingu lausra tenginga.

Opna í `Cargo.toml` birgðaskrá eftir þörf, t.d. virkja bæði JSON og TLS: `features = ["json", "tls"]`.

## Viðskipti

`ClientBuilder::new(driver)` tekur við stýri, eftir bygging fæst klónanlegt `Client`. Klóning eykur einu sinni vísunartöluröð, allir handfangar deila tengistofu, túlkara og TLS stillingum.

Stundvísi í `Client<D, C = SystemClock>` og `ClientBuilder<D, C = SystemClock>` eru almennir stiklar og kerfisstundvísi er notuð sem staðalval.

Algengar stillingar:

- `with_timeout(Duration)`: sjálfgefin freki fyrir heildarbeißni, `.timeout()` getur yfirskrift per beiðni.
- `with_read_timeout(Duration)`: Tímaþrot fyrir einstakan tómarás lesturs, staðalverð er `None`; yfirskrifur TLS-höndun, svörunarhaus og hlutabundinn lestur svörunarhluta, tímamæling endastillast sjálfkrafa við hvert móttaka gagna, hljóðþögð dauð tenging í HTTP/2 er lokuð og fjarlægð sjálfkrafa, `.read_timeout()` getur yfirskrifað þetta fyrir sérstaka beiðni.
- `with_pool_cfg(PoolCfg)`: hámarkstala hliðró tengja per vefsvæði og heildar, hliðró lifunartími.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` eða `H2PriorKnowledge`.
- `with_max_redirect(u32)`: sjálfgefið 5; sett á 0 gefur ekki eftir umleiðingum.
- `with_resolver(Resolver)`: Skiptir út staðal DNS-útleysara (stálin er hlaðin inn með `load_system_cfg` til að hlaða DNS-stillingum kerfisins).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Skiptir út stundvísi sem notað er
- `with_tls_cfg(ClientConfig)`: Notar fullgilda rustls-stillingu sem kallandinn býr til (skiptir um innbyggðar rótarskírteini); við uppbyggingu verður `alpn_protocols` samt yfirskrifað og útdráttur umferðarlykla virkjaður.
- `with_root_cert(der)`: Bætir einu DER-traustanótum við innbyggðu Mozilla-rótarskírteinin (`webpki-roots`).

Innbyggðu Mozilla-rótarskírteinin (`webpki-roots`) eru sjálfgefið virk, þannig að unnt er að beina beiðnum beint í algengar HTTPS-vefsíður án viðbótarstillingar. Ef sjálfundirritað eða einkarekið CA er nauðsynlegt má kalla `.with_root_cert(der)` til að bætra traustanótum við, eða nota `.with_tls_cfg(cfg)` til að aðlaga stillinguna að fullu.

```rust
// Notaðu innbyggðu rótarskírteinin til að nálgast almenningar-HTTPS; fyrir einkarekið CA má kalla .with_root_cert(der) til að bætra traustanótum við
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

`Client` býður upp á `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`. Aðferðir `RequestBuilder<'a, D, C>` eru allar keðjanlegar; URL og svið nota `Cow` til að lána inntak kallandans:

- `header(name, value)`: Bætir við sviði; nöfn eru öll umbreytt í smástöfur. Nöfn og gildi geta lánað `&str`, og ef svið eru ekki fleiri en 8 eru þau geymd í staðnum.
- `body_buf(impl IoBuf)`: afritar sýnilega forstofu í minnisdeð.
- `body_local(LocalBuf)`: skilar beint minnisdeð, engin afturafritun.
- `body_file(file, offset, len)`: notar skráarskeyti sem beiðnirdeð.
- `timeout(Duration)`: yfirskrifar freka þessar beiðni.
- `read_timeout(Duration)`: Yfirskrifar lestrarbiðtímann fyrir þessa beiðni.
- `json_body(&T)`: rassar í JSON deð og setur innihaldslaga.
- `send()`: sendur í gegnum sjálfgefan rás.
- `send_with(mid)`: vafur einum miðlari um `Client::execute`.
- `into_request()`: skilar aðeins URL túlkun og `Request`, hentar við eigin stillt samsetningar.

`Response` opnar:

- `status()`: `StatusCode`; má lesa með `as_u16()` og `reason()`, og nota `is_success()` / `is_bodyless()` til að ákvarða flokk.
- `header(name)`: leitar að fyrsta horni eftir nafni, stórum og litlum stöfum óskipt.
- `header_li()`: Skilar núllúthlutunaritara sem fer yfir öll svið í línuröð.
- `chunk_managed()`: skilar næsta `LocalBuf` stykki, `None` við lok.
- `into_buf()`: Sameinar eftirstandandi svörunarhluta í eitt `LocalBuf`. Sjálfgefin viðskiptavalsvörun hefur þegar öll svörunarhlutann í eigu sinni; `into_buf()` skilar buffrinu samstundis án þess að vefja `Result` utan um það.
- `json::<T>()`: aflitar eftirstandandi svardeð úr JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Les eða stillir á borðsskjá biðtímann fyrir móttöku eftirfylgjandi svörunarhluta.

Gerðir beiðnirhluta, aðferða, stöðukóða og hausapara eru `Body`, `Method`, `StatusCode` og `HeaderPair`; `Method` og `StatusCode` koma úr `hio_http_base::vocab` og eru sameiginlegar þjónunum. Aðlöguð aðferð er stöðvuð með `custom_method(name)` samkvæmt token-sögunni í RFC 9110; hún skilar aðferðarbreytingu og upprunalega tokeninu. `method(name)` í byggjandanum skiptir aðferðinni beint út.

## Miðlari

Miðlari byggir á `AsyncFn`: þjónusta er hvort sem er `AsyncFn(Request) -> Result<Response>`, miðlari er `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` setur saman bæði, `Middleware` vafur sameiginlega útkomu framar, heildarkeðjan hefur enga óvissa dreifingu.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Miðlari sem þurfa að vista stillingar nota `Mid`: `run` aðgerðin setur innri þjónustu sem stöðuþátt, svo aukafalla aðgerðir þurfa ekki að nefna tegund, samt fullstökkuð.

- `retry_mid(RetryCfg)`: Endurtekur aðeins mættar aðferðir; sjálfgefið eru tvær endurtekningar. `RetryCfg` styður `with_max_retry`, `with_delay` og `with_backoff`; innbyggð skilyrði ná yfir `UnexpectedEof`, endurstillingu tengingar, rofna rör og biðtíma. Beiðnir með svörunarhluta sem ekki má endurleika (til dæmis opnaðar skrár) eru ekki endurteknar.
- `timeout_mid(Duration)`: freki fyrir eina tilraun, frek skilar `ReqError::Timeout`.
- `header_mid(name, value)`: setur hornið inn ef beiðnin vantar það.
- `bearer_auth_mid(token)`: setur inn `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` tekur við frumvarpa `AsyncFn` miðlari, `Middleware::with_mid` tekur við `Mid` myndara, bæði geta verið keðju samsett á skipt.

## Þráðtengd sjálfgefin viðskipti

`install_default_client(client)` setur sjálfstætt viðskipti á núverandi þráð, `clear_default_client()` eyðir. Síðan er hægt að kalla frjálsar fall beint, án skýrrar viðskipta:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Frelsuðu fallin eru `get`, `post`, `put`, `delete`, `head`, `patch`, `options` og `request(method, url)`, sem skila `DefaultRequestBuilder` og gefa `DefaultResponse` eftir sendingu. Sjálfgefið geymist gildið í `thread_local! { LazyCell<RefCell<Option<...>>> }` og engin úthlutun fer fram þegar það er ekki notað.

Þessi hægferð krefst að þrauta sé staðbundið framtíðatengd, svo hver kalli pakkar eina staðbundna future; staðbundin `Client` og heildarmiðlararási helst núllpakkað. Ef engin sjálfgefin viðskipti er sett, sending skilar `ReqError::NoDefaultClient`.

## Tengiafnotun og samstilling samræmda

HTTP/1.1-tengingar eru safnaðar í `ConnPool` eftir vefsíðu. Þegar svörunarhlutinn er alveg tæmdur og `keep-alive` er virkt er leigutíminn skráð aftur í safnið með `mark_reusable`. Ef beiðnihausinn inniheldur `Connection: close` er tengingin ekki skráð aftur í safnið, jafnvel þótt svörunin lýsi yfir varanlegri tengingu; hún er þá hafnað fyrir fram. Tengingar sem falla vegna samskiptavilla eða biðtímans eru lokaðar beint. 1 Hz endurheimtarfesti á framkvæmdareiningunni hreinsar úreltar, óvirkar tengingar. `Client::idle_conn_cnt()` og `idle_site_cnt()` má nota til að athuga stöðu safnsins; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` og `driver` eru aðrir athugunarpunktar.

HTTP/2-tengingar eru varðveittar eftir vefsæti í mappunni á einum kjarna, og fleiri fyrirspurnir á sömu tengingu bera hver sína óháðu `H2Stream`. Þegar tengingin fær `GOAWAY`, sendslutruflun á sér stað eða tengingin er lokuð, er henni fjarlægð við næstu leit og ný tenging stofnuð að þörfum; mappunni er sett hámarksfjöldi vefsétta og þegar hann er farið yfir eru óaðgengilegar tengingar fjarlægðar fyrst. Fjöldi samhliða streyma er talinn samkvæmt RFC 9113 §5.1.2: streymi sem hafa þegar sent `END_STREAM` teljast enn hálflokuð og taka upp pláss hjá mótaðilanum þar til svarhliðin lýkur einnig. Mílísvar `1xx` eru hafðar til hliðar og teljast ekki inn í hámark samhliða streyma; `1xx` með `END_STREAM` og fleiri en átta `1xx` valda streymisvillum og endurstillingu. `te` er aðeins vísað áfram þegar gildið er `trailers`; aðrir tengingartengdir reitir eru ekki sendir. Seint komin `DATA` á lokuðum streymum teljast enn inn í glugga tengingarinnar og úthlutun þeirra er skilað aftur í hópum á hálfan glugga, rétt eins og við venjulega móttöku, án þess að auka `WINDOW_UPDATE` fyrir hvern ramma.

Samræmda vali:

- Opni með `H2PriorKnowledge`: skilar beint `TcpStream`, sendir HTTP/2 forkunnáttur.
- Opni með öðrum stefnum: notar HTTP/1.1.
- TLS: Eftir handahöfðing er ALPN lesið; ef `h2` er samþykkt er TLS-streymið skipt upp og fært yfir í HTTP/2. Ef `H2PriorKnowledge` samþykkir ekki `h2` er samskiptavilla skilað beint, en aðrar stefnur falla aftur á HTTP/1.1.

Ef URL véll er IPv4 eða IPv6 staðfylling er beint tengd, engin DNS leit; aðrar vélar eftir RFC 8305 Happy Eybballs v2: samhliða AAAA og A leit, samstillt eftir ætt, hvert 250 millisekúndum sendur næsta tengi, fyrsta veljandi sigur og hleypur af öðrum tilraunum. Önnur ætt mistekst eða tóm heldur ekki hinni á eftir.

Umleiðing sjálfgefin hámark 5 skref, styður 301, 302, 303, 307, 308. 303 og 301/302 við óidempotentar beiðnir breytist í `GET` og deðin er hýfð, samtímis hornin sem lýsa deðinni er eytt; 307/308 viðviki aðgerð og endurafritanlegt deð, ef ekki endurafritanlegt er svar skilað sem er. Hlutfall `Location` sameinað samkvæmt RFC 3986, `#fragment` einungis sýniskvísit heldur núverandi leið og fyrirspurn, milli-væði skiptir eyðir `authorization`, `cookie`, `proxy-authorization` og gömlum `host` hornum. Ef skrefnum er fjarst, skilar `ReqError::TooManyRedirect`; ef `with_max_redirect` er sett á 0 er ekki eftir umleiðingu, skilar beint `3xx` svar.

## Skráastrauktur

- `src/client/`: Vafri, byggingari, beiður og svörs, sjálfgefinn vafri og ígilda-skipting. Skipt í ábyrgð: `mod.rs` (kjarni vafra og ígilda-skipting), `builder.rs` (vafra-stefna og TLS-stilling), `h2_pool.rs` (fjölraðatengingaborð og hreinsun biðandi tenginga), `request.rs` (beiðumynd og byggingari), `response.rs` (svarhaus og straumsvarþekti), `conn.rs` (flutningur og tengingaleigutími), `redirect.rs` (áframvísun-endurframing), `default.rs` (þráðlaga sjálfgefinn vafri).
- `src/mid.rs`: `AsyncFn` miðlari, `Next`, `pipe`, `Middleware` og endurprófun, frek, horninsetting.
- `src/auth.rs`: URL túlkun og 24-byggnæði innfelld stjórn.
- `src/pool/`: Biðandi-tengingasafn með stýring eftir vefsíðu og heildarmagn og afturvinnuhrif, skipt í: `mod.rs` (stefna), `inner.rs` (vefsíðutöfla og LRU-röð), `lease.rs` (safnhandfang og leigutími), `reclaim.rs` (afturvinnuhrif).
- `src/h1/`: HTTP/1.1 haus-skoðun, brotlestur og beiðurkóðun, skipt í: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; almennt málfræðigrunn og lesvindlur koma frá `hio_http1`, en `scan.rs` inniheldur aðeinn þuna hvölpun sértaka fyrir HTTP/1.1.
- `src/h2/`: HTTP/2 vafra-fjölraðun, tvíaðalstraumstýring, rásaástandsvél og tengingarinnangur, skipt í: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; ramkakóðun og -afkóðun samt sem fastar koma frá `hio_h2::frame`.
- `src/error.rs`: sameiginlegur `ReqError`, höfundavillur eru gjörleg sendar.
- `tests/client.rs`: HTTP/1.1, HTTP/2, skráarpóstun, umleiðing, JSON, miðlari, sjálfgefin viðskipti og TLS enda-til-enda tilfelli.
- `tests/read_timeout.rs`: Prófunir vegna lestra-tímafrekis, endurstöðunar hægra rása, skorðslúðun stærri svara, arfleiddra áframvísana og HTTP/2-fjölraðunar sem eykur óvirka tengingar.
- `tests/h1.rs`: Prófunir af HTTP/1.1 skjala-skoðun og hausgreiningu.
- `tests/h2.rs`: HPACK rassa og afliðari, ramma staðagerð, umferðarstjórnun, afpöntun og vaki afturprófun.
- `tests/pool.rs`: Prófunir af tengingasafn-leigutíma, vefsíðuhámarki og afturvinnslu.
- `tests/miri_mem.rs`: afpöntun, hálpakka endurprófun, hundrað straum afpöntun, endurheimtur null og þúsund tengi þéttlegrýning.

## Prófun

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Hermunarhluti `tests/miri_mem.rs` keyrir í Miri Tree Borrows og strangri uppruna rýni; raunveruleg sýnishlaup á Linux og macOS byggir þúsund keep-alive tengi, prents `ktls_cnt`, `user_tls_size`, `rss_delta_kb` og `kb_per_conn`, og sannframar að töluskipur fari aftur á upphaf. Á Linux með `ktls` virkjuðu og kjarni með hlaðnum `tls` eining, `ktls_cnt` ætti að vera 1000, `user_tls_size` ætti að vera 0; annars er afturvara notendaþarsta TLS, hvert tengi tekur undir 2 KB.

## Nánari upplýsingar um afrek

${ ./bench/detail.md }
