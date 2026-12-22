# hio_req

hio-ren hodei-lokal HTTP bezeroa.

URLak konexioen gorputzarekin, HTTP/1.1 mezuak, HTTP/2 multiplexazioa, HPACK, DNS, TLS eta JSON maila berean jartzen ditu, baina osagai bakoitza bestetik independente da: konexio bakoitza nukleo bakarrena da, egoera `Rc`, `RefCell` eta `Cell` bidez kudeatzen da, eta bide beroetan ez dago blokeorik ezta eragiketa atomikorik.

Goiko mailak bezero arruntak moduan `get`, `post` eta `.await` idatz ditzake; behean oraindik nukleo-solo konexioen gorputza eta multiplexatutako konexioak berrerabiltzen dira. Bitartekariak Rust 2024-ren `AsyncFn` erabiliz konposatzen dira, kate osoa konpilaziounean monomorfoztatzen da, eta `Box<dyn ...>` sortzen ez da。

## Errendimendu-ebaluazioa

${ ./bench.md }

## Ezaugarri nagusiak

- Nukleo-solo blokeo gabea: konexioen gorputza, itsasari-taula eta trafioko leihoak hileta jabetzaren arabera modelatuta daude, nukleoen artean ez dira partekatzen.
- Konexioen berrerabilera: HTTP/1.1 konexio hutsak gunez gune berreskuratzen dira, `keep-alive` erantzuna guztiz hustuta gorputzera automatikoki itzultzen da; HTTP/2 konexioak gunez gune egonkortasunez mantentzen eta berrerabiltzen dira.
- Protokoloen negoziazio automatikoa: TLSk `AlpnPolicy` erabiliz `h2` eta `http/1.1` eskaintzen ditu; eskutarte ondoren `alpn_protocol` erabiliz multiplexazioa edo mezuzko konexioa aukeratzen da; testu argia ere HTTP/2 aurrezkitatua zuzenean erabil daiteke.
- Kopia gabeen igoketa: `.body_file(file, offset, len)` testu argiko edo nukleo-deskargadun konexioetan `send_file` bidez joaten da; erabiltzaile-estatura TLSean automatikoki zifraturiko irakurketara-itxulera bihurtzen da, inoiz ez du erregistroaren babesa gainditzen.
- Kopia gabeen jaso: HTTP/2-ren `chunk_managed` gorputzaturiko marko-blokak zuzenean itzultzen ditu; HTTP/1.1 konexioaren irakurketako leihoetik kopia bat egiten eta berehala leihoa itzultzen du.
- Monomorfoztatutako bitartekariak: `AsyncFn`, `Next`, `pipe` eta `Middleware` bidez kaxa gabeen kanala sortzen da; berriztea, denbora-muga eta autentikazio-goiburua konpilaziounean barruan jartzen dira.
- Mezuaren babes zorrotza: `Content-Length` gatazkatsuak, `Transfer-Encoding` eta `Content-Length` elkarrekin daudenean, obs-fold eta bestelako eskaera kontrabandaren arriskuak guzti baztertzen dira。
- Aukerako JSON: `json` ezaugarria gaituta soilik sartzen da `sonic-rs`; eraiketa lehenetsiak ez du JSON menpekotasunik.
- Lehenetsitako edukien negoziazioa eta fluxu bidezko deskonpresioa: deitzaileak `accept-encoding` argi adierazi ez badu eta `Range`/`HEAD` erabili ez baditu, automatikoki bidaltzen da `zstd, br, gzip`; erantzunaren gorputza `chunk_managed`, `into_buf` eta `json` barruan pixkanaka deskodetzen da; `auto_decompress(false)` konpresio-jatorrizko byteak gordetzen ditu, eta deskonpresioak huts eginez gero konexioa kutsatzen du poolera itzuli gabe. `compress` ezaugarria lehenetsiz aktibatuta dago.

## Erabilerak eta interfazeak

Ondorengo adibidea `examples/req_basic.rs`-ri dagokio; simula deterministikoaren atzealdean mantena-zerbitzaria abiarazten du, eta jarraian berrizteko bitartekaria, autentikazio-goiburuko bitartekaria, harpa lokaleko `get`/`post` eta `into_buf` erakusten ditu.

```rust
//! Simula deterministikoaren atzealdean abiarazten den HTTP/1.1 erakusaldia。
//!
//! Programak prozesu barruan mantena-zerbitzaria abiarazten du lehenik, aspitxera moztuz lehen erantzuna berrizteko bitartekariak lan izan dezan;
//! eta gero motatutako bezeroa eta harpa lokaleko funtzio erraztasunak bidez eskaerak bidaltzen ditu bereizirik。
//! Inoiz ez du benetako soketei ukitzen, beraz edozein plataformatan berehala amaitzen da。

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

/// Erakusaldako zerbitzariak irakurketa batean sarbide duen byte gehienezko kopurua。
const READ_CHUNK: usize = 4096;

/// Konexioa normala denean zerbitzariak itzultzen duen erantzun-gorputza。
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

    // Lehen eskaerak aspitxera moztutako erantzuna aurkitzen du; berrizteko bitartekariak konexio berri bat zabaltzen du eta arrakastatsua izaten da。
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

    // Goiburuko bitartekariak eskaera arruntestako eremu bat sartzen du。
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Bide errazak harpa lokaleko bezero lehenetsia erabiltzen du。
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

    // Bitartekariaren eraikitzailea balio arrunta besterik ez da; lerro honek bezeroa heldu gabe ere goiburu-laguntzaile balioak eraiki daitekeela erakusten du。
    let _mid = header_mid("x-example", "value");
  });
}

/// Byte gehiago irakurri `buf`-era idatzita; sarrera amaieran `false` itzultzen du。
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

/// Eskaera-goiburu bat irakurri eta bere luzera itzuli。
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

/// Mantena-eskaerak zerbitzatu; lehen erantzuna aspitxera moztuta。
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

## Ezaugarri-poratak

Lehenetsita ez da menpekotasun aukerakoik gaitzen。

- `json`: `sonic-rs` kodeketa-deskodeka gaitzen du, `.json_body()`, `Response::json()` eta `DefaultResponse::json()` gehituz。
- `tls`: gaitu `hio_tls`, `rustls` eta `webpki-roots`; HTTPS, barneko Mozilla sustrai-ziurtagiriak, ALPN negoziatzea, `ClientBuilder::with_tls_cfg` eta `with_root_cert` gehitzen ditu.

kTLS-k `hio_req` ezaugarri independentea ez du: menpe-diagramako `hio_tls/ktls`-k erabakitzen du. `Client::ktls_conn_cnt()` eta `user_tls_size()` aske konexioen deskargadura-egoera txertatzen du.

`Cargo.toml`-eko menpekotasunetan behar duzunean zabaldu; adibidez, JSON eta TLS batera gaituz: `features = ["json", "tls"]`。

## Bezeroa

`ClientBuilder::new(driver)` gidari bat hartzen du; eraikitzean kloka daitekeen `Client` ematen du。Klokak erreferentzia-zenbaketa bat gehitzen du soilik, eta esku-berri guztiek konexioen gorputza, analizatzailea eta TLS konfigurazioa partekatzen dute。

`Client<D, C = SystemClock>` eta `ClientBuilder<D, C = SystemClock>`-ren erloja parametro orokortua da, lehenetsiz sistemaren erloja erabiltzen duena.

Konfigurazio ohikoak:

- `with_timeout(Duration)`: eskaera osoaren lehenetsitako mugadia; `.timeout()` eskaera batez gainidaz daiteke。
- `with_read_timeout(Duration)`: irakurketa bakarraren aske-denbora-muga, lehenetsiz `None`; TLS eskualdatzea, erantzun-buruak eta erantzun-gorputzaren zatika jasoera gainjartzen du, datuak jasotzen dituen bakoitzean automatikoki berrezartzen du, HTTP/2 hil lotura isiltasunez automatikoki ixten eta botatzen du, `.read_timeout()` eskaera bakoitzean gainjar daiteke.
- `with_pool_cfg(PoolCfg)`: gune bakoitzeko eta global huts konexio muga eta huts biziraute denbora。
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` edo `H2PriorKnowledge`。
- `with_max_redirect(u32)`: lehenetsia 5; 0 jarri bada ez dira birbidetak jarraitzen。
- `with_resolver(Resolver)`: lehenetsi DNS azterlea ordezten du (lehenetsiz `load_system_cfg` bidez sistemaren DNS konfigurazioa kargatzen da).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: aske-timestampak erabiltzen duen erloja ordezten du, eta eraikitzailearen erloja parametroa `C2`-ra aldatzen du; test deterministikoetan simulatutako eragilea sartzen da.
- `with_tls_cfg(ClientConfig)`: deitzaileak eraikitako rustls konfigurazio osoa erabiltzen du (barneko sustrai-ziurtagiriak ordezkatuz); eraikuntzan `alpn_protocols` gainjarri eta trafiko-ateketa ateratzea gaitzen du oraindik.
- `with_root_cert(der)`: barneko Mozilla sustrai-ziurtagiriei (`webpki-roots`) gainetik DER konfiantza-arrabola bat gehitzen du.

Lehenetsiz barneko Mozilla sustrai-ziurtagiriak (`webpki-roots`) gaituta daude, ohiko HTTPS webguneetarako zuzeneko eskaerak gehigarri konfiguraziorik behar gabe; sinadura-bereko edo CA pribatu behar bada, `.with_root_cert(der)` deitu konfiantza-arrabola gehitzeko, edo `.with_tls_cfg(cfg)` bidez konfigurazioa guztiz pertsonalizatu.

```rust
// Barneko sustrai-ziurtagiriekin zuzenean HTTPS publikoa sar; CA pribatuko kasuan .with_root_cert(der) berriro deitu konfiantza-arrabola gehitzeko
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

`Client`-ek `get`, `post`, `put`, `delete`, `head`, `patch`, `options` eta `request(method, url)` eskaintzen ditu. `RequestBuilder<'a, D, C>`-ren metodoak guztiak kateatuak dira, URLak eta eremuak `Cow` bidez deitzailearen sarrerak mailegatzen ditu:

- `header(name, value)`: eremua gehitzen du, izena unifikatuki minuskuluetara bihurda; izena eta balioa `&str` gisa mailegatuta jasotzen dira, 8 eremutan baino gutxiago bada inline gordetzen da.
- `body_buf(impl IoBuf)`: ikusgai aurrekopia kopia egiten du memoria-gorputzatzeko。
- `body_local(LocalBuf)`: memoria-gorputza zuzenean ematen du, berriz ez du kopiatzen。
- `body_file(file, offset, len)`: fitxategi tarte bat eskaera-gorputz gisa erabiltzen du。
- `timeout(Duration)`: eskaera honen mugadia gainidazten du。
- `read_timeout(Duration)`: eskaera honen irakurketa aske-denbora-muga gainjartzen du.
- `json_body(&T)`: JSON gisa sarbide eta eduki-mota ezartzen du。
- `send()`: kanala lehenetsia erabiliz bidaltzen du。
- `send_with(mid)`: `Client::execute`-aren kanpoan bitartekari maila bat gehiago busturaz。
- `into_request()`: URL soilik aztertu eta `Request` itzultzen du, zerbitzu konposazio pertsonalizatuen errazteko。

`Response`-k honakoak eskaintzen ditu:

- `status()`: `StatusCode`, `as_u16()` eta `reason()` irakur daitezke, eta `is_success()` / `is_bodyless()` kategoriak zehazteko erabiltzen dira.
- `header(name)`: izenez lehen eremua bilatu; lletren tamaina ez da bereizten。
- `header_li()`: hari-ordenan eremu guztiak zeharkatzen dituen zer-repartizio iterral itzultzen du.
- `chunk_managed()`: `LocalBuf` zati hurrengoa itzultzen du; amaieran `None` itzultzen du。
- `into_buf()`: erantzun-gorputzaren gainerakoa `LocalBuf` batean batzen du. Lehenetsi bezeroaren erantzunak erantzun-gorputz osoa badu, bere `into_buf()` sinkronoki buferra itzultzen du, ez `Result`-an belaturik.
- `json::<T>()`: erantzun-gorputza geratzen dena JSON deskodekatzen du。
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: jarraian datozen erantzun-gorputz-jasoeraren aske-denbora-muga irakurri edo dinamikoki doitu.

Eskaera-gorputzaren, metodoaren eta egoera-kodearen motak `Body`, `Method`, `StatusCode` eta `HeaderPair` dira; `Method` eta `StatusCode` `hio_http_base::vocab`-tik datoz, zerbitzarrearekin elkarrekin partekatuta. Metodo zabalduak `custom_method(name)` bidez RFC 9110 token sintaxia zehazten du, metodo aldagaia eta jatorrizko tokena itzultzen ditu; eraikitzailearen `method(name)` metoa zuzenean ordezten du.

## Bitartekariak

Bitartekariak `AsyncFn`-etan oinarrituta daude: zerbitzua edozein `AsyncFn(Request) -> Result<Response>` da, bitartekaria `AsyncFn(Request, Next<&S>) -> Result<Response>` da。`pipe`-k biak konposatzen ditu, `Middleware`-k konposizio-emaitza jarraian busturaz; kate osoak ez du banaketa dinamikorik。

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Konfigurazioa gordetzen duen bitartekariak `Mid` erabiltzen dute: bere `run` metodoak barneko zerbitzua parametro orokortzat hartzen du, beraz laguntza-funtzioek zerbitzu mota konkretua izendatzen ez dute, oraindik erabat monomorfoztatuta。

- `retry_mid(RetryCfg)`: soilik metodo idempotenteak saiatzen du; lehenetsiz bi aldiz saiatzen da. `RetryCfg`-k `with_max_retry`, `with_delay` eta `with_backoff` onartzen ditu, barneko zehaztekak `UnexpectedEof`, konexio-berritzeak, txano-ebaketa eta eragoerak estaltzen ditu. Erantzun-gorputza berriz ezin exekutatzen den eskaerak (adibidez, irekita dagoen fitxategia) ez dira saiatzen.
- `timeout_mid(Duration)`: saio sinple baten mugadia; denbora-muga `ReqError::Timeout` itzultzen du。
- `header_mid(name, value)`: eremua falta denean sartzen du。
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` sartzen du。

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with`-ek `AsyncFn` bitartekari zuzena konektatzen du, `Middleware::with_mid`-ek `Mid` eraikitzailea konektatzen du; biak elkarren artean kateak konposatzen ahal dira。

## Harpa lokaleko bezero lehenetsia

`install_default_client(client)` bezero zehatz bat hileta horretan instalatzen du; `clear_default_client()` ezabatzen du。Gero funtzio libreak zuzenean deitu ahal izan daitezke, bezeroa espzizuki heldu behar ez da:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Funtziolibreak `get`, `post`, `put`, `delete`, `head`, `patch`, `options` eta `request(method, url)` barne hartzen ditu, `DefaultRequestBuilder` itzultzen du, bidali ondoren `DefaultResponse` lortzen da. Lehenetsi tokia `thread_local! { LazyCell<RefCell<Option<...>>> }` bidez gordetzen da, erabiltzen ez denean ez da kargatzen.

Bide erraz honek gidari mota zehatza ezabatzen du, beraz deitu bakoitzean etorkizun lokal bat kaxatzen du; motatutako `Client`-ek eta bitartekari kate osoak kaxa gabe mantentzen du。Bezeroa ezarri gabe baldin badu, bidaltzeak `ReqError::NoDefaultClient` itzultzen du。

## Konexioen berrerabilera eta protokoloen negoziazioa

HTTP/1.1 konexioak webgune bakoitzaren arabera `ConnPool`-en jartzen dira. Erantzun-gorputza osorik hutsa eta `keep-alive` balioduna denean, kontrua `mark_reusable` bidez poolera itzultzen da; eskaera-buruak `Connection: close` badu, erantzunak iraupeneko konexioa adierazten badu ere, ez da poolera itzultzen, aurretik baztertutakoak, protokolo-akatsak edo denbora-mugak konexioa zuzenean ixten du. Exekutzatzaileko 1 Hz berreskurapen-hookak iraungiriko aske konexioak garbitzen ditu, `Client::idle_conn_cnt()` eta `idle_site_cnt()` poolaren egoera behatzeko balio dute; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` eta `driver` beste behatze-sartuak dira.

HTTP/2 konexioak gunearen arabera nukleo bakarreko mapan gordetzen dira; konexio bereko eskaera bakoitzak `H2Stream` independente bat dauka. Konexioak `GOAWAY` jasotzen duenean, transmisioak huts egiten duenean edo ixten denean, hurrengo bilaketan kendu egiten da eta behar denean berria sortzen da; mapak guneen gehieneko muga du, eta muga gaindituz gero, lehenik erabilgarri ez dauden konexioak kentzen dira. Fluxu paraleloen kopurua RFC 9113 §5.1.2 araberako erregistroko fluxuen arabera zenbatzen da: tokian `END_STREAM` bidali den fluxuak oraindik half-closed gisa kontatzen dira, eta kontrako alderdiaren kuota okupatzen dute erantzunaren norabidea ere amaitu arte. `1xx` erantzun bitartekoak baztertu egiten dira eta ez dira paraleloen mugarian kontatzen; `END_STREAM` duten `1xx` eta 8tik gorako `1xx` guztiak fluxu-errore gisa berrabiarazten dira; `te` bakarrik aurreztaltzen da balioa `trailers` denean, eta konexioarekin lotutako gainerako atalak ez dira sarean igotzen. Itxita dagoen fluxu batean berandu iristen diren `DATA` paketeek konexio-leihoan kontatzen jarraitzen dute; haien kuota, jasotze-bide normalean bezala, leihoaren erdira multzoka itzultzen da, eta ez du `WINDOW_UPDATE` paketeak banan-banan handitzen.

Protokoloa aukeratzean:

- Testu argia eta `H2PriorKnowledge`: `TcpStream` zuzenean banatu, HTTP/2 aurrezkitatuak bidali。
- Testu argia eta beste politika bat: HTTP/1.1 erabili。
- TLS: eskukada amaitu ondoren ALPN irakurtzen da; `h2` negoziatzen bada, TLS fluxua zatitu eta HTTP/2ra sartzen da; `H2PriorKnowledge` aukerak `h2` negoziatu ez badu, zuzenean itzultzen da protokolo-errorea, eta gainerako estrategiek HTTP/1.1era atzera egiten dute.

URL-ko arnaza IPv4 edo IPv6 literal bat denean zuzenean konektatzen da, DNS ezkerik egin gabe; beste arnazei RFC 8305-ren Happy Eyeballs v2 bidez egin zaie: AAAA eta A paraleloan ezker, familiaz txandaka ordenatu, 250 milisegundero konexio berria hasi; lehen arrakastatsua irabazten du eta gainerakoak ezabatzen ditu。Familia baten ezkerra hutsa edo hutsik bada ez du familian bestea atzeran uzten。

Birbidetuek lehenetsi gehienez 5 jauzi onartzen dituzte, 301, 302, 303, 307, 308 bezalakoak。303 eta 301/302 eskaera ez-idempenteak `GET` bihurtzen dira eta eskaera-gorputza baztertzen da, aldi berean eskaera-gorputza deskribatzen duen eremua ezabatzen da; 307/308 metodoa eta berrirebar eskaera-gorputza mantentzen ditu, ezin berrirebar denean erantzuna bezala itzultzen du。`Location` erlatiboak RFC 3986 bidez batzen dira; `#fragment` motako erreferentzia soilik orain dagoen bidea eta katekatua mantentzen du; iturri arteko jauziek `authorization`, `cookie`, `proxy-authorization` eta `host` zaharri eremua ezabatzen dute。Jauzien kopurua agortzen denean `ReqError::TooManyRedirect` itzultzen da; `with_max_redirect` 0 jartzen bada ez da jarraitzen, `3xx` erantzuna zuzenean itzultzen da。

## Fitxategien antolamendua

- `src/client/`: bezeroa, eraikitzailea, eskaerak eta erantzunak, bezero lehenetsia eta protokoloen banatzailea. Erantzukizunen arabera banatuta: `mod.rs` (bezeroaren muina eta protokoloen banaketa), `builder.rs` (bezeroaren politika eta TLS konfigurazioa), `h2_pool.rs` (konexio multiplexatuen taula eta hutsik daudenak garbitzea), `request.rs` (eskaeren eredua eta eraikitzailea), `response.rs` (erantzunaren buruak eta erantzun-korputza fluxuan), `conn.rs` (transmisioa eta konexioen errentamendua), `redirect.rs` (bideratzeen berrabiarazpena), `default.rs` (hileta-eremu lokalaren bezero lehenetsia).
- `src/mid.rs`: `AsyncFn` bitartekariak, `Next`, `pipe`, `Middleware` eta berriztea, denbora-muga, goiburua sartzeko。
- `src/auth.rs`: URL azterketa eta 24 byte inline authoritya。
- `src/pool/`: gunearen eta kopuru osoaren arabera kontrolatutako hutsik dauden konexioen biltegia eta berreskuratze-atalaseak; banaketak: `mod.rs` (politika), `inner.rs` (guneei buruzko taula eta LRU metatzailea), `lease.rs` (biltegiko esku-hartzeak eta errentamenduak), `reclaim.rs` (berreskuratze-atalaseak).
- `src/h1/`: HTTP/1.1 buru-ikuspegia, zatikatutako irakurketa eta eskaeren kodetzea; banaketak: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; gramatika orokorra eta irakurketa-leihogunea `hio_http1`-etik datoz, `scan.rs`-k HTTP/1.1-rako espezializatutako enkapsulazio mehea baino ez du gordetzen.
- `src/h2/`: HTTP/2 bezeroaren multiplexazioa, bi noranzko fluxu-kontrola, ibilaldien estatuen makinak eta konexio-sarrera; banaketak: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; markoen kodetzea eta deskodetzea, baita konstanteak ere, `hio_h2::frame`-tik datoz.
- `src/error.rs`: `ReqError` bakarra, menpekotasun-akatsak argiki aurreratu。
- `tests/client.rs`: HTTP/1.1, HTTP/2, fitxategi igoketa, birbidetua, JSON, bitartekariak, bezero lehenetsia eta TLS amaiera-amaiera kasuak。
- `tests/read_timeout.rs`: irakurketako hutsitasun-denboraren muga, ibilaldi motelak berrabiaraztea, korpus handiak mozteak, bideratzeek heredatzea eta HTTP/2 multiplexazioko konexio zombiak kanporatzea probatzeko kasuak.
- `tests/h1.rs`: HTTP/1.1 mezuen eskaneamenduaren eta buruen analisirako proba-kasuak.
- `tests/h2.rs`: HPACK kodeketa-deskodeka, marko-egoera makina, trafioko kontrola, ezabatzea eta esnatzeko erregresio kasuak。
- `tests/pool.rs`: konexio-biltegiko errentamenduak, gune-gehienezko muga eta berreskuratze-proba-kasuak.
- `tests/miri_mem.rs`: ezabatzea, erdi-eskaera berriztea, ehun itsasari ezabatzea, berreskuratzeko zeroa eta mila konexio dentsitate auditoria。

## Probak

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`-ren simulazio zatiak Miriren Tree Borrows eta iturri zorrotz egoztapenaren pean exekutatzen dira; benetako loopback zatiak Linux eta macOS-en mila mantena konexio sortzen ditu, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` eta `kb_per_conn` inprimatzen ditu, eta deskribatzaile kopurua hasierara itzuli egiaztatzen du。Linuxek `ktls` gaituta eta nukleak `tls` modulia kargatuta baldin bada, `ktls_cnt` 1000 izan behar da, `user_tls_size` 0 izan behar da; bestela erabiltzaile-estatura TLS-ra itzultzen da, konexio bakoitzak 2 KB azpitik erabiltzen du。

## Errendimendu-ebaluazioaren xehetasunak

${ ./bench/detail.md }
