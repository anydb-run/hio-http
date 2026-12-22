# hio_req

„hio" sijos lokalus HTTP klientas.

Jis URL, jungčių telkinį, HTTP/1.1 pranešimus, HTTP/2 multipleksavimą, HPACK, DNS, TLS ir JSON išdėsto viename sluoksnyje, tačiau visi komponentai yra nepriklausomi vienas nuo kito: kiekviena jungtis priklauso tik vienam branduoliui, būseną valdo `Rc`, `RefCell` ir `Cell`, o kritiniame vykdymo kelyje nėra nei užraktų, nei atominių operacijų.

Virkšutiniame sluoksnyje galima, kaip ir įprastame kliente, rašyti `get`, `post` ir `.await`, o apatiniame vis tiek pakartotinai naudojamas vieno branduolio jungčių telkinys ir multipleksuojamos jungtys; tarpinės programos komponuojamos naudojant Rust 2024 `AsyncFn`, visa grandinė kompiliavimo metu monomorfizuojama ir nesukuriamas joks `Box<dyn ...>`.

## Našumo vertinimas

${ ./bench.md }

## Pagrindinės savybės

- Vieno branduolio režimas be užraktų: jungčių telkinys, srautų lentelė ir srauto valdymo langai modeliuojami pagal gijos nuosavybę ir nėra dalijamasi tarp branduolių.
- Jungčių pakartotinis naudojimas: HTTP/1.1 laisvos jungtys tvarkomos pagal svetainę ir, visiškai nuskaičius `keep-alive` atsaką, automatiškai grąžinamos į telkinį; HTTP/2 jungtys nuolat laikomos kiekvienai svetainei ir pakartotinai naudojamos.
- Automatinis protokolo suderinimas: TLS pagal `AlpnPolicy` siūlo `h2` ir `http/1.1`, o po rankos paspaudimo pagal `alpn_protocol` parenkama multipleksuojama arba pranešimais grindžiama jungtis; nešifruotoje jungtyje galima tiesiogiai naudoti HTTP/2 išankstinio žinojimo režimą.
- Įkėlimas be kopijavimo: `.body_file(file, offset, len)` nešifruotose jungtyse arba jungtyse su branduolio perimtu TLS apdorojimu naudoja `send_file`; vartotojo erdvės TLS atveju automatiškai grįžtama prie šifruoto skaitymo ir rašymo, niekada neapeinant įrašų apsaugos.
- Gavimas be kopijavimo: HTTP/2 `chunk_managed` tiesiogiai grąžina telkinyje laikomus kadro fragmentus; HTTP/1.1 vieną kartą nukopijuoja iš jungties skaitymo lango ir nedelsdamas grąžina langą.
- Monomorfizuotos tarpinės programos: `AsyncFn`, `Next`, `pipe` ir `Middleware` sudaro vamzdyną be dinaminio įpakavimo, o pakartojimai, laiko limitai ir autentifikavimo antraštės kompiliavimo metu įterpiami tiesiogiai.
- Griežta pranešimų apsauga: atmetamos užklausos su prieštaraujančiomis `Content-Length` reikšmėmis, `Transfer-Encoding` kartu su `Content-Length`, obs-fold ir kitomis užklausų kontrabandos grėsmėmis.
- Pasirenkamas JSON palaikymas: `sonic-rs` įtraukiamas tik įjungus `json` funkciją, o numatytojoje kompilacijoje JSON priklausomybių nėra.
- Prieinamumo derinimas ir srautinis išpakavimas pagal nutylėjimą: jei kviečiantysis neaiškiai nenurodo `accept-encoding` ir nenaudoja `Range`/`HEAD`, automatiškai siunčiama `zstd, br, gzip`; atsakymo kūnas nuosekliai dekoduojamas per `chunk_managed`, `into_buf` ir `json`. Nustačius `auto_decompress(false)`, išlaikomi originalūs suglaudinti baitai, o nepavykus išpakuoti jungtis sugadinama ir negrąžinama į baseiną. Funkcija `compress` pagal nutylėjimą įjungta.

## Naudojimas ir sąsajos

Šis pavyzdys atitinka `examples/req_basic.rs`: deterministiniame imitaciniame serverio sluoksnyje paleidžiamas nuolatinį ryšį palaikantis serveris ir nuosekliai demonstruojamos pakartojimų tarpinė programa, autentifikavimo antraštės tarpinė programa, gijai lokalūs `get`/`post` ir `into_buf`.

```rust
//! HTTP/1.1 demonstracija, veikianti deterministiniame imitaciniame serverio sluoksnyje.
//!
//! Programa pirmiausia procese paleidžia nuolatinį ryšį palaikantį serverį ir tyčia nutraukia pirmąjį atsaką, kad pakartojimų tarpinė programa turėtų ką veikti,
//! o tada užklausas siunčia tiek per tipizuotą klientą, tiek per gijai lokalias patogumo funkcijas.
//! Niekada nenaudojami tikri lizdai, todėl programa bet kurioje platformoje iškart įvykdoma iki galo.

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

/// Didžiausias baitų skaičius, kurį demonstracinis serveris gali perskaityti vienu kartu.
const READ_CHUNK: usize = 4096;

/// Atsako turinys, kurį serveris grąžina, kai jungtis veikia normaliai.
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

    // Pirmosios užklausos atsakas nutraukiamas; pakartojimų tarpinė programa atidaro kitą jungtį ir užklausa pavyksta.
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

    // Antraščių tarpinė programa įprastai užklausai įterpia lauką.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Patogumo kelyje naudojamas gijai lokalus numatytasis klientas.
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

    // Tarpinės programos konstruktorius yra paprasta reikšmė; šioje eilutėje tik parodoma, kaip antraštės pagalbinę reikšmę sukurti neturint kliento.
    let _mid = header_mid("x-example", "value");
  });
}

/// Tęsia baitų skaitymą ir rašymą į `buf`; pasiekus įvesties pabaigą grąžina `false`.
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

/// Nuskaito užklausos antraštę ir grąžina jos ilgį.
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

/// Aptarnauja nuolatinio ryšio užklausas; pirmasis atsakas tyčia nutraukiamas.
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

## Savybių valdymas

Pagal numatymą neįjungiama jokia pasirenkama priklausomybė.

- `json`: įjungia `sonic-rs` kodavimą ir dekodavimą, prideda `.json_body()`, `Response::json()` ir `DefaultResponse::json()`.
- `tls`: įjungia `hio_tls`, `rustls` ir `webpki-roots`, prideda HTTPS, įtaisytus „Mozilla" šakos sertifikatus, ALPN derinimą, `ClientBuilder::with_tls_cfg` ir `with_root_cert`.

kTLS neturi atskiros `hio_req` savybės: ją lemia priklausomybių grafikoje nurodytas `hio_tls/ktls`. `Client::ktls_conn_cnt()` ir `user_tls_size()` praneša apie neapkrautas jungtis.

Jas pagal poreikį įjunkite `Cargo.toml` priklausomybėse, pavyzdžiui, JSON ir TLS kartu: `features = ["json", "tls"]`.

## Klientas

`ClientBuilder::new(driver)` priima tvarkyklę, o sukūrus gaunamas klonuojamas `Client`. Klonavimas padidina nuorodų skaitliuką vienetu, o visi valdikliai naudoja bendrą jungčių telkinį, analizatorius ir TLS konfigūraciją.

`Client<D, C = SystemClock>` ir `ClientBuilder<D, C = SystemClock>` laikrodžiai yra generiniai parametrai, o pagal numatytuosius nustatymus naudojamas sistemos laikrodis.

Dažnai naudojama konfigūracija:

- `with_timeout(Duration)`: numatytoji visos užklausos laiko riba, kurią kiekvienai užklausai gali perrašyti `.timeout()`.
- `with_read_timeout(Duration)`: vieno skaitymo neaktyvumo riba, pagal numatytuosius nustatymus – `None`; apima TLS derinimą, atsakymo antraščių ir kūno dalimis gaunamų duomenų skaitymą. Kaskart gavus duomenų laikmatis automatiškai nulinamas, neaktyvios HTTP/2 jungtys automatiškai uždaromos ir pašalinamos, `.read_timeout()` gali pakeisti šią vertę konkrečiai užklausai.
- `with_pool_cfg(PoolCfg)`: laisvų jungčių skaičiaus ribos kiekvienai svetainei ir visame telkinyje bei jų laisvo buvimo trukmė.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` arba `H2PriorKnowledge`.
- `with_max_redirect(u32)`: numatytoji reikšmė – 5; nustačius 0 peradresavimai nesekami.
- `with_resolver(Resolver)`: pakeičia numatytąjį DNS skleidėją (pagal numatytuosius nustatymus sistemos DNS konfigūracija įkeliamas per `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: pakeičia neaktyvumo žymoms naudojamo laikrodžio tipą ir nustato konstruktorių laikrodžio parametrą į `C2`; testuose nurodomas imituojamas tvarkiklis.
- `with_tls_cfg(ClientConfig)`: naudoja kviestojo sukurta visiška `rustls` konfigūracija (pakeičia įtaisytus šakos sertifikatus); kuriant vis tiek pakeičiami `alpn_protocols` ir įjungiamas srauto raktų išgavimas.
- `with_root_cert(der)`: prie įtaisytų „Mozilla" šakos sertifikatų (`webpki-roots`) prideda vieną DER patikimumo inkarą.

Pagal numatytuosius nustatymus įjungti įtaisyti „Mozilla" šakos sertifikatai (`webpki-roots`), todėl tiesiogiai užklausant populiarių HTTPS svetainių papildomos konfigūracijos nereikia. Jei reikia naudoti savarankiškai pasirašytus arba privačius CA sertifikatus, galima pridėti patikimumo inkarą su `.with_root_cert(der)` arba visiškai pritaikyti konfigūraciją su `.with_tls_cfg(cfg)`.

```rust
// Tiesiogiai naudokite įtaisytus šakos sertifikatus prieigai prie viešųjų HTTPS svetainių; privačiam CA galite pridėti patikimumo inkarą su .with_root_cert(der)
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

`Client` teikia `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ir `request(method, url)`. Visi `RequestBuilder<'a, D, C>` metodai yra grandininiai, o URL ir laukai per `Cow` nurodo kviestojo įvestį:

- `header(name, value)`: prideda lauką, kurio pavadinimas paverčiamas mažosiomis raidėmis; pavadinimas ir vertė gali būti `&str` nuorodos, o jei laukų ne daugiau kaip 8, jie saugomi vietoje.
- `body_buf(impl IoBuf)`: nukopijuoja matomą prefiksą kaip atmintyje laikomą turinį.
- `body_local(LocalBuf)`: tiesiogiai perduoda atmintyje laikomą turinį, jo nebekopijuodama.
- `body_file(file, offset, len)`: failo intervalą naudoja kaip užklausos turinį.
- `timeout(Duration)`: perrašo šios užklausos laiko ribą.
- `read_timeout(Duration)`: pakeičia šios užklausos skaitymo neaktyvumo ribą.
- `json_body(&T)`: serializuoja į JSON turinį ir nustato turinio tipą.
- `send()`: siunčia numatytuoju vamzdynu.
- `send_with(mid)`: apgaubia `Client::execute` dar viena tarpine programa.
- `into_request()`: tik išanalizuoja URL ir grąžina `Request`, kad būtų patogu komponuoti pasirinktas paslaugas.

`Response` suteikia:

- `status()`: `StatusCode`, kurį galima perskaityti naudojant `as_u16()` ir `reason()`, taip pat patikrinti kategoriją su `is_success()` / `is_bodyless()`.
- `header(name)`: randa pirmą lauką pagal pavadinimą, nekreipdamas dėmesio į raidžių dydį.
- `header_li()`: grąžina be papildomos atminties skiriamos iteratorių, kuris eilės tvarka pereina visus laukus.
- `chunk_managed()`: grąžina kitą `LocalBuf` fragmentą, o pasibaigus – `None`.
- `into_buf()`: sukaupia likusį atsakymo kūną į vieną `LocalBuf`. Pagal numatytuosius nustatymus kliento atsakymas jau turi visą kūną, todėl `into_buf()` sinchroniškai grąžina buferį ir nebeapgaubia jo `Result`.
- `json::<T>()`: dekoduoja likusį atsako turinį kaip JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: perskaito arba dinamiškai pakeičia tolesnio atsakymo kūno gavimo neaktyvumo ribą.

Užklausos kūno, metodo ir statuso kodų tipai yra atitinkamai `Body`, `Method`, `StatusCode` ir `HeaderPair`; `Method` ir `StatusCode` kilę iš `hio_http_base::vocab` ir yra bendri su serveriu. Papildomi metodai tikrinami pagal RFC 9110 žetonų sintaksę naudojant `custom_method(name)`, kuris grąžina metodo variantą ir originalų žetoną; konstruktorius `method(name)` tiesiogiai pakeičia metodą.

## Tarpinės programos

Tarpinės programos grindžiamos `AsyncFn`: paslauga yra bet kokia `AsyncFn(Request) -> Result<Response>`, o tarpinė programa – `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` juos sujungia, o `Middleware` toliau apgaubia sujungimo rezultatą, todėl visoje grandinėje nėra dinaminio iškvietimo.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Tarpinėms programoms, kurioms reikia saugoti konfigūraciją, naudojamas `Mid`: jo `run` metodas vidinę paslaugą priima kaip bendrinį parametrą, todėl pagalbinėms funkcijoms nereikia įvardyti konkretaus paslaugos tipo ir viskas lieka visiškai monomorfizuota.

- `retry_mid(RetryCfg)`: perkelia tik idempotentines užklausas; pagal numatytuosius nustatymus perkeliamos du kartus. `RetryCfg` palaiko `with_max_retry`, `with_delay` ir `with_backoff`, o įtaisytas tikrinimas apima `UnexpectedEof`, jungties atnaujinimą, nutrūkusią jungtį ir laiko išteklių pasibaigimą. Užklausos, kurių kūno negalima atkurti (pvz., atidarytas failas), neperkeliamos.
- `timeout_mid(Duration)`: vieno bandymo laiko riba; viršijus ją grąžinama `ReqError::Timeout`.
- `header_mid(name, value)`: įterpia lauką, jei jo nėra.
- `bearer_auth_mid(token)`: įterpia `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` priima tiesioginę `AsyncFn` tarpinę programą, o `Middleware::with_mid` – `Mid` konstruktorių; abu būdai gali būti pakaitomis jungiami grandine.

## Gijai lokalus numatytasis klientas

`install_default_client(client)` įdiegia konkretų klientą dabartinėje gijoje, o `clear_default_client()` jį pašalina. Po to galima tiesiogiai kviesti laisvąsias funkcijas ir nereikia aiškiai turėti kliento:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Laisvosios funkcijos apima `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ir `request(method, url)`. Jos grąžina `DefaultRequestBuilder`, o išsiuntus gaunamas `DefaultResponse`. Numatytasis lizdas saugomas naudojant `thread_local! { LazyCell<RefCell<Option<...>>> }` ir neskiria atminties, kai nenaudojamas.

Šiame patogumo kelyje reikia panaikinti konkretų tvarkyklės tipą, todėl kiekvieno iškvietimo metu vienas lokalus asinchroninis objektas dinamiškai įpakuojamas; tipizuotas `Client` ir visas tarpinių programų vamzdynas lieka visiškai be dinaminio įpakavimo. Siunčiant neįdiegus kliento grąžinama `ReqError::NoDefaultClient`.

## Jungčių pakartotinis naudojimas ir protokolo suderinimas

HTTP/1.1 jungtys pagal svetaines talpinamos `ConnPool`. Kai atsakymo kūnas visiškai perskaitomas ir `keep-alive` galioja, nuomojama jungtis grąžinama į baseiną su `mark_reusable`; jei užklausos antraštėje nurodyta `Connection: close`, jungtis į baseiną negrąžinama net tada, kai atsakymas deklaruoja ilgalaikę jungtį – ji iškart atmetama, o dėl protokolo klaidos ar laiko išteklių pasibaigimo susidariusios jungtys tiesiogiai uždaromos. Vykdiklio 1 Hz valymo užduotis pašalina pasibaigusio galiojimo neaktyvias jungtis. Baseino būseną galima stebėti naudojant `Client::idle_conn_cnt()` ir `idle_site_cnt()`; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ir `driver` yra kiti stebėjimo taškai.

HTTP/2 jungtys pagal svetaines saugomos vieno branduolio žemėlapyje, o keli užklausimai per tą pačią jungtį turi po nepriklausomą `H2Stream`. Gavus `GOAWAY`, perduodant nepavykus ar jungčiai užsidarius, kitos paieškos metu ji pašalinama ir prireikus sukurta iš naujo; žemėlapyje nustatytas svetainių skaičiaus limitas, jį viršijus pirmiausia pašalinamos nepasiekiamos jungtys. Lygiagrečių srautų skaičius skaičiuojamas pagal RFC 9113 §5.1.2 įtraukus registruotus srautus: srautai, kuriems lokalai išsiųsta `END_STREAM`, vis dar laikomi half-closed ir užima priešingos pusės vietas tol, kol atsakymo kryptis taip pat baigiasi. Tarpiniai `1xx` atsakymai atmetami ir neįskaitomi į lygiagretumo limitą; `1xx` su `END_STREAM` bei daugiau nei 8 `1xx` traktuojami kaip srauto klaida ir sukelia atstatymą; `te` persiunčiama tik kai jos vertė – `trailers`, kiti su jungtimi susiję laukai į liniją nekeliami. Vėluojantys `DATA` per jau uždarytą srautą vis tiek įskaitomi į jungties langą, jų limitas, kaip ir įprasto priėmimo keliu, grąžinamas porcijomis per pusę lango ir nesustebina `WINDOW_UPDATE` po vieną kadro.

Renkantis protokolą:

- Nešifruota jungtis ir `H2PriorKnowledge`: `TcpStream` iškart padalijamas ir išsiunčiamas HTTP/2 išankstinio žinojimo pranešimas.
- Nešifruota jungtis ir kita strategija: naudojamas HTTP/1.1.
- TLS: užmezgus ryšį nuskaitomas ALPN. Susitarus dėl `h2`, TLS srautas suskaidomas ir perduodamas į HTTP/2; jei `H2PriorKnowledge` nesutaria dėl `h2`, grąžinama protokolo klaida, o taikant kitas strategijas grįžtama prie HTTP/1.1.

Jei URL pagrindinis kompiuteris yra IPv4 arba IPv6 literatūra, jungiamasi tiesiogiai ir DNS užklausa neatliekama; kiti pagrindiniai kompiuteriai apdorojami pagal RFC 8305 Happy Eyeballs v2: AAAA ir A užklausomis lygiagrečiai, rezultatai pakaitomis rikiuojami pagal adresų šeimas, kas 250 ms inicijuojama kita jungtis, pirmoji pavykusi jungtis laimi, o kiti bandymai atšaukiami. Vienos šeimos užklausos klaida ar tuščias rezultatas nesulaiko kitos šeimos.

Peradresavimai pagal numatymą ribojami 5 šuoliais ir palaikomi 301, 302, 303, 307, 308. 303 bei neidempotentinės 301/302 užklausos paverčiamos `GET`, jų turinys atmetamas, o jį aprašantys laukai pašalinami; 307/308 išsaugo metodą ir pakartotinai pateikiamą užklausos turinį, o jei jo pakartoti negalima, atsakas grąžinamas nepakeistas. Santykinis `Location` sujungiamas pagal RFC 3986, o tik fragmento nuorodos, tokios kaip `#fragment`, išsaugo dabartinį kelią ir užklausos eilutę; pereinant į kitą kilmę pašalinami `authorization`, `cookie`, `proxy-authorization` ir senasis `host` laukai. Išnaudojus šuolius grąžinama `ReqError::TooManyRedirect`; nustačius `with_max_redirect` reikšmę 0 peradresavimas nesekamas ir iškart grąžinamas `3xx` atsakas.

## Failų išdėstymas

- `src/client/`: klientas, konstruktoriai, užklausos ir atsakymai, numatytasis klientas bei protokolų paskirstymas. Pagal paskirtį suskirstyta į `mod.rs` (kliento branduolys ir protokolų paskirstymas), `builder.rs` (kliento strategijos ir TLS konfigūracija), `h2_pool.rs` (daugiakanalių ryšių lentelė ir nenaudojamų ryšių valymas), `request.rs` (užklausos modelis ir konstruktoriai), `response.rs` (atsakymo galvutės bei srautinis atsakymo kūnas), `conn.rs` (perdavimas ir ryšio nuoma), `redirect.rs` (persiuntimų pakartotinis siuntimas), `default.rs` (vietinis sričiai numatytasis klientas).
- `src/mid.rs`: `AsyncFn` tarpinės programos, `Next`, `pipe`, `Middleware`, pakartojimai, laiko limitai ir antraščių įterpimas.
- `src/auth.rs`: URL analizavimas ir 24 baitų tiesiogiai saugoma authority dalis.
- `src/pool/`: pagal svetainę ir bendrą skaičių valdomas nenaudojamų ryšių baseinas bei atkūrimo kabliukai, suskirstyti į `mod.rs` (strategija), `inner.rs` (svetainių lentelė ir LRU krūva), `lease.rs` (baseino valdikliai ir nuoma), `reclaim.rs` (atkūrimo kabliukai).
- `src/h1/`: HTTP/1.1 galvučių vaizdas, dalijimas gabalais, skaitymas ir užklausų kodavimas, suskirstyti į `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; bendroji gramatika ir skaitymo langas perimti iš `hio_http1`, o `scan.rs` išlaiko tik HTTP/1.1 pritaikytą ploną apvalkalą.
- `src/h2/`: HTTP/2 kliento daugiakanalė komunikacija, abipusis srauto valdymas, srautų būsenos mašina ir ryšio įėjimas, suskirstyti į `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; kadrų kodavimas ir dekodavimas bei konstantos perimti iš `hio_h2::frame`.
- `src/error.rs`: vieninga `ReqError` klaida, o priklausomybių klaidos perduodamos skaidriai.
- `tests/client.rs`: HTTP/1.1, HTTP/2, failų įkėlimo, peradresavimo, JSON, tarpinių programų, numatytojo kliento ir TLS testai nuo pradžios iki galo.
- `tests/read_timeout.rs`: skaitymo neaktyvumo laiko limito, lėtų srautų iš naujo paleidimo, didelio kūno apkarpymo, persiuntimų paveldėjimo ir HTTP/2 daugiakanalių ryšių užstrigusių ryšių pašalinimo testai.
- `tests/h1.rs`: HTTP/1.1 pranešimų skenavimo ir galvučių analizavimo testai.
- `tests/h2.rs`: HPACK kodavimo ir dekodavimo, kadrų būsenų automato, srauto valdymo, atšaukimo ir pažadinimo regresiniai testai.
- `tests/pool.rs`: ryšio baseino nuomos, svetainių skaičiaus ribos ir atkūrimo testai.
- `tests/miri_mem.rs`: atšaukimo, dalinių paketų pakartojimo, šimto srautų atšaukimo, atlaisvinimo iki nulio ir tūkstančio jungčių tankio auditai.

## Testavimas

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` modeliavimo dalis vykdoma naudojant Miri Tree Borrows ir griežtą kilmės kontrolę; realiojoje grįžtamojo ryšio dalyje Linux ir macOS sukuriamos tūkstantis nuolatinio ryšio jungčių, išspausdinami `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ir `kb_per_conn`, taip pat tikrinama, ar deskriptorių skaičius grįžta į pradinę reikšmę. Linux įjungus `ktls` ir branduoliui įkėlus `tls` modulį, `ktls_cnt` turi būti 1000, o `user_tls_size` – 0; kitaip grįžtama į vartotojo erdvės TLS ir kiekviena jungtis naudoja mažiau nei 2 KB.

## Išsamios našumo vertinimo detalės

${ ./bench/detail.md }
