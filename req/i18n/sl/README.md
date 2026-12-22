# hio_req

Vlakno-localni HTTP odjemalec za hio.

Združi URL, bazen povezav, HTTP/1.1 sporocila, HTTP/2 večkanalsko multipleksiranje, HPACK, DNS, TLS in JSON na isti ravni, vsaka komponenta pa je med seboj neodvisna: vsaka povezava pripada le enemu jedru, stanje pa upravljajo `Rc`, `RefCell` in `Cell`; vroča pot nima zaklepov niti atomskih operacij.

Zgornja plast lahko piše `get`, `post` in `.await` podobno kot običajni klienti, spodnja pa še vedno ponovno uporablja bazen povezav za eno jedro in večkanalske povezave; posredniki se sestavljajo iz `AsyncFn` iz Rusta 2024, celotna veriga se v fazi prevajanja monomorfizira in ne ustvari `Box<dyn ...>`.

## Merjenje zmogljivosti

${ ./bench.md }

## Glavne značilnosti

- Enoredno, brez zaklepov: bazen povezav, tabela tokov in okna pretoka so modelirani po lastništvu niti se ne delijo med jedri.
- Ponovna uporaba povezav: prazne HTTP/1.1 povezave se po spletnem mestu predelajo, `keep-alive` odzivi se po praznjenju samodejno vrnejo v bazen; HTTP/2 povezave po spletnem mestu ostanejo stalno in se ponovno uporabljajo.
- Samodejno pogajanje o protokolu: TLS prek `AlpnPolicy` ponudi `h2` in `http/1.1`, po roki se po `alpn_protocol` izbere večkanalska ali sporocilna povezava; v nesifriranem načinu se lahko neposredno uporabi HTTP/2 predznanje.
- Brez kopiranja pri nalaganju: `.body_file(file, offset, len)` na nesifriranih ali jedrnih povezavah (prenos v jedro) gre prek `send_file`; na uporabniškem TLS se samodejno umakne v šifrirano branje in pisanje ter nikoli ne obide varnosti zapisov.
- Brez kopiranja pri prejemu: `chunk_managed` za HTTP/2 neposredno vrne bazirane okvirne komade; HTTP/1.1 iz okna za branje iz povezave kopira en del in takoj vrne okno.
- Monomorfizirani posredniki: `AsyncFn`, `Next`, `pipe` in `Middleware` sestavljajo cev brez pakiranja v škatlo; ponovni poskusi, časovne omejitve in avtorizacijske glave se v fazi prevajanja vgradijo.
- Strogo varovanje sporocil: konfliktne `Content-Length`, soobstoječi `Transfer-Encoding` in `Content-Length`, obs-fold ter druga tveganja za ugrabitev zahtev se zavrnejo.
- Izbirni JSON: `sonic-rs` se uvede samo ob vklopljenosti funkcije `json`; privzeta gradnja nima odvisnosti do JSON.
- Privzeto soglasje o vsebini in pretočno razšifriranje: ko klicatelj ne eksplicitno navede `accept-encoding` in ne uporabi `Range`/`HEAD`, se samodejno pošlje `zstd, br, gzip`; vsebina odziva se postopno dekodira v `chunk_managed`, `into_buf` in `json`. `auto_decompress(false)` ohrani izvorne komprimirane bajte, neuspešno razšifriranje pa onesposobi povezavo, namesto da bi jo vrnila v pulj. Značilnost `compress` je privzeto omogočena.

## Uporaba in vmesniki

Spodnji primer ustreza `examples/req_basic.rs`; na determinističnem simulacijskem backendu zagoni keep-alive strežnik in zaporedno demostrira posrednika za ponovni poskusi, posrednika za avtorizacijsko glavo, nitno lokalni `get`/`post` in `into_buf`.

```rust
//! HTTP/1.1 demo na determinističnem simulacijskem backendu.
//!
//! Program najprej v notranjosti procesa zagoni keep-alive strežnik, namerno prekine prvi odgovor, da posrednik za ponovni poskusi ima delo,
//! nato ločeno pošlje zahteve prek tipiranega klienta in nitno lokalnih funkcij za hitrost.
//! Čez celotno pot ne dotakne pravih vtičnic, zato na katerem koli operacijskem sistemu takoj konča.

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

/// Največje število bajtov, ki jih demo strežnik prebere ob enkratnem branju.
const READ_CHUNK: usize = 4096;

/// Telo odgovora, ki ga strežnik vrne po uspešni povezavi.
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

    // Prva zahteva naleti na prekinjen odgovor; posrednik za ponovni poskusi odpre drugo povezavo in uspešno zaključi.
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

    // Glavni posrednik vpiše polje v običajno zahtevo.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Hitra pot uporablja nitno lokalni privzeti klient.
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

    // Konstruktorske funkcije posrednikov so le običajne vrednosti; ta vrstica samo pokaže, da lahko zgradiš pomožno vrednost glave brez držanja klienta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Nadaljuj brati dodatne bajte v `buf`, ob koncu vhoda vrne `false`.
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

/// Prebere eno zahtevno glavo in vrne njeno dolžino.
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

/// Obreži keep-alive zahtevo; prvi odgovor je namerno prekinjen.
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

## Nadzor funkcionalnosti

Privzeto nobena izbirna odvisnost ni vklopljena.

- `json`: vklopi `sonic-rs` kodiranje in razkodiranje, doda `.json_body()`, `Response::json()` in `DefaultResponse::json()`.
- `tls`: omogoči `hio_tls`, `rustls` in `webpki-roots`, doda HTTPS, vgrajene Mozilline korenske certifikate, usklajevanje ALPN ter `ClientBuilder::with_tls_cfg` in `with_root_cert`.

kTLS nima samostojne funkcionalnosti `hio_req`: to določa `hio_tls/ktls` v grafu odvisnosti. `Client::ktls_conn_cnt()` in `user_tls_size()` poročata o razbremenitvi prostih povezav.

V odvisnostih v `Cargo.toml` po potrebi vklopi, npr. hkrati JSON in TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` spreme gonilnik; po gradnji dobimo klonabilen `Client`. Kloniranje samo enkrat poveča število referenc, vse roke pa delijo bazen povezav, analizator in TLS nastavitev.

Ura pri `Client<D, C = SystemClock>` in `ClientBuilder<D, C = SystemClock>` je generični parameter; privzeto se uporablja sistemska ura.

Pogoste nastavitve:

- `with_timeout(Duration)`: privzeti rok za celotno zahtevo; `.timeout()` ga lahko za posamezno zahtevo prekine.
- `with_read_timeout(Duration)`: časovni prag neaktivnosti za enkratno branje, privzeto `None`; velja za TLS ročico, prejem glave odziva in odzivnega telesa po delih. Po vsakem prejetem podatku se samodejno ponastavi, neaktivne povezave HTTP/2 se samodejno zaprejo in odstranijo. `.read_timeout()` lahko prag nadomesti za posamezno zahtevo.
- `with_pool_cfg(PoolCfg)`: zgornja meja praznih povezav po spletnem mestu in v celoti ter čas preživetja praznih povezav.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ali `H2PriorKnowledge`.
- `with_max_redirect(u32)`: privzeto 5; ob nastavitvi na 0 ne sledi preusmeritvam.
- `with_resolver(Resolver)`: nadomesti privzeti DNS razčlenjevalnik (privzeto naloži sistemsko konfiguracijo DNS prek `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: nadomesti uro, ki se uporablja za časovne žige neaktivnosti, in spremení urarni parameter graditelja v `C2`; v determinističnih testih podajte simulirani gonilnik.
- `with_tls_cfg(ClientConfig)`: uporabi polno konfiguracijo rustls, ki jo pripravi klicatelj (in nadomesti vgrajene korenske certifikate); med gradnjo se še vedno nadomestijo `alpn_protocols` in omogoči izpeljava ključev prometa.
- `with_root_cert(der)`: vgrajenim Mozillinim korenskim certifikatom (`webpki-roots`) doda en zaupanja vreden sidrni točki v DER formatu.

Privzeto so omogočene vgrajene Mozilline korenske certifikate (`webpki-roots`), zato običajnih HTTPS-storitev ne potrebujete dodatno konfigurirati za neposredne zahteve. Če potrebujete samopodpisani certifikat ali zasebno CA, lahko z `.with_root_cert(der)` dodate zaupanja vreden sidrni točki ali z `.with_tls_cfg(cfg)` konfiguracijo povsem prilagodite.

```rust
// Neposredno dostop do javnih HTTPS-storitev z vgrajenimi korenskimi certifikati; za zasebno CA lahko dodatno pokličete .with_root_cert(der) in dodate zaupanja vreden sidrni točki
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

`Client` zagotavlja `get`, `post`, `put`, `delete`, `head`, `patch`, `options` in `request(method, url)`. Metode `RequestBuilder<'a, D, C>` so verigljive; URL-ji in polja z `Cow` izposojajo vhode klicatelja:

- `header(name, value)`: doda polje, pri čemer se imena standardno pretvorijo v male črke; imena in vrednosti lahko izposojajo `&str`, do 8 polj pa se shranijo inline.
- `body_buf(impl IoBuf)`: kopira viden predpona v pomnilniško telo.
- `body_local(LocalBuf)`: neposredno odda pomnilniško telo brez dodatne kopije.
- `body_file(file, offset, len)`: uporabi datotečni interval kot telo zahteve.
- `timeout(Duration)`: prekine rok za to zahtevo.
- `read_timeout(Duration)`: nadomesti časovni prag neaktivnosti za branje pri tej zahtevi.
- `json_body(&T)`: serializira v JSON telo in nastavi vsebno vrsto.
- `send()`: pošlje prek privzetega cevovoda.
- `send_with(mid)`: na zunanji strani `Client::execute` obdela še eno plast posrednika.
- `into_request()`: samo analizira URL in vrne `Request`, kar omogoča prilagojeno sestavo storitev.

`Response` razkriva:

- `status()`: `StatusCode`, ki ga je mogoče prebrati z `as_u16()` in `reason()`, kategorijo pa določite s `is_success()` / `is_bodyless()`.
- `header(name)`: po imenu poišče prvo polje, neobčutljivo do velikosti.
- `header_li()`: vrne iterater brez alokacije, ki prehaja po vseh poljih v vrstnem redu.
- `chunk_managed()`: vrne naslednji `LocalBuf` komad, ob koncu vrne `None`.
- `into_buf()`: preostanek odzivnega telesa združi v en `LocalBuf`. Privzeti odgovor odjemalca že drži celotno odzivno telo, zato `into_buf()` sinhrono vrne predpomnilnik in ne ovije več v `Result`.
- `json::<T>()`: preostalo telo odgovora razkodira v JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: prebereta oziroma dinamično prilagodita časovni prag neaktivnosti za nadaljnji prejem odzivnega telesa.

Vrste za odzivno telo, metodo, statusno kodo in par glav so `Body`, `Method`, `StatusCode` oziroma `HeaderPair`; `Method` in `StatusCode` izhajata iz `hio_http_base::vocab` ter se skupaj uporabljata na strežniku. Razširitvene metode se z `custom_method(name)` preverijo glede na sintakso tokenov iz RFC 9110 in vrnejo različico metode ter izvorni token; `method(name)` v graditelju metodo neposredno nadomesti.

## Posredniki

Posredniki temeljijo na `AsyncFn`: storitev je poljuben `AsyncFn(Request) -> Result<Response>`, posrednik pa `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` sestavi oba, `Middleware` pa sestavljen rezultat nadalje obdela; celotna veriga nima dinamične distribucije.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Posredniki, ki zahtevajo shranjeno nastavitev, uporabijo `Mid`: njegova metoda `run` vzame notranjo storitev kot splošni parameter, zato pomožne funkcije ne imenujejo specifične vrste storitve in ostanejo popolnoma monomorfni.

- `retry_mid(RetryCfg)`: ponovno poskusi samo z idempotentnimi metodami; privzeto ponovi dvakrat. `RetryCfg` podpira `with_max_retry`, `with_delay` in `with_backoff`, vgrajeno pa prepozna `UnexpectedEof`, ponovno vzpostavitev povezave, prekinitve cevi in časovne preteke. Zahtev, katerih odzivnega telesa ni mogoče ponovno poslati (npr. odprta datoteka), ne ponovi.
- `timeout_mid(Duration)`: rok za en sam poskus; ob izteku vrne `ReqError::Timeout`.
- `header_mid(name, value)`: vpiše polje, če ga ni.
- `bearer_auth_mid(token)`: vpiše `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` vpove izvirni `AsyncFn` posrednik, `Middleware::with_mid` pa `Mid` konstruktor; oba se lahko verižno menjata.

## Nitno lokalni privzeti klient

`install_default_client(client)` namesti specifičnega klienta v trenutno nit, `clear_default_client()` ga počisti. Nato je mogoče neposredno klicati proste funkcije brez eksplicitnega držanja klienta:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Svobodne funkcije vključujejo `get`, `post`, `put`, `delete`, `head`, `patch`, `options` in `request(method, url)`; vrnejo `DefaultRequestBuilder`, po pošiljanju pa dobite `DefaultResponse`. Privzeti utori se hranijo z `thread_local! { LazyCell<RefCell<Option<...>>> }` in ne alokirajo, kadar niso v uporabi.

Ta hitra pot mora izbrisati specifično vrsto gonilnika, zato vsak klic zapakoti eno lokalno prihodnjo; tipirani `Client` in celotna cevovod posrednikov ostanejo brez pakiranja v škatlo. Ko klient ni nameščen, pošiljanje vrne `ReqError::NoDefaultClient`.

## Ponovna uporaba povezav in pogajanje o protokolu

Povezave HTTP/1.1 se glede na gostitelja shranjujejo v `ConnPool`. Ko je odzivno telo popolnoma izpraznjeno in je `keep-alive` še veljaven, se najem z `mark_reusable` vrne v pulj. Če glava zahteve vsebuje `Connection: close`, povezava ne vstopi v pulj niti, če odziv navaja trajno povezavo; vnaprej zavrnjene, protokolsko neveljavne ali časovno pretekle povezave se neposredno zaprejo. Kavelj za čiščenje z 1 Hz na izvajalcu odstrani zastarele proste povezave. Stanje pulja lahko spremljate z `Client::idle_conn_cnt()` in `idle_site_cnt()`, preostale opazovalne točke pa so `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` in `driver`.

Povezave HTTP/2 se glede na domeno shranjujejo v preslikavi na eno jedro; več zahtevkov na isti povezavi vsak obdrži svoj neodvisen `H2Stream`. Ko povezava prejme `GOAWAY`, se prenos ne uspešno konča ali se zapre, jo bo naslednje iskanje odstranilo in po potrebi ustvarilo novo; preslikava ima zgornjo mejo števila domen, ob prekoračitvi pa se najprej odstranijo neuporabne povezave. Število sočasnih tokov se šteje v skladu s specifikacijo RFC 9113 §5.1.2: lokalno že poslani tokovi z `END_STREAM` se še vedno štejejo kot polzaprti in zasedajo nasprotnikova mesta, dokler se tudi smer odziva ne konča. Vmesni odzivi `1xx` se zavrnejo in se ne upoštevajo pri zgornji meji sočasnosti; `1xx` z `END_STREAM` in več kot osem odzivov `1xx` povzročijo ponastavitev zaradi napake v toku. `te` se posreduje le, če je njegova vrednost `trailers`; ostala polja, povezana s povezavo, se ne oddajajo. Pozni `DATA` na že zaprtih tokovih se še vedno upoštevajo v oknu povezave, njihova kvota pa se, podobno kot na običajni poti sprejemanja, vrača v skupinah po pol okna, ne da bi se s posameznimi okvirji povečeval `WINDOW_UPDATE`.

Ob izbiri protokola:

- Nesifrirano z `H2PriorKnowledge`: neposredno razdeli `TcpStream` in pošlje HTTP/2 predznanje.
- Nesifrirano z drugo politiko: uporabi HTTP/1.1.
- TLS: po ročnem stisku se prebere ALPN; če se uskladi `h2`, se TLS tok razdeli in preide v HTTP/2. Če `H2PriorKnowledge` ne uskladi `h2`, se neposredno vrne napaka protokola, druge strategije pa se vrnejo k HTTP/1.1.

Če je gostitelj URL IPv4 ali IPv6 besedilo, se neposredno poveže brez DNS iskanja; drugi gostitelji se obdelujejo po RFC 8305 Happy Eyeballs v2: vzporedno iskanje AAAA in A, vrstno razporejanje po družini, vsakih 250 milisekund poskusi naslednjo povezavo, prvi uspešen zmaga in prekine ostale poskuse. Neuspeh ali prazno iskanje ene družine ne zadrži druge.

Preusmeritve privzeto največ 5 skokov, podpira 301, 302, 303, 307 in 308. Neidempotentne zahteve pri 303 ter 301/302 se pretvorijo v `GET` in zahtevno telo se zavrže, hkrati se izbrišejo polja, ki opisujejo to telo; 307/308 ohranita metodo in ponovno predajljivo telo, ko pa ni mogoče ponovno predati, se odgovor vrne nespremenjen. Relativni `Location` se združi po RFC 3986; samo-segmentna sklica kot `#fragment` ohranita trenutno pot in vrstni niz povpraševanja, preusmeritve med viri pa izbrišejo `authorization`, `cookie`, `proxy-authorization` in staro polje `host`. Ko so skoki izčrpani, se vrne `ReqError::TooManyRedirect`; če je `with_max_redirect` nastavljen na 0, se ne sledi in se neposredno vrne odgovor `3xx`.

## Postavitev datotek

- `src/client/`: odjemalec, graditelj, zahtevki in odgovori, privzeti odjemalec in razdeljevanje protokolov. Po odgovornostih razdeljen v `mod.rs` (jedro odjemalca in razdeljevanje protokolov), `builder.rs` (strategije odjemalca in konfiguracija TLS), `h2_pool.rs` (tabela multipleksiranih povezav in čiščenje prostih povezav), `request.rs` (model zahtevka in graditelj), `response.rs` (glave odgovora in pretočno telo odgovora), `conn.rs` (prenos in najem povezav), `redirect.rs` (ponovna izvedba preusmeritev), `default.rs` (privzeti odjemalec, vezan na vlakno).
- `src/mid.rs`: `AsyncFn` posredniki, `Next`, `pipe`, `Middleware` ter ponovni poskusi, časovne omejitve in vnos glav.
- `src/auth.rs`: analiza URL in 24-bajtno vgrajen authority.
- `src/pool/`: prosta povezovna mreža in kavlji za ponovno uporabo, nadzorovana po gostiteljih in skupnem številu; razdeljena v `mod.rs` (strategije), `inner.rs` (tabela gostiteljev in LRU kup), `lease.rs` (ročki mreže in najem), `reclaim.rs` (kavlji za ponovno uporabo).
- `src/h1/`: pogled na glave HTTP/1.1, deljeno branje in kodiranje zahtevkov; razdeljena v `scan.rs`, `head.rs`, `conn.rs` in `encode.rs`; splošna slovnica in okno za branje izvirata iz `hio_http1`, `scan.rs` pa ohranja le tanko ovojnico, prilagojeno za HTTP/1.1.
- `src/h2/`: HTTP/2 odjemalec z multipleksiranjem, dvosmernim nadzorom pretoka, stanjsko avtomatsko upravljanjem tokov in vhodno točko za povezavo; razdeljena v `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` in `stream.rs`; kodiranje in dekodiranje okvirjev ter konstante izvirajo iz `hio_h2::frame`.
- `src/error.rs`: jedinstven `ReqError`, napake odvisnosti se prozorno posredujejo.
- `tests/client.rs`: primeri HTTP/1.1, HTTP/2, datotečno nalaganje, preusmeritve, JSON, posredniki, privzeti klient in TLS od konca do konca.
- `tests/read_timeout.rs`: primeri preizkusa časa brez dejavnosti pri branju, ponastavitve počasnih tokov, skrajševanja velikih teles, dedovanja preusmeritev in odstranjevanja okuženih povezav zaradi HTTP/2 multipleksiranja.
- `tests/h1.rs`: primeri preizkusa skeniranja sporočil in razčlenjevanja glav HTTP/1.1.
- `tests/h2.rs`: regresijski primeri za HPACK kodiranje in razkodovanje, okvirni samodejnik, upravljanje pretoka, preklic in zbujanje.
- `tests/pool.rs`: primeri preizkusa najema povezav, zgornje meje gostiteljev in ponovne uporabe v mreži povezav.
- `tests/miri_mem.rs`: preklic, ponovni poskusi delnih paketov, preklic sto tokov, predelava do nič in revizija gostote tisoč povezav.

## Testiranje

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simulacijski del `tests/miri_mem.rs` se izvaja pod Miri Tree Borrows in strogim preverjanjem izvora; pravi zanka del na Linux in macOS vzpostavi tisoč keep-alive povezav, natisne `ktls_cnt`, `user_tls_size`, `rss_delta_kb` in `kb_per_conn` ter preveri, da se število opisovalcev vrne na izhodišče. Na Linux z vklopljenim `ktls` in naloženim jedrnim `tls` modulom naj bo `ktls_cnt` enak 1000 in `user_tls_size` enak 0; sicer se umakne v uporabniški TLS, vsaka povezava pa zasede manj kot 2 KB.

## Podrobnosti ocenjevanja zmogljivosti

${ ./bench/detail.md }
