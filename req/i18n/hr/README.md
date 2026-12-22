# hio_req

hio-ov thread-local HTTP klijent.

Obuhvaća URL, pool veza, HTTP/1.1 poruke, HTTP/2 multiplexiranje, HPACK, DNS, TLS i JSON u istom sloju, ali svaka komponenta je neovisna: svaka veza pripada isključivo jednoj jezgri, a stanje upravljaju `Rc`, `RefCell` i `Cell`; na toplim stazama nema zaključavanja niti atomskih operacija.

Gornji sloj omogućuje pisanje `get`, `post` i `.await` kao u uobičajenim klijentima, a u pozadini se i dalje ponovno koristi jednojezgreni pool veza i multiplexirane veze; posrednici se sastoje s `AsyncFn` iz Rusta 2024, cijeli lanac monomorfizira se u vrijeme kompilacije i ne stvara se `Box<dyn ...>`.

## Procjena performansi

${ ./bench.md }

## Ključne značajke

- Jednojezgreno bez zaključavanja: pool veza, tablica tokova i prozori prometa modelirani su prema vlasništvu niti, bez dijeljenja preko jezgri.
- Ponovna upotreba veza: HTTP/1.1 prazne veze vraćaju se u pool po stanici; nakon ispraznjivanja `keep-alive` odgovora automatski se vraćaju u pool; HTTP/2 veze su trajno prisutne po stanici i ponovno se koriste.
- Automatski pregovori o protokolu: TLS prema `AlpnPolicy`u nudi `h2` i `http/1.1`; nakon ručeca prema `alpn_protocolu` bira se multiplexiranje ili veza s porukama; za otvoreni promet može se izravno koristiti HTTP/2 prior knowledge.
- Nultkopirni upload: `.body_file(file, offset, len)` na otvorenim ili kernel-offload vezama koristi `send_file`; kod userspace TLS-a automatski se vraća na šifrirano čitanje i pisanje, nikada ne zaobilazeći zaštitu zapisa.
- Nultkopirni download: HTTP/2 `chunk_managed` izravno vraća poolirane okvire; HTTP/1.1 kopira jedan primjerak iz prozora veze i odmah ga vraća.
- Monomorfizirani posrednici: `AsyncFn`, `Next`, `pipe` i `Middleware` čine pipeline bez kutija (zero-boxing); ponavljanje, istek i autentikacijska zaglavlja ugrađena su u vrijeme kompilacije.
- Stroga zaštita poruka: sukobljeni `Content-Length`, koegzistencija `Transfer-Encoding` i `Content-Length`, obs-fold te slični rizici od request smugglinga svi se odbijaju.
- Opcionalni JSON: `sonic-rs` uvodi se tek pri uključivanju značajke `json`; zadana izgradnja nema ovisnosti o JSON-u.
- Podrazumijevana negocija sadržaja i stremsko dekomprimiranje: kada pozivatelj izričito ne navede `accept-encoding` niti koristi `Range`/`HEAD`, automatski se šalje `zstd, br, gzip`, a tijelo odgovora inkrementalno se dekodira u `chunk_managed`, `into_buf` i `json`; `auto_decompress(false)` zadržava izvorne komprimirane bajtove, a neuspjeh dekomprimiranja otrovava vezu i ne vraća je u bazen. Značajka `compress` uključena je zadano.

## Upotreba i sučelje

Donji primjer odgovara `examples/req_basic.rs`; pokreće keep-alive poslužitelj na determinističkoj simuliranoj pozadini, a zatim redom prikazuje posrednika za ponavljanje, posrednika za autentikacijska zaglavlja, thread-local `get`/`post` i `into_buf`.

```rust
//! HTTP/1.1 demo na determinističkoj simuliranoj pozadini.
//!
//! Program prvo pokreće keep-alive poslužitelj u procesu, namjerno presijeca prvi odgovor da posrednik za ponavljanje ima posla,
//! zatim redom šalje zahtjeve kroz tipizirani klijent i thread-local pomoćne funkcije.
//! Ne dodiruje prave soketove, pa se može odmah pokrenuti na bilo kojoj platformi.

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

/// Maksimalan broj bajtova koji demo poslužitelj očita po jednom čitanju.
const READ_CHUNK: usize = 4096;

/// Tijelo odgovora koje poslužitelj vraća nakon uspostave veze.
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

    // Prvi zahtjev nailazi na presječeni odgovor; posrednik za ponavljanje otvori novu vezu i uspije.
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

    // Posrednik zaglavlja ubacuje jedno polje u običan zahtjev.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Pomoćna staza koristi thread-local zadani klijent.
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

    // Konstruktorske funkcije posrednika su obične vrijednosti; ova linija samo demonstrira da se pomoćne vrijednosti zaglavlja mogu konstruirati bez držanja klijenta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Nastavi čitati više bajtova u `buf`; vraća `false` na kraju ulaza.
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

/// Očita jedno zaglavlje zahtjeva i vraća njegovu duljinu.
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

/// Obrađuje keep-alive zahtjeve; prvi odgovor namjerno je presječen.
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

## Upravljanje značajkama

Zadano nisu uključene opcione ovisnosti.

- `json`: uključuje `sonic-rs` kodiranje i dekodiranje, dodaje `.json_body()`, `Response::json()` i `DefaultResponse::json()`.
- `tls`: omogućuje `hio_tls`, `rustls` i `webpki-roots`, dodaje HTTPS, ugrađene Mozilla korijenske certifikate, ALPN pregovaranje, `ClientBuilder::with_tls_cfg` i `with_root_cert`.

kTLS nema zasebnu značajku `hio_req`: o njoj odlučuje `hio_tls/ktls` u grafu ovisnosti. `Client::ktls_conn_cnt()` i `user_tls_size()` izvještavaju o rasterećenju neaktivnih veza.

U ovisnostima `Cargo.toml` uključite prema potrebi, npr. JSON i TLS istodobno: `features = ["json", "tls"]`.

## Klijent

`ClientBuilder::new(driver)` prima drajver; nakon izgradnje dobiva se klonabilan `Client`. Kloniranje samo povećava brojač referenci, a svi ručci dijele pool veza, analizere i TLS postavke.

Sat za `Client<D, C = SystemClock>` i `ClientBuilder<D, C = SystemClock>` generički je parametar, a zadano se koristi sistemski sat.

Uobičajene postavke:

- `with_timeout(Duration)`: zadano razdoblje za cijeli zahtjev; `.timeout()` premješta ga po zahtjevu.
- `with_read_timeout(Duration)`: vrijeme neaktivnosti za pojedinačno čitanje prije isteka, zadano `None`; nadjačava TLS rukovanje, primanje zaglavlja odgovora i blokova tijela odgovora, automatski se resetira pri svakom primljenom podatku, HTTP/2 neaktivne mrtve veze automatski zatvara i uklanja, a `.read_timeout()` može ga nadjačati po zahtjevu.
- `with_pool_cfg(PoolCfg)`: gornja granica praznih veza po stanici i globalno, te vrijeme života praznih veza.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ili `H2PriorKnowledge`.
- `with_max_redirect(u32)`: zadano 5; ako se postavi na 0, presmjeravanje se ne slijedi.
- `with_resolver(Resolver)`: zamjenjuje zadani DNS rješavač (zadano učitava sistemsku DNS konfiguraciju putem `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: zamjenjuje sat koji se koristi za vremenske oznake neaktivnosti i mijenja satni parametar tvorca u `C2`; u determinističkim testovima predaje se simulirani pogon.
- `with_tls_cfg(ClientConfig)`: koristi potpunu rustls konfiguraciju koju izrađuje pozivatelj (zamjenjuje ugrađene korijenske certifikate); prilikom izrade i dalje se nadjačavaju `alpn_protocols` i omogućuje izdvajanje ključeva protoka.
- `with_root_cert(der)`: dodaje jedan DER pouzdani sidreni certifikat ugrađenim Mozilla korijenskim certifikatima (`webpki-roots`).

Zadano su omogućeni ugrađeni Mozilla korijenski certifikati (`webpki-roots`), pa za izravne zahtjeve prema uobičajenim HTTPS stranicama nije potrebna dodatna konfiguracija; za samopotpisane ili privatne CA certifikate možete pozvati `.with_root_cert(der)` za dodavanje pouzdanog sidrenja ili `.with_tls_cfg(cfg)` za potpuno prilagođenu konfiguraciju.

```rust
// Izravno pristupite javnim HTTPS stranicama koristeći ugrađene korijenske certifikate; za privatne CA certifikate dodatno pozovite .with_root_cert(der) za dodavanje pouzdanog sidrenja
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

`Client` pruža `get`, `post`, `put`, `delete`, `head`, `patch`, `options` i `request(method, url)`. Metode `RequestBuilder<'a, D, C>` mogu se lančano povezivati, a URL i polja koriste `Cow` za posuđivanje ulaznih podataka pozivatelja:

- `header(name, value)`: dodaje polje, pri čemu se naziv dosljedno pretvara u male slove; naziv i vrijednost mogu biti posuđeni `&str`, a do 8 polja pohranjuje se inline.
- `body_buf(impl IoBuf)`: kopira vidljivi prefiks kao tijelo u memoriji.
- `body_local(LocalBuf)`: izravno preuzima tijelo u memoriji, bez kopiranja.
- `body_file(file, offset, len)`: koristi dio datoteke kao tijelo zahtjeva.
- `timeout(Duration)`: premješta razdoblje za ovaj zahtjev.
- `read_timeout(Duration)`: nadjačava vrijeme neaktivnosti za čitanje za ovaj zahtjev.
- `json_body(&T)`: serializira u JSON tijelo i postavlja tip sadržaja.
- `send()`: šalje kroz zadani pipeline.
- `send_with(mid)`: dodatni omotač posrednika izvan `Client::execute`.
- `into_request()`: samo analizira URL i vraća `Request`, za lakše sastavljanje prilagođenih servisa.

`Response` izlaže:

- `status()`: `StatusCode` koji se može ispitati putem `as_u16()` i `reason()`, a za određivanje kategorije koriste se `is_success()` i `is_bodyless()`.
- `header(name)`: traži prvo polje po nazivu, neovisno o velikim i malim slovima.
- `header_li()`: vraća iterator bez alokacije koji prolazi kroz sva polja po redoslijedu u kojem su zapisana.
- `chunk_managed()`: vraća sljedeći `LocalBuf` komad; na kraju vraća `None`.
- `into_buf()`: objedinjuje preostalo tijelo odgovora u jedan `LocalBuf`. Budući da zadani klijent već drži cijelo tijelo odgovora, njegov `into_buf()` odmah vraća spremnik i više ne vraća `Result`.
- `json::<T>()`: dekodira preostalo tijelo odgovora kao JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: vraća ili dinamički prilagođava vrijeme neaktivnosti za primanje tijela odgovora u sljedećim zahtjevima.

Tipovi tijela zahtjeva, metode, statusnog koda i parova zaglavlja redom su `Body`, `Method`, `StatusCode` i `HeaderPair`; `Method` i `StatusCode` potječu iz `hio_http_base::vocab` te se dijele sa serverom. Proširene metode provjeravaju se prema token-sintaksi iz RFC 9110 putem `custom_method(name)`, pri čemu se vraćaju varijanta metode i izvorni token; `method(name)` u tvorca izravno zamjenjuje metodu.

## Posrednici

Posrednici se temelje na `AsyncFn`: servis je proizvoljan `AsyncFn(Request) -> Result<Response>`, a posrednik je `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` spaja oboje, `Middleware` nadalje omata kombinirani rezultat, a cijeli lanac nema dinamičke distribucije.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Posrednici koji moraju spremiti postavke koriste `Mid`: njegova `run` metoda uzima unutarnji servis kao generički parametar, pa pomoćne funkcije ne moraju imenovati konkretni tip servisa – ostaje potpuno monomorfizirano.

- `retry_mid(RetryCfg)`: ponavlja samo idempotentne metode; zadano se pokušava dva puta. `RetryCfg` podržava `with_max_retry`, `with_delay` i `with_backoff`, a ugrađene provjere obuhvaćaju `UnexpectedEof`, resetiranje veze, prekinute cijevi i istek vremena. Zahtjevi s tijelom koje se ne može ponovno poslati (primjerice otvorena datoteka) neće se ponavljati.
- `timeout_mid(Duration)`: razdoblje za jedan pokušaj; pri isteku vraća `ReqError::Timeout`.
- `header_mid(name, value)`: ubacuje polje ako nedostaje.
- `bearer_auth_mid(token)`: ubacuje `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` spaja sirovi `AsyncFn` posrednik, `Middleware::with_mid` spaja `Mid` konstruktor; oba se mogu izmjenično kombinirati u lancu.

## Thread-local zadani klijent

`install_default_client(client)` instalira konkretan klijent na trenutnu nit, a `clear_default_client()` ga uklanja. Nakon toga mogu se izravno pozvati slobodne funkcije bez izričitog držanja klijenta:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Slobodne funkcije uključuju `get`, `post`, `put`, `delete`, `head`, `patch`, `options` i `request(method, url)`, vraćaju `DefaultRequestBuilder`, a nakon slanja daju `DefaultResponse`. Zadani utor koristi `thread_local! { LazyCell<RefCell<Option<...>>> }` za spremanje i ne vrši alokaciju kada se ne upotrebljava.

Ova pomoćna staza zahtijeva brisanje konkretnog tipa drajvera, pa se pri svakom pozivu stvara lokalni future u kutiji; tipizirani `Client` i cijeli posrednički pipeline ostaju bez kutija. Ako klijent nije instaliran, slanje vraća `ReqError::NoDefaultClient`.

## Ponovna upotreba veza i pregovori o protokolu

HTTP/1.1 veze pohranjuju se u `ConnPool` prema domeni. Nakon što se tijelo odgovora potpuno isprazni i `keep-alive` ostane valjan, zakup se vraća u bazen putem `mark_reusable`; ako zaglavlje zahtjeva sadrži `Connection: close`, veza se ne vraća u bazen čak ni ako odgovor navodi trajnu vezu, nego se unaprijed odbacuje, dok se veze koje dožive protokolnu pogrešku ili istek vremena izravno zatvaraju. Povratna funkcija koja se izvršava jednom u sekundi na izvršavaču čisti zastarjele neaktivne veze, a stanje bazena moguće je pratiti putem `Client::idle_conn_cnt()` i `idle_site_cnt()`; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` i `driver` dodatni su izvori za praćenje.

HTTP/2 veze pohranjuju se po lokaciji u preslikavanju vezanom za jednu jezgru, a svaki zahtjev na istoj vezi ima zaseban `H2Stream`. Nakon što veza primi `GOAWAY`, dođe do pogreške prijenosa ili se zatvori, sljedeće potraženje uklonit će je i po potrebi izraditi novu; preslikavanje ima gornju granicu broja lokacija, a pri prekoračenju prvo se eliminiraju nedostupne veze. Broj istodobnih streamova utvrđuje se prema RFC 9113 §5.1.2 za streamove u evidenciji: stream na kojem je lokalno već poslan `END_STREAM` smatra se half-closed i zauzima mjesto na suprotnoj strani sve dok se i smjer odgovora ne završi. Intermedijarni odgovori `1xx` odbacuju se i ne računaju se u gornju granicu istodobnosti; `1xx` s `END_STREAM` te više od 8 `1xx` uzrokuju reset streama zbog pogreške; `te` se proslijeđuje samo kada mu je vrijednost `trailers`, ostala polja vezana s vezom ne se šalju. Kasni `DATA` na zatvorenom streamu i dalje se uključuje u prozor veze, a njegova se kvota, jednako kao u uobičajenom putu primanja, vraća u blokovima od pola prozora, bez po okvira uvećavanja `WINDOW_UPDATE`.

Prilikom odabira protokola:

- Otvoreni + `H2PriorKnowledge`: izravno se razdvoji `TcpStream` i pošalje se HTTP/2 prior knowledge.
- Otvoreni + ostale strategije: koristi se HTTP/1.1.
- TLS: nakon handshakea čita se ALPN; ako se dogovori `h2`, TLS stream se razdvaja i prelazi se u HTTP/2; ako `H2PriorKnowledge` ne dogovori `h2`, izravno se vraća pogreška protokola, za ostale strategije vraća se na HTTP/1.1.

Ako je URL domaćin IPv4 ili IPv6 literala, veza se uspostavlja izravno bez DNS upita; ostali domaćini obrađuju se prema RFC 8305 Happy Eyeballs v2: paralelni upiti AAAA i A, naizmjenično po obitelji, svake 250 ms otvara se sljedeća veza; prvi uspješni pobjeđuje i otkaže ostale pokušaje. Neuspjeli ili prazan upit jedne obitelji ne usporava drugu.

Presmjeravanje zadano dozvoljava najviše 5 skokova, podržani su 301, 302, 303, 307 i 308. Neidempotentni zahtjevi na 303 te 301/302 pretvaraju se u `GET` s odbacivanjem tijela zahtjeva, a istovremeno se brišu polja koja opisuju to tijelo; 307/308 zadržavaju metodu i ponovljivo tijelo – ako se ne može ponoviti, odgovor se vraća nepromijenjen. Relativni `Location` spaja se prema RFC 3986; reference tipa samo-fragмент (`#fragment`) zadržavaju trenutni put i upitni niz; preskakanje između izvora briše `authorization`, `cookie`, `proxy-authorization` i stara `host` polja. Kada se broj skokova potroši, vraća se `ReqError::TooManyRedirect`; ako je `with_max_redirect` postavljen na 0, presmjeravanje se ne slijedi, već se izravno vraća `3xx` odgovor.

## Raspored datoteka

- `src/client/`: klijent, konstruktor, zahtjevi i odgovori, zadani klijent te raspoređivanje protokola. Prema odgovornostima podijeljeno na `mod.rs` (osnovni dio klijenta i raspoređivanje protokola), `builder.rs` (pravila klijenta i TLS konfiguracija), `h2_pool.rs` (tablica multipleksiranih veza i čišćenje neaktivnih), `request.rs` (model zahtjeva i konstruktor), `response.rs` (zaglavlja odgovora i strujno tijelo odgovora), `conn.rs` (prijenos i najam veze), `redirect.rs` (ponovno slanje preusmjeravanja) i `default.rs` (zadani klijent lokalnog vlakna).
- `src/mid.rs`: `AsyncFn` posrednici, `Next`, `pipe`, `Middleware` te ponavljanje, istek i ubacivanje zaglavlja.
- `src/auth.rs`: analiza URL-a i inline authority od 24 bajta.
- `src/pool/`: bazen neaktivnih veza i kuke za povrat, kontrolirani prema domeni i ukupnom broju, podijeljeni na `mod.rs` (pravila), `inner.rs` (tablica domena i LRU hrpa), `lease.rs` (ručke bazena i najam) te `reclaim.rs` (kuke za povrat).
- `src/h1/`: prikaz zaglavlja HTTP/1.1, čitanje u blokovima i kodiranje zahtjeva, podijeljeni na `scan.rs`, `head.rs`, `conn.rs` i `encode.rs`; opća gramatika i prozor za čitanje potječu iz `hio_http1`, a `scan.rs` zadržava samo tanku omotnicu prilagođenu HTTP/1.1.
- `src/h2/`: klijentsko multipleksiranje HTTP/2, dvosmjerna kontrola protoka, automati stanja tokova i ulazna točka veze, podijeljeni na `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` i `stream.rs`; kodiranje i dekodiranje okvira te konstante potječu iz `hio_h2::frame`.
- `src/error.rs`: jedinstven `ReqError` s prozirnim proslijeđivanjem grešaka ovisnosti.
- `tests/client.rs`: end-to-end slučajevi za HTTP/1.1, HTTP/2, upload datoteka, presmjeravanje, JSON, posrednike, zadani klijent i TLS.
- `tests/read_timeout.rs`: testni slučajevi za istek neaktivnosti pri čitanju, ponovno pokretanje sporih tokova, odsijecanje velikih tijela, nasljeđivanje preusmjeravanja i uklanjanje mrtvih multipleksiranih veza HTTP/2.
- `tests/h1.rs`: testni slučajevi za skeniranje poruka i parsiranje zaglavlja HTTP/1.1.
- `tests/h2.rs`: HPACK kodiranje i dekodiranje, konačni automati okvira, kontrola prometa, poništavanje i budjenje – regresijski slučajevi.
- `tests/pool.rs`: testni slučajevi za najam veza u bazenu, ograničenje domena i povrat veza.
- `tests/miri_mem.rs`: poništavanje, ponavljanje polupakova, poništavanje stotina tokova, resetiranje oslobađanja na nulu i revizija gustoće tisuću veza.

## Testiranje

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simulirani dio `tests/miri_mem.rs` pokreće se pod Miri Tree Borrows i strogom provjerom izvora; stvarni loopback dio na Linuxu i macOS-u uspostavlja tisuću keep-alive veza, ispisuje `ktls_cnt`, `user_tls_size`, `rss_delta_kb` i `kb_per_conn`, te provjerava da se broj deskriptora vratio na početnu vrijednost. Na Linuxu s uključenim `ktls` i učitanim `tls` modulom jezgre, `ktls_cnt` treba biti 1000, a `user_tls_size` 0; inače se vraća na userspace TLS, pri čemu svaka veza zauzima manje od 2 KB.

## Detalji procjene performansi

${ ./bench/detail.md }
