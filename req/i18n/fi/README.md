# hio_req

hion säiekohtainen HTTP-asiakasohjelma.

Se yhdistää URL:n, yhteyspoolin, HTTP/1.1-paketin, HTTP/2-multiplexauksen, HPACK:n, DNS:n, TLS:n ja JSON:n samaan kerrokseen, mutta jokainen komponentti on itsenäinen: jokainen yhteys kuuluu vain yhtä prosessoriydintä, tila hallitaan `Rc`:llä, `RefCell`:llä ja `Cell`:llä, ja kuumalla polulla ei ole lukkoja eikä atomioperaatioita.

Ylemmällä tasolla voi kirjoittaa `get`:n, `post`:n ja `.await`:n tavallisten asiakasohjelmien tavoin, alempi taso käyttää silti yksiydinstä yhteyspoolia ja multiplexoituja yhteyksiä; välialohkeet koostetaan Rust 2024:n `AsyncFn`:lla, koko ketju on monoteettinen käännösajankohtana eikä synny `Box<dyn ...>`-olioita.

## Suorituskykyarvio

${ ./bench.md }

## Keskeiset ominaisuudet

- Yksiydin, lukkotonta: yhteyspooli, virtauksettaulukko ja virtausikkunat mallinnetaan lankonomistajalle, niitä ei jaeta ydinten välillä.
- Yhteysten uudelleenkäyttö: HTTP/1.1-idle-yhteydet palautetaan pooliin sivustokohtaisesti, kun `keep-alive`-vastaus on tyhjennetty, ne palautetaan pooliin automaattisesti; HTTP/2-yhteydet pysyvät sivustokohtaisesti aktiivisina ja niitä uudelleenkäytetään.
- Protokollian automaattinen neuvottelu: TLS tarjoaa `AlpnPolicy`:n mukana `h2`:n ja `http/1.1`:n, kätisen jälkeen valitaan multiplexointi tai pakettiyhteys `alpn_protocol`:n perusteella; avoimessa muodossa voidaan käyttää HTTP/2-ennaltatietoa suoraan.
- Zero-copy-lähetys: `.body_file(file, offset, len)` käyttää `send_file`:a avoimissa tai kernelin offload-yhteyksissä; käyttäjätason TLS:ssä siirrytään automaattisesti suojattuun lukuun ja kirjoitukseen, eikä kirjaintasoa kiertä koskaan.
- Zero-copy-vastaus: HTTP/2:n `chunk_managed` palauttaa poolatut kehyksien palat suoraan; HTTP/1.1:ssä kopioidaan yhden osuuden yhteyden lukuikkunasta ja ikkuna palautetaan välittömästi.
- Monoteettiset välialohkeet: `AsyncFn`, `Next`, `pipe` ja `Middleware` muodostavat laatimattoman putken; uudelleenyritykset, aikakatkaisut ja autentikaatiotunnisteet inline'ataan käännösajankohtana.
- Kärsimätön pakettisuojaus: ristirihtavat `Content-Length`-kentät, `Transfer-Encoding`:n ja `Content-Length`:n yhtäaikainen käyttö sekä obs-fold -tyyppiset pyynnin sisällyttämisen riskit hylätään.
- Valinnainen JSON: `sonic-rs` tuodaan vain, kun `json`-ominaisuus on käytössä; oletusrakenteessa ei ole JSON-riippuvuuksia.
- Oletussisällön neuvottelu ja suoratoistava purku: kun kutsuja ei ole ilmoittanut eksplisiittisesti `accept-encoding`-otsikkoa eikä käyttänyt `Range`/`HEAD`-menetelmää, lähetetään automaattisesti `zstd, br, gzip`. Vastauksen runko puretaan asteittain `chunk_managed`-, `into_buf`- ja `json`-poluilla. `auto_decompress(false)` säilyttää alkuperäiset kompressoidut tavut, ja purkuvirhe pilaa yhteyden siten, että sitä ei palauteta pooliin. `compress`-ominaisuus on oletusarvoisesti käytössä.

## Käyttö ja rajapinnat

Seuraava esimerkki vastaa tiedostoa `examples/req_basic.rs`: käynnistetään pysyvän yhteyden palvelin deterministisellä simulaatiotaustalla ja esitellään vuorotellen uudelleenyritys-välialohke, autentikaatiotunnisteen välialohke, lankapituinen `get`/`post` ja `into_buf`.

```rust
//! HTTP/1.1-demonstraatio, joka ajetaan deterministisellä simulaatiotaustalla.
//!
//! Ohjelma käynnistää ensin prosessin sisällä pysyvän yhteyden palvelimen ja katkaisee tarkoituksella ensimmäisen vastauksen, jotta uudelleenyritys-välialohkeelle on tehtävää,
//! lähettää sitten pyynnöt tyypitetyn asiakasohjelman ja lankapituisen apufunktion kautta.
//! Todellisia soketteja ei kosketa, joten demo suoritetaan loppuun millä tahansa alustalla välittömästi.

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

/// Palvelimen yhden lukuoperaation enimmäissyömäärä tavua.
const READ_CHUNK: usize = 4096;

/// Palvelimen vastausruumis, kun yhteys on kunnossa.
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

    // Ensimmäinen pyyntö kohdataan katkaistun vastauksen; uudelleenyritys-välialohke avaa uuden yhteyksen ja onnistuu.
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

    // Tunnisteen välialohke lisää tavalliseen pyyntöön yhden kentän.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Apopolku käyttää lankapituisia oletusasiakasohjelmia.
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

    // Välialohkeen rakennusfunktio on tavallinen arvo; tämä rivi osoittaa, että tunnisteen avustavaa arvoa voidaan rakentaa ilman asiakasohjelman pitämistä.
    let _mid = header_mid("x-example", "value");
  });
}

/// Jatkaa lukemaan lisää tavua `buf`:iin ja palauttaa `false` syötteen päättyessä.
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

/// Luketaan yksi pyynnön tunniste ja palautetaan sen pituus.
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

/// Palvelee pysyvän yhteyden pyynnöt; ensimmäinen vastaus katkaistaan tarkoituksella.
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

## Ominaisuuksien hallinta

Oletuksena valinnaisia riippuvuuksia ei oteta käyttöön.

- `json`: ottaa käyttöön `sonic-rs`:n koodauksen ja dekoodauksen, lisää `.json_body()`, `Response::json()` ja `DefaultResponse::json()`.
- `tls`: ottaa käyttöön `hio_tls`, `rustls` ja `webpki-roots` sekä lisää HTTPS-tuen, sisäiset Mozilla-juurisertifikaatit, ALPN-neuvottelun, `ClientBuilder::with_tls_cfg`- ja `with_root_cert`-toiminnot.

kTLS:llä ei ole omaa `hio_req`-ominaisuutta: sen määrää riippuvuuskuvion `hio_tls/ktls`. `Client::ktls_conn_cnt()` ja `user_tls_size()` ilmoittavat vapaiden yhteyksien purkamisesta.

Avataan tarvittaessa riippuvuuksista `Cargo.toml`:ssä, esimerkiksi JSON ja TLS yhdessä: `features = ["json", "tls"]`.

## Asiakasohjelma

`ClientBuilder::new(driver)` vastaanottaa kuljettimen ja tuottaa kloonoitavan `Client`:in. Klonauksessa lisätään vain yksi viitetoiminta, ja kaikki kädenteet jakavat yhteyspoolin, jäsennysmoduulin ja TLS-asetukset.

`Client<D, C = SystemClock>` ja `ClientBuilder<D, C = SystemClock>` -tyyppien kello on geneerinen parametri, ja oletusarvoisesti käytetään järjestelmäkkelloa.

Yleisimmät asetukset:

- `with_timeout(Duration)`: koko pyynnön oletusaikaraja, `.timeout()` voi ohittaa pyyntökohtaisesti.
- `with_read_timeout(Duration)`: yksittäisen lukutoiminnon joutilaana-oloajan aikakatkaisu, oletusarvoisesti `None`; kattaa TLS-käden, vastausotsikoiden ja vastauskappaleen palanottaisen vastaanoton, nollautuu automaattisesti jokaisella datan vastaanotolla, HTTP/2:n hiljaiset katkenneet yhteydet suljetaan ja poistetaan automaattisesti, ja `.read_timeout()` voi korvata sen pyyntökohtaisesti.
- `with_pool_cfg(PoolCfg)`: sivustokohtaiset ja globaalit idle-yhteyksien ylärajat sekä idle-elinkaikki.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` tai `H2PriorKnowledge`.
- `with_max_redirect(u32)`: oletusarvo 5; asettaessa 0 ei seuraa uudelleenohjausta.
- `with_resolver(Resolver)`: korvaa oletusarvoisen DNS-tulkkaajan (oletusarvoisesti järjestelmän DNS-asetukset ladataan `load_system_cfg`-toiminnolla).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: korvaa joutilaana-ajantempoinen käytettävän kellon ja muuttaa rakentajan kelloparametrin tyypiksi `C2`; deterministisissä testeissä välitetään simulointiajuri.
- `with_tls_cfg(ClientConfig)`: käyttää soittajan rakentamaa täydellistä rustls-konfiguraatiota (korvaa sisäiset juurisertifikaatit); rakentamisen yhteydessä `alpn_protocols` korvataan silti ja liiketietojen avaimenpoisto otetaan käyttöön.
- `with_root_cert(der)`: lisää yhden DER-muotoisen luotetun ankkurin sisäisten Mozilla-juurisertifikaattien (`webpki-roots`) lisäksi.

Sisäiset Mozilla-juurisertifikaatit (`webpki-roots`) ovat oletusarvoisesti käytössä, joten yleisiä HTTPS-sivustoja voi käyttää suoraan ilman lisäasetuksia. Jos tarvitaan itse allekirjoitettu tai yksityinen CA, luotettua ankkuria voidaan lisätä `.with_root_cert(der)`-toiminnolla tai konfiguraatio voidaan määrittää kokonaan omina `.with_tls_cfg(cfg)`-toiminnolla.

```rust
// Käytä suoraan sisäisiä juurisertifiakteja julkisten HTTPS-palveluiden käytössä; yksityiselle CA:lle lisää luotettu ankkuri .with_root_cert(der)-toiminnolla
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

`Client` tarjoaa `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ja `request(method, url)`. `RequestBuilder<'a, D, C>`-tyypin metodit ovat ketjuttavia, ja URL sekä kentät käyttävät `Cow`-tyyppiä soittajan syötteen lainaamiseen:

- `header(name, value)`: lisää kentän; nimet muunnetaan pieniksi kirjaimiksi; nimi ja arvo voivat olla lainattuja `&str`-arvoja, ja enintään kahdeksan kenttää tallennetaan sisäisesti.
- `body_buf(impl IoBuf)`: kopioi näkyvän esiosan muistiruomuksi.
- `body_local(LocalBuf)`: siirtää muistiruomun suoraan ilman kopiointia.
- `body_file(file, offset, len)`: käyttää tiedoston väljää pyynnön ruomuna.
- `timeout(Duration)`: ohittaa tämän pyynnön aikarajan.
- `read_timeout(Duration)`: korvaa tämän pyynnön lukemisen joutilaana-oloajan aikakatkaisun.
- `json_body(&T)`: sarjaa JSON-ruomuksi ja asettaa sisällöntyypin.
- `send()`: lähettää oletusputken kautta.
- `send_with(mid)`: kietoo lisävälialohkekerroksen `Client::execute`:n ulkopuolelle.
- `into_request()`: jäsennää vain URL:n ja palauttaa `Request`:n, mikä helpottaa mukautettujen palveluiden koostamista.

`Response` paljastaa:

- `status()`: `StatusCode`, josta voidaan lukea `as_u16()` ja `reason()` sekä tarkistaa luokka `is_success()` / `is_bodyless()` -metodeilla.
- `header(name)`: etsii nimen perusteella ensimmäisen kentän, kirjainkoko ei ole merkityksellinen.
- `header_li()`: palauttaa nollakohtaisen allokaation iteratorin, joka käy läpi kaikki kentät lähetysjärjestyksessä.
- `chunk_managed()`: palauttaa seuraavan `LocalBuf`-palan ja lopussa `None`:n.
- `into_buf()`: kokoaa jäljellä olevan vastauskappaleen yhdeksi `LocalBuf`-puskuriksi. Oletusarvoisesti asiakkaan vastaus sisältää jo koko kappaleen, joten sen `into_buf()` palauttaa puskurin synkronisesti ilman `Result`-kääreitä.
- `json::<T>()`: dekoodaa jäljelle jääneen vastausruomisen JSON:ksi.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: lukee tai muuttaa dynaamisesti seuraavan vastauskappaleen vastaanoton joutilaana-oloajan aikakatkaisua.

Pyynnön kappaleen, metodin ja tilakoodin tyypit ovat vastaavasti `Body`, `Method`, `StatusCode` ja `HeaderPair`; `Method` ja `StatusCode` tulevat moduulista `hio_http_base::vocab` ja ovat samat kuin palvelimella. Laajennusmetodit tarkistetaan RFC 9110:n token-grammatikan mukaisesti `custom_method(name)`-toiminnolla, joka palauttaa metodivariantin ja alkuperäisen tokenin; rakentajan `method(name)` korvaa metodin suoraan.

## Välialohkeet

Välialohkeet perustuvat `AsyncFn`:ään: palvelu on mielivaltaista `AsyncFn(Request) -> Result<Response>`, välialohke on `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` yhdistää kumpikin, `Middleware` kietoo yhdistyksen jatkuvasti ja koko ketjussa ei ole dynaamista dispatchia.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Välialohkeet, jotka tarvitsevat asetusten säilyttämisen, toteutetaan `Mid`:llä: sen `run`-metodi käyttää sisäistä palvelua genertyyppiparametrina, jolloin apufunktiot eivät tarvitse mainita tiettyä palvelutyyppiä ja pysyvät täysin monoteettisina.

- `retry_mid(RetryCfg)`: yrittää uudelleen vain idempotentteja metodeja; oletusarvoisesti kaksi uudelleenyritystä. `RetryCfg` tukee `with_max_retry`, `with_delay` ja `with_backoff`-toimintoja, ja sisäänrakennettu arviointi kattaa `UnexpectedEof`-virheet, yhteyden nollaukset, katkenneet putket ja aikakatkaisut. Uudelleenlähetettämättömiä vastauskappaleita (esim. avoimia tiedostoja) ei yritetä uudelleen.
- `timeout_mid(Duration)`: yhden yrityksen aikaraja, aikakatkaisu palauttaa `ReqError::Timeout`.
- `header_mid(name, value)`: lisätään kenttä, jos se puuttuu.
- `bearer_auth_mid(token)`: lisätään `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` liittää alkuperäisen `AsyncFn`-välialohkeen, `Middleware::with_mid` liittää `Mid`:n rakennusfunktion, ja niitä voi yhdistää vuorotellen ketjumaisesti.

## Lankapituinen oletusasiakasohjelma

`install_default_client(client)` asettaa tietyn asiakasohjelman nykyiselle lankaan, `clear_default_client()` poistaa sen. Sen jälkeen vapaata funktioita voi kutsua suoraan ilman, että asiakasohjelmaa pitää pidellä eksplisiittisesti:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Vapaat funktiot sisältävät `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ja `request(method, url)`, jotka palauttavat `DefaultRequestBuilder`-tyypin; lähetyksen jälkeen saadaan `DefaultResponse`. Oletuskaista tallennetaan `thread_local! { LazyCell<RefCell<Option<...>>> }`-rakenteella, eikä muistia varata, kun sitä ei käytetä.

Tämä apopolku vaatii tietyn kuljettajan tyypin poiston, joten jokaisessa kutsussa laatitaan paikallinen future; tyypitetty `Client` ja koko välialohkeputki pysyvät laatimattomina. Jos asiakasohjelmaa ei ole asennettu, lähettäminen palauttaa `ReqError::NoDefaultClient`.

## Yhteysten uudelleenkäyttö ja protokollian neuvottelu

HTTP/1.1-yhteydet sijoitetaan sivustokohtaisesti `ConnPool`-pulaan. Kun vastauskappale on tyhjennetty kokonaan ja `keep-alive` on voimassa, käyttöoikeus palautetaan pulaan `mark_reusable`-toiminnolla; jos pyyntöotsikossa on `Connection: close`, yhteyttä ei palauteta pulaan vaikka vastaus ilmoittaisi pysyvästä yhteydestä, vaan se hylätään. Ennakolla hylätyt, protokollavirheiden tai aikakatkaisujen takia sulanneet yhteydet suljetaan välittömästi. Suorittimella toimiva 1 Hz:n puhdistushook poistaa vanhentuneet vapaat yhteydet; `Client::idle_conn_cnt()` ja `idle_site_cnt()` avulla voidaan tarkkailla pulan tilaa. `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ja `driver` ovat muita havainnointipisteitä.

HTTP/2-yhteydet tallennetaan sivustokohtaisesti yksiytimen kartioon, ja samalla yhteydellä olevat useat pyynnöt hallitsevat kukin omaa `H2Stream`-instanssia. Kun yhteys vastaanottaa `GOAWAY`-viestin, siirto epäonnistuu tai yhteys suljetaan, seuraava haku poistaa sen ja luo uuden tarvittaessa. Kartiossa on sivustokohtainen enimmäismäärä, ja kun raja ylittyy, käytöstä poistetaan ensin käytöstä poistettavat yhteydet. Samanaikaisten virtauksien lukumäärä lasketaan RFC 9113 §5.1.2:n mukaisesti rekisteröityjä virtauksia: virtaukset, joihin on jo lähetetty `END_STREAM`, lasketaan edelleen puolisuljettuina (half-closed) ja varaus vastaavan osapuolen kiintiota, kunnes myös vastausvirtaus on päättynyt. `1xx`-väli- vastaukset hylätään eivätkä ne vaikuta samanaikaisten virtauksien enimmäismäärään; `END_STREAM`-viestin sisältävät `1xx`-vastaukset ja yli kahdeksan `1xx`-vastauksen sarja käsitellään virtausvirheenä ja nollataan. `te` välitetään vain, jos sen arvo on `trailers`; muut yhteyteen liittyvät kentät eivät siirry linjalle. Suljetulle virtaukselle myöhässä saapuvat `DATA`-kehykset lasketaan edelleen yhteyden ikkunamäärään, ja niiden kiintiö palautetaan normaalin vastaanottopolun tapaan puolen ikkunan erissä ilman, että `WINDOW_UPDATE`-kehyksiä lisätään kehyksen kerrallaan.

Protokollian valinnassa:

- Avoin muoto + `H2PriorKnowledge`: jaetaan `TcpStream` suoraan ja lähetetään HTTP/2-ennaltatieto.
- Avoin muoto + muu strategia: käytetään HTTP/1.1:ttä.
- TLS: TLS-handshaken jälkeen luetaan ALPN. Jos neuvottelu tuottaa `h2`-protokollan, TLS-virtaus jaetaan HTTP/2:een. Jos `H2PriorKnowledge` ei neuvottele `h2`-protokollaa, palautetaan suoraan protokollavirhe; muissa strategioissa palataan HTTP/1.1:een.

Jos URL:n isäntä on IPv4- tai IPv6-literali, yhteys luodaan suoraan ilman DNS-hakua; muut isännät käsitellään RFC 8305:n Happy Eyeballs v2:n mukaisesti: rinnakkainen AAAA- ja A-haku, perheiden välinen vaihteleva järjestys, jokainen 250 ms:n välinen seuraava yhteysyritys, ensimmäinen onnistuja voittaa ja peruuttaa loput. Minkään perheen hakukatkaisu tai tyhjys ei viivytä toista.

Uudelleenohjauksissa on oletuksena enintään 5 hyppyä, tuetaan koodit 301, 302, 303, 307, 308. 303 sekä 301/302:n ei-idempotentit pyynnöt muunnetaan `GET`:iksi ja pyyntöruomu hylätään, samoin kentät, jotka kuvaavat ruomua; 307/308 säilyttävät menetelmän ja uudelleen lähetettävän pyyntöruomun, ja jos ruomua ei voi uudelleen lähettää, vastaus palautetaan sellaisenaan. Relatiivinen `Location` yhdistetään RFC 3986:n mukaan, `#fragment`-kaltaiset fragmenttiksiin viittaukset säilyttävät nykyisen polun ja kyselymerkin, ja lähdettä ylittävät siirrot poistavat `authorization`, `cookie`, `proxy-authorization` ja vanhan `host`-kentän. Kun hyppyjen määrä on käytetty, palautetaan `ReqError::TooManyRedirect`; asettaessa `with_max_redirect` 0:llä ei seuraa uudelleenohjausta ja palautetaan suoraan `3xx`-vastaus.

## Tiedostorakenne

- `src/client/`: Asiakas, rakentaja, pyynnöt ja vastaukset, oletusasiakas sekä protokollan jako. Jaettu vastuutaiteiden mukaan: `mod.rs` (asiakasydin ja protokollan jako), `builder.rs` (asiakkaan strategiat ja TLS-asetukset), `h2_pool.rs` (moniplexointiyhteyden taulu ja välitön puhdistus), `request.rs` (pyyntömalli ja rakentaja), `response.rs` (vastauksen otsakkeet ja virtausvastausruuma), `conn.rs` (siirto ja yhteyden vuokra), `redirect.rs` (uudelleenohjauksen toisto), `default.rs` (lankalokaali oletusasiakas).
- `src/mid.rs`: `AsyncFn`-välialohkeet, `Next`, `pipe`, `Middleware` sekä uudelleenyritys, aikakatkaisu ja tunnisteiden lisäys.
- `src/auth.rs`: URL-jäsennys ja 24 tavun inline-authority.
- `src/pool/`: Sivukohtaisesti ja kokonaismäärällä hallittu välitön yhteydenpörssi ja uudelleenpalautuksen koukut, jaettu: `mod.rs` (strategia), `inner.rs` (sivutaulu ja LRU-pino), `lease.rs` (pörssikahva ja vuokra), `reclaim.rs` (uudelleenpalautuksen koukut).
- `src/h1/`: HTTP/1.1-otsakeiden katselu, palatettujen lukeminen ja pyynnön koodaus, jaettu: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; yleinen kielioppi ja lukuvälinne tulevat `hio_http1`:stä, `scan.rs` sisältää vain HTTP/1.1:n erikoistuneen ohuen kääreen.
- `src/h2/`: HTTP/2-asiakkaan moniplexointi, kaksisuuntainen liikennehallinta, virtien tilakone ja yhteyden portti, jaettu: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; palkkien koodaus ja vakiot tulevat `hio_h2::frame`:stä.
- `src/error.rs`: yhtenäinen `ReqError`, riippuvuuskirjastojen virheet lähetetään läpinäkyvästi.
- `tests/client.rs`: HTTP/1.1, HTTP/2, tiedoston siirto, uudelleenohjaus, JSON, välialohkeet, oletusasiakasohjelma ja TLS - päästä päähän -testit.
- `tests/read_timeout.rs`: Lukuvälitön aikakatkaisu, hitaan virtauksen nollaus, ison ruuman katkaisu, uudelleenohjauksen periytyminen ja HTTP/2-moniplexoinnin zombie-yhteyden karkottaminen: tapausmäärittelyt.
- `tests/h1.rs`: HTTP/1.1-viestien skannaus ja otsakkeiden jäsennys: tapausmäärittelyt.
- `tests/h2.rs`: HPACK-koodaus/dekoodaus, kehyksen tilakone, virtauskontrolli, peruutus ja herättäminen - regressiokokeet.
- `tests/pool.rs`: Yhteydenpörssin vuokraukset, sivujen ylärajat ja uudelleenpalautus: tapausmäärittelyt.
- `tests/miri_mem.rs`: peruutus, puoli kehyksen uudelleenyritys, sadan virtauksen peruutus, palautus nollaan ja tuhden yhteyksen tiheyden tarkistus.

## Testaus

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`:n simulaatio-osa ajetaan Mirin Tree Borrows - ja tiukan lähteiden tarkistuksen alla; todellinen silmukointiosa luo 1 000 pysyvää yhteyttä Linuxissa ja macOS:ssa, tulostaa `ktls_cnt`:n, `user_tls_size`:n, `rss_delta_kb`:n ja `kb_per_conn`:n ja varmistaa, että kuvauksen lukumäärä palaa lähtökohtaan. Kun Linuxilla `ktls` on käytössä ja kerneli on lataamassa `tls`-moduulia, `ktls_cnt`:n tulisi olla 1000 ja `user_tls_size`:n 0; muuten siirrytään käyttäjätason TLS:iin, jossa yhteen yhteyteen kohdutta on alle 2 KB.

## Suorituskykyarviointi: yksityiskohtaiset tulokset

${ ./bench/detail.md }
