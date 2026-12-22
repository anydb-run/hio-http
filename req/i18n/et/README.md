# hio_req

hio voogude kohalik HTTP-klient.

See paneb URL-i ja ühenduste pooli, HTTP/1.1 teavitud, HTTP/2 multiplexingu, HPACKi, DNSi, TLSi ja JSON-i samale kihile, kuid iga komponent on omavahel sõltumatu: iga ühendus kuulub ainult ühele tuumale, olekut haldavad `Rc`, `RefCell` ja `Cell`, kuumal teel pole lukke ega atoomseid toiminguid.

Ülemine kiht saab kirjutada `get`, `post` ja `.await` nagu tavapärases kliendis, alumine kiht kasutab siiski üdtuumalist ühenduste pooli ja multiplexing-ühendusid; middleware koostatakse Rust 2024 `AsyncFn` abil, kogu ketas on kompileerimisperioodil monomorfiseeritud, ei teki `Box<dyn ...>`.

## Tootlikkuse hindamine

${ ./bench.md }

## Põhiomadused

- Üdtuumaline, lukuvaba: ühenduste pool, voogutabelid ja voogukontrolli aknad on modelleeritud traadi omanduse järgi, ei jagata tuumade vahel.
- Ühenduste taaskasutus: HTTP/1.1 vabaühendused taastatakse saidi kaupa, pärast `keep-alive` vastuse tühjendamist naasevad automaatselt pooli; HTTP/2 ühendused püsivad saidi kaupa ja taaskasutatakse.
- Protokolli automaatne kokkulepe: TLS pakub `AlpnPolicy` järgi `h2` ja `http/1.1`, käepigistusjärgsel valitakse `alpn_protocol` alusel multiplexing või teavitusühendus; tavalises tekstis saab otse kasutada HTTP/2 eaktundmist.
- Nulli kopeerimisega üleslaadimine: `.body_file(file, offset, len)` kasutab tavalises tekstis või tuuma offloadi ühenduses `send_file`-i; kasutaja taseme TLS-il taganeb automaatselt krüpteeritud lugemisse ja kirjamisse, ei taha kunagi logide kaitse ümber.
- Nulli kopeerimisega vastuvõtt: HTTP/2 `chunk_managed` tagastab otse poolitud raamibloke; HTTP/1.1 kopeerib ühe koopia ühenduse lugemisaknast ja seejärel tagastab akna.
- Monomorfiseeritud middleware: `AsyncFn`, `Next`, `pipe` ja `Middleware` moodustavad nulli pakendamise toru, kordamine, aja lõpp ja autentimispead on kõik kompileerimisperioodil sisseviidud.
- Situ teavituskaitse: konflikti `Content-Length`, `Transfer-Encoding` ja `Content-Length` koos esinemine, obs-fold ja muud paljunduse riskid keeldetakse.
- Valikuline JSON: `sonic-rs` viitatakse ainult siis, kui `json` omadus on lubatud, vaikimisi ehituses ei ole JSON sõltuvust.
- Vaikimisi sisu läbirääkimine ja voogedastuv dekompressioon: kui kutseandja ei deklareeri selgesõnaliselt `accept-encoding`-i ega kasuta `Range`/`HEAD`, saadetakse automaatselt `zstd, br, gzip`; vastuse keha dekodeeritakse järk-järgult `chunk_managed`-is, `into_buf`-is ja `json`-is; `auto_decompress(false)` jätab algse kompressioone bajtid alles ning dekompressiooni viga mürgitab ühendust, ilma et see tagastataks basseinile. `compress` funktsionaalsus on vaikimisi lubatud.

## Kasutamine ja liidesed

Allpool toodud näide vastab `examples/req_basic.rs`-ile, käivitab kindlusega simuleeritud tagaosa peal keep-alive serveri ja näitab järjest kordamismiddleware, autentimispea middleware, traadilokaalset `get`/`post` ja `into_buf`-i.

```rust
//! HTTP/1.1 demontreerimine deterministlikul simuleeritud taandosal.
//!
//! Kava käivitab esmalt protsessis keep-alive serveri, lõigab esimese vastuse tahtlikult katki, et kordamismiddleware'il oleks tööd,
//! seejärel saadab taotlused eraldi tipustatud kliendi ja traadilokaalsete mugavusfunktsioonide kaudu.
//! Kogu protsessi jooksul ei puuduta see reaalset sokleid, seetõttu saab iga platvormil kohe täita.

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

/// Demonstreerib serveri ühekordse lugemise maksimaalset baitside arvu.
const READ_CHUNK: usize = 4096;

/// Serveri vastuse keha pärast normaalse ühenduse loomist.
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

    // Esimene taotlus kohtub katki lõigatud vastusega, kordamismiddleware avab uue ühenduse ja edastab edukalt.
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

    // Pead middleware sisestab tavalisse taotlusse ühe väli.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Mugavuse teekond kasutab traadilokaalset vaikimisi klienti.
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

    // Middleware konstruktor on lihtne väärtus; see rida demonstreerib ainult, et peade abiväärtust saab konstrueerida kliendita.
    let _mid = header_mid("x-example", "value");
  });
}

/// Jätkab rohkemate baitside lugemist kirjutades `buf`-i, sisseseande lõpus tagastab `false`.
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

/// Loeb ühe taotluspea ja tagastab selle pikkuse.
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

/// Teenindab keep-alive taotluse; esimene vastus on tahtlikult katki lõigatud.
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

## Omaduste juhtimine

Vaikimisi ei lubata ühtegi valikulist sõltuvust.

- `json`: lubab `sonic-rs` kodeerimise ja dekodeerimise, lisab `.json_body()`, `Response::json()` ja `DefaultResponse::json()`.
- `tls`: aktiveerib `hio_tls`, `rustls` ja `webpki-roots`, lisades HTTPS-i, Mozilla sisseehitatud juursertifikaadid, ALPN-läbirääkimised, `ClientBuilder::with_tls_cfg` ja `with_root_cert`.

kTLS-il pole eraldi `hio_req`-omadust: selle määrab sõltuvusgraafikus olev `hio_tls/ktls`. `Client::ktls_conn_cnt()` ja `user_tls_size()` teatavad vabade ühenduste maha koormamisest.

Lubage vajadusel `Cargo.toml` sõltuvustes, näiteks lubage JSON ja TLS korraga: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` võtab vastu ühe draiveri, pärast ehitamist saadakse kloonatav `Client`. Kloonimine suurendab viidete arvu ainult kord, kõik käepidemed jagavad ühenduste pooli, parserit ja TLS konfiguratsiooni.

`Client<D, C = SystemClock>` ja `ClientBuilder<D, C = SystemClock>` kellad on generaalsed parameetrid ning vaikimisi kasutatakse süsteemikella.

Sagedasti kasutatud seadistused:

- `with_timeout(Duration)`: kogu taotluse vaikimisi tähtaeg, `.timeout()` võib seda iga taotluse kaupa kaotada.
- `with_read_timeout(Duration)`: ühe lugemistoimingu jõuetuse aegumisaeg, vaikimisi `None`; see asendab TLS-i käekinnituse, vastuse päiste ja vastuse keha tükiviisilise vastuvõtmise, lähtestades end automaatselt iga andmepaketi saamisel; HTTP/2 vaikiva surnud ahela ühendused suletakse ja eemaldatakse automaatselt ning `.read_timeout()` võib seda iga päringu kohta ümber määrata.
- `with_pool_cfg(PoolCfg)`: iga saidi ja globaalne vabaühenduste ülemine piir, vabaühenduste eluiga.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` või `H2PriorKnowledge`.
- `with_max_redirect(u32)`: vaikimisi 5; väärtusega 0 ei jälgenda ümbersuunamisi.
- `with_resolver(Resolver)`: asendab vaikimisi DNS-i lahendajat (vaikimisi laaditakse süsteemi DNS-i konfiguratsioon läbi `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: asendab jõuetuse ajatempeliks kasutatava kella ja muudab konstruktori kellaparameetri `C2`-ks; kindlaksmääratud testimisel antakse sisse simuleeritud draiver.
- `with_tls_cfg(ClientConfig)`: kasutab kutsuja loodud täielikku rustls-i konfiguratsiooni (asendades sisseehitatud juursertifikaadid); koostamise ajal kirjutatakse ikkagi üle `alpn_protocols` ja aktiveeritakse voogude võtmeehitamine.
- `with_root_cert(der)`: lisab DER-vormingus usaldusankru sisseehitatud Mozilla juursertifikaatidele (`webpki-roots`).

Vaikimisi on sisseehitatud Mozilla juursertifikaadid (`webpki-roots`) aktiveeritud ning tavaliste HTTPS-i saitide otsepäringud ei vaja täiendavat konfiguratsiooni; oma- või privaatsertifikaadide jaoks võib lisada usaldusankru `.with_root_cert(der)` abil või täielikult kohandada konfiguratsiooni `.with_tls_cfg(cfg)` kaudu.

```rust
// Kasuta otse sisseehitatud juursertifikaate avaliku võrgu HTTPS-i jaoks; privaatsertifikaate võib usaldusankruna lisada .with_root_cert(der) abil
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

`Client` pakub `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ja `request(method, url)`. `RequestBuilder<'a, D, C>` meetodid on kõik aheldatavad ning URL-id ja väljad kasutavad `Cow`-d, laenates kutsuja sisendist:

- `header(name, value)`: lisab välja; nimed teisendatakse ühtlaselt väiketähtedeks; nimesid ja väärtusi võib laenata `&str`-ina ning kuni 8 välja salvestatakse sisseehitatult.
- `body_buf(impl IoBuf)`: kopeerib nähtava eesliite mälukeske.
- `body_local(LocalBuf)`: edastab mälukeske otse, ilma kopeerimata.
- `body_file(file, offset, len)`: kasutab taotlusekehaks faili vahemikku.
- `timeout(Duration)`: kaotab praeguse taotluse tähtaja.
- `read_timeout(Duration)`: asendab selle päringu lugemise jõuetuse aegumisaega.
- `json_body(&T)`: serialiseerib JSON kehaks ja seab sisutüübi.
- `send()`: saadab vaikimisi toru kaudu.
- `send_with(mid)`: määritseb `Client::execute`-i ümber lisakihina middleware.
- `into_request()`: lahendab ainult URL-i ja tagastab `Request`-i, hõlbustamaks kohandatud teenuste koostamist.

`Response` avaldab:

- `status()`: `StatusCode`, millelt saab lugeda `as_u16()` ja `reason()` ning mille klassi saab määrata `is_success()` / `is_bodyless()` abil.
- `header(name)`: otsib esimese väli nime järgi, suuruseli tundmatult.
- `header_li()`: tagastab nulli-eralduseta iteraatori, mis käib läbi kõik väljad nende edastusjärjekorras.
- `chunk_managed()`: tagastab järgmise `LocalBuf` tüki, lõpus tagastab `None`.
- `into_buf()`: koondab ülejäänud vastuse keha ühte `LocalBuf`-i. Vaikimisi hoiab klient vastuse keha juba täielikult, mistõttu selle `into_buf()` tagastab vahemälu sünkroonselt ega paki seda enam `Result`-i.
- `json::<T>()`: dekodeerib järelejäänud vastuse keha JSON-iks.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: loeb või muudab dünaamiliselt järgneva vastuse keha vastuvõtmise jõuetuse aegumisaega.

Päringu keha, meetodi ja olekukoodi tüübid on vastavalt `Body`, `Method`, `StatusCode` ja `HeaderPair`; `Method` ja `StatusCode` pärinevad `hio_http_base::vocab`-ist ning on serveriga ühised. Laiendatud meetodid kontrollitakse RFC 9110 tokeni süntaksi järgi `custom_method(name)` abil, mis tagastab meetodivariandi ja algse tokeni; konstruktori `method(name)` asendab meetodi otse.

## Middleware

Middleware põhineb `AsyncFn`-il: teenus on suvaline `AsyncFn(Request) -> Result<Response>`, middleware on `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` koostab mõlemad, `Middleware` määritseb koostatud tulemuse edasi, kogu ketas ei sisalda dünaamilist dispitšerimist.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware, mis peab hoidma konfiguratsiooni, realiseeritakse `Mid`-iga: selle `run` meetod võtab sise teenuse üldistatuna parmeetriks, seetõttu abifunktsioonid ei pea nimelema konkreetset teenuse tüüpi, jäädes ikkagi täielikult monomorfiseerituks.

- `retry_mid(RetryCfg)`: proovib uuesti ainult idempotentseid meetodeid; vaikimisi tehakse kaks korduspüüdlust. `RetryCfg` toetab `with_max_retry`, `with_delay` ja `with_backoff` ning sisenev tuvastus hõlmab `UnexpectedEof`-i, ühenduse lähtestamist, katkenud toru ja aegumist. Päringuid, mille keha ei saa uuesti saata (näiteks avatud faile), ei proovita uuesti.
- `timeout_mid(Duration)`: ühe katse tähtaeg, aja lõpus tagastab `ReqError::Timeout`.
- `header_mid(name, value)`: sisestatakse, kui see väli puudub.
- `bearer_auth_mid(token)`: sisestab `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` võtab vastu algupärase `AsyncFn` middleware, `Middleware::with_mid` võtab vastu `Mid` konstruktori, mõlemat saab vaheldumisi ahelalt koostada.

## Traadilokaalne vaikimisi klient

`install_default_client(client)` paigaldab konkreetse kliendi praegusse traadi, `clear_default_client()` puhastab. Seejärel saab vabu funktsioone otse kutsuda, ilma kliendi explicitilt hoidmata:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Vabafunktsioonid hõlmavad `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ja `request(method, url)`, tagastades `DefaultRequestBuilder`-i; pärast saatmist saadakse `DefaultResponse`. Vaikimisi pesa salvestab andmed `thread_local! { LazyCell<RefCell<Option<...>>> }` abil ning eraldusi ei tehta, kui neid ei kasutata.

See mugavuse teekond vajab konkreetse draiveri tüübi kustutamist, seetõttu pakitakse iga kutsel ühe lokaalse future; tipustatud `Client` ja kogu middleware toru jäävad nulli pakkimiseni. Kliendi paigutamata jätmisel tagastab saatmine `ReqError::NoDefaultClient`.

## Ühenduste taaskasutus ja protokolli kokkulepe

HTTP/1.1 ühendused paigutatakse saidipõhiselt `ConnPool`-i. Kui vastuse keha on täielikult tühjendatud ja `keep-alive` on kehtiv, märgitakse rent `mark_reusable` abil taaskasutuseks; kui päringupäis sisaldab `Connection: close`, ei tagastata ühendust basseinis isegi siis, kui vastus lubab püsivat ühendust, ning enneaegselt loobutud, protokolli veaga või aegunud ühendused suletakse otse. Täitjale paigutatud 1 Hz taaskasutushook puhastab aegunud vabad ühendused; bassei seisundit saab jälgida `Client::idle_conn_cnt()` ja `idle_site_cnt()` abil; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ja `driver` on ülejäänud vaatluspunktid.

HTTP/2 ühendused salvestatakse saidipõhiselt ühetuumalistes kaardistustes; sama ühenduse mitmed päringud omavad igaüks eraldi `H2Stream`-i. Kui ühendus saab `GOAWAY`-sõnumi, edastus ebaõnnestub või ühendus suletakse, eemaldatakse see järgmisel otsingul ja luuakse vajadusel uus; kaardistusel on saitide ülempiir ning selle ületamisel kõrvaldatakse esmalt kasutuskõlbmatud ühendused. Samaaegsete voogude arv loendatakse vastavalt RFC 9113 §5.1.2-le: kohalikult juba `END_STREAM`-iga lõpetatud voog loetakse endiselt poolsuletud olekuks ning hõivab vastaspoole voogude kvoodi, kuni ka vastassuunaline voog on lõpetatud. `1xx`-vahelised vastused visatakse ära ega arvestata samaaegsuse ülempiiri hulka; `END_STREAM`-iga `1xx`-vastused ning üle kaheksa `1xx`-vastuse põhjustavad voogu viga, mille puhul voog nullitakse; `te` edastatakse ainult siis, kui selle väärtus on `trailers`, ülejäänud ühendusega seotud väljad jäävad edastamata. Suletud voogule hilinenud `DATA` arvestatakse endiselt ühenduse akna kohustustesse; selle kvoot tagastatakse tavapärase vastuvõtu teega samamoodi poole akna suurustes partiidena, ilma et iga raam suurendaks `WINDOW_UPDATE`-i kogust.

Protokolli valikul:

- Tavaline tekst koos `H2PriorKnowledge`-ga: lahkutakse otse `TcpStream`-ist, saadetakse HTTP/2 eaktundmine.
- Tavaline tekst koos teiste strateegiatega: kasutatakse HTTP/1.1.
- TLS: pärast lähtehandust loetakse ALPN; kui läbirääkimistel saavutatakse `h2`, jagatakse TLS-voog HTTP/2-ks; kui `H2PriorKnowledge` ei saavuta `h2`-d, tagastatakse otse protokoli viga, muude strateegiate korral lülitatakse tagasi HTTP/1.1-le.

Kui URL-i host on IPv4 või IPv6 literaal, ühendatakse otse ilma DNS päringut algatamata; teised hostid käitlatakse RFC 8305 Happy Eyeballs v2 järgi: paralleelselt päritakse AAAA ja A, sorteeritakse perekonnalt vaheldumisi, iga 250 millisekundiga algatatakse järgmine ühendus, esmalt edukas võidab ja tühistatakse ülejäänud katsed. Ühe perekonna päringu ebaõnnestumine või tühjus ei pea teist perekonda tagasi.

Ümbersuunamiste vaikimisi maksimaalselt 5 hüpet, toetab 301, 302, 303, 307, 308. 303 ja 301/302 mitt-idempotentsed taotlused muundatakse `GET`-iks ja taotlusekeha heidetakse, samal ajal kustutatakse selle keha kirjeldav väli; 307/308 säilitab meetodi ja uuesti esitatava taotlusekeha, kui see ei saa uuesti esitada, tagastatakse vastus muutumatuna. Suhteline `Location` liidetakse RFC 3986 järgi, `#fragment` tüüpi ainult fragmendi viide säilitab praeguse teekoha ja päringujärje, ristallikasu hüppede puhul kustutatakse `authorization`, `cookie`, `proxy-authorization` ja vana `host` väli. Hüpete ammendumisel tagastatakse `ReqError::TooManyRedirect`; `with_max_redirect` väärtusega 0 ei jälgenda, tagastatakse otse `3xx` vastus.

## Failide struktuur

- `src/client/`: klient, konstruktorid, päringud ja vastused, vaikimisi klient ja protokolli jaotaja. Vastavalt vastutusaladele on jaotatud: `mod.rs` (kliendi põhiosa ja protokolli jaotaja), `builder.rs` (kliendi poliitikad ja TLS-i konfiguratsioon), `h2_pool.rs` (multiplexitud ühenduste tabel ja vabade ühenduste puhastamine), `request.rs` (päringu mudel ja konstruktorid), `response.rs` (vastuse päised ja vooguv vastusesisu), `conn.rs` (edastus ja ühenduse rendilepingud), `redirect.rs` (suunamiste kordused), `default.rs` (threadi lokaalne vaikimisi klient).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` ning kordamine, aja lõpp, peade sisestamine.
- `src/auth.rs`: URL-i lahendamine ja 24 baitsi sisseviidud authority.
- `src/pool/`: domeeni ja üldmahu järgi hallatav vabade ühenduste puhver ning tagasivõtmise haagid, mis on jaotatud: `mod.rs` (poliitika), `inner.rs` (domeenitabel ja LRU-heap), `lease.rs` (puhvri käsud ja rendilepingud), `reclaim.rs` (tagasivõtmise haagid).
- `src/h1/`: HTTP/1.1 päiste vaated, tükeldatud lugemine ja päringute kodeerimine, mis on jaotatud: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; üldine grammatika ja lugemisaken pärinevad `hio_http1`-st, `scan.rs` sisaldab ainult HTTP/1.1-le spetsialiseeritud õhkeid ümbreid.
- `src/h2/`: HTTP/2 kliendi multiplexing, kahepoolne voolukontroll, voogude olekumasinad ja ühenduse sissepääsud, mis on jaotatud: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; raamide kodeerimine ja dekodeerimine ning konstandid pärinevad `hio_h2::frame`-st.
- `src/error.rs`: ühendatud `ReqError`, sõltuvuse vigade läbipaistev edasiandmine.
- `tests/client.rs`: HTTP/1.1, HTTP/2, failide üleslaadimine, ümbersuunamine, JSON, middleware, vaikimisi klient ja TLS otsast otsa juhtumid.
- `tests/read_timeout.rs`: lugemise jõudlusaegumise, aeglase voolu lähtestamise, suure sisu kärpimise, suunamiste pärandamise ning HTTP/2 multiplexitud surnud ühenduste eemaldamise testjuhud.
- `tests/h1.rs`: HTTP/1.1 sõnumite skaneerimise ja päiste analüüsi testjuhud.
- `tests/h2.rs`: HPACK kodeerimine/dekoding, raami olekumasin, voogukontroll, tühistamine ja ärateske taaskordne juhtumid.
- `tests/pool.rs`: ühenduste puhvri rendilepingute, domeenide ülempiiri ja tagasivõtmise testjuhud.
- `tests/miri_mem.rs`: tühistamine, pool-paki kordamine, sadade voogude tühistamine, taastamine nulli ja tuhande ühenduse tiheduse audit.

## Testid

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` simuleeritud osa töötab Miri Tree Borrows ja range allika kontrolli all; reaalne loopback osa loob Linuxil ja macOS-il tuhande keep-alive ühenduse, prindib `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ja `kb_per_conn` ning kontrollib, et descriptoride arv naaseb algpunkti. Kui Linuxil on `ktls` lubatud ja tuumas on `tls` moodul laaditud, peaks `ktls_cnt` olema 1000 ja `user_tls_size` 0; muidu taganeb kasutaja taseme TLS-ile, iga ühendus hõivab alla 2 KB.

## Tootlikkuse hindamise üksikasjad

${ ./bench/detail.md }
