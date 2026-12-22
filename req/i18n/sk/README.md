# hio_req

Vláknotový HTTP klient hio.

Zosobuje URL spolu s poolom pripojení, HTTP/1.1 správami, HTTP/2 multiplexovaním, HPACK, DNS, TLS a JSON na rovnakej vrstve, no každá zložka zostáva nezávislá: každé pripojenie patrí len jednému jadru, stav sa riadi cez `Rc`, `RefCell` a `Cell`, horúca cesta neobsahuje žiadne zámky ani atómové operácie.

Horná vrstva umožňuje písať `get`, `post` a `.await` ako u bežných klientov, zatiaľ čo spodná vrstva opäť využíva jednotlačkové pooly pripojení a multiplexované pripojenia; middleware sa skladá pomocou `AsyncFn` z Rust 2024, celý reťazec sa monomorfizuje v čase kompilácie a nevytvorí žiadny `Box<dyn ...>`.

## Vyhodnotenie výkonu

${ ./bench.md }

## Kľúčové vlastnosti

- Jednotlačkové a bez zámkov: pool pripojení, tabuľka prúdov a okná prenosu sú modelované podľa vlastníctva vlákna, nie sa zdieľajú medzi jadrami.
- Opätovné použitie pripojení: voľné HTTP/1.1 pripojenia sa zbierajú podľa stanice; po vysnívaní odpovede s `keep-alive` sa automaticky vrátia do poolu. HTTP/2 pripojenia zostávajú trvalo priradené stanici a opakovaně sa používajú.
- Automatické vyjednávanie protokolu: TLS podľa `AlpnPolicy` ponúka `h2` aj `http/1.1`, po handshake sa podľa `alpn_protocol` vyberie multiplexované alebo správové pripojenie; v plainmode je priamo použiteľné HTTP/2 predznanie.
- Upload bez kopírovanie: `.body_file(file, offset, len)` na plain alebo odľahčenom jadrovoom pripojení prechádza cez `send_file`; na userspace TLS sa automaticky prepne na šifrované čítanie a zapisovanie, nikdy neobíja ochranu záznamov.
- Prijímanie bez kopírovanie: `chunk_managed` pre HTTP/2 vracia priamo poolované frame bloky; HTTP/1.1 skopíruje kópiu z okna pripojenia a ihneď ho vráti.
- Monomorfizované middleware: `AsyncFn`, `Next`, `pipe` a `Middleware` tvoria pipeline bez boxovania; retry, timeout a auth hlavičky sa inlinujú v čase kompilácie.
- Prísna ochrana správ: konflikt medzi `Content-Length` a `Transfer-Encoding`, ich súbežné vyskytovanie, obs-fold a iné riziká request smuggling sa odmietnu.
- Voliteľné JSON: `sonic-rs` sa zahrnie iba pri zapnutom feature `json`, výchozí build nemá žiadnu JSON závislosť.
- Predvolené dohadovanie obsahu a streamovacia dekompresia: ak volajúca strana explicitne nešpecifikuje `accept-encoding` a nepoužíva `Range`/`HEAD`, automaticky sa odošle `zstd, br, gzip`; telo odpovede sa postupne dekóduje v `chunk_managed`, `into_buf` a `json`. `auto_decompress(false)` zachováva pôvodné komprimované bajty, zlyhanie dekompresie zneští spojenie a nevráti ho do fondu. Funkcia `compress` je predvolene povolená.

## Použitie a rozhranie

Nasledujúci príklad zodpovedá `examples/req_basic.rs`, spúšťa keep-alive server na deterministickom simulačnom backende a postupne ukáže retry middleware, auth hlavičkové middleware, vláknový lokálny `get`/`post` a `into_buf`.

```rust
//! HTTP/1.1 demo bežiace na deterministickom simulačnom backende.
//!
//! Program najprv spustí in-proces keep-alive server, zámerné skracuje prvú odpoveď, aby malo retry middleware čo robiť,
//! potom odosiela požiadavky cez typovaný klient aj vláknové lokálne convenience funkcie.
//! Po celý čas neinteraguje s reálnymi socketmi, takže sa dá okamžite spustiť na ľubovoľnej platforme.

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

/// Maximálny počet bajtov, ktoré demo server prečíta pri jednom čítaní.
const READ_CHUNK: usize = 4096;

/// Telo odpovede, ktoré server vráti po úspešnom pripojení.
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

    // Prvá požiadavka narazí na skrátenú odpoveď, retry middleware otvorí nové pripojenie a úspešne dokončí.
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

    // Hlavičkové middleware vloží do bežnej požiadavky jedno pole.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Convenience cesta používa vláknový lokálny výchozí klient.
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

    // Middleware konštruktor je bežná hodnota; tento riadok len ilustruje, že sa dá vytvoriť hlavičkové auxiliary value bez držania klienta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Pokračuje v čítaní ďalších bajtov do `buf`, pri konci vstupu vráti `false`.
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

/// Prečíta jednu požiadavkovú hlavičku a vráti jej dĺžku.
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

/// Slúži keep-alive požiadavkám; prvá odpoveď je zámerné skrátená.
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

## Bránenie funkcií

Výchozit sa neaktivujú žiadne voliteľné závislosti.

- `json`: zapne `sonic-rs` kódovanie a dekódovanie, pridá `.json_body()`, `Response::json()` a `DefaultResponse::json()`.
- `tls`: Povolí `hio_tls`, `rustls` a `webpki-roots`, pridá HTTPS, vstavané koreňové certifikáty Mozilly, vyjednávania ALPN, `ClientBuilder::with_tls_cfg` a `with_root_cert`.

kTLS nemá nezávislú funkciu `hio_req`: určuje ho `hio_tls/ktls` v grafe závislostí. `Client::ktls_conn_cnt()` a `user_tls_size()` hlásia stav offloadu nečinných pripojení.

V `Cargo.toml` sa závislosti zapínajú podľa potreby, napr. súčasné zapnutie JSON a TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` prijíma driver, po build sa získa klonovateľný `Client`. Klonovanie zvýši iba referenčný počet o jedna, všetky handles zdieľajú pool pripojení, parser a TLS konfiguráciu.

Hodiny v `Client<D, C = SystemClock>` a `ClientBuilder<D, C = SystemClock>` sú generické parametre, predvolene sa používa systémová hodina.

Bežné konfigurácie:

- `with_timeout(Duration)`: výchozí limit celého requestu, `.timeout()` ho môže prepísať per request.
- `with_read_timeout(Duration)`: Jednorazový nečinný časový limit čítania, predvolene `None`; pokrýva TLS handshake, prijímanie hlavičiek odpovede a prijímanie tela odpovede v blokoch, pri každom prijatí dát sa automaticky resetuje, HTTP/2 ticho mŕtve pripojenia sa automaticky uzavriú a vyčistia, `.read_timeout()` možno prekonať na požiadavku.
- `with_pool_cfg(PoolCfg)`: limit voľných pripojení per stanica a globálne, doba voľného života.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` alebo `H2PriorKnowledge`.
- `with_max_redirect(u32)`: výchozit 5; nastavením 0 sa sledovanie presmerovaní vypne.
- `with_resolver(Resolver)`: Nahrádza predvolený DNS analyzátor (predvolene sa systémová DNS konfigurácia načíta cez `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Nahrádza hodinu používanú pre časové pečiatky nečinnosti a zmení hodinový parameter zostavovača na `C2`; v deterministických testoch sa predá simulačný ovládač.
- `with_tls_cfg(ClientConfig)`: Použije úplnú rustls konfiguráciu vytvorenú volajúcim (nahrádza vstavané koreňové certifikáty); pri zostavovaní sa stále prepíše `alpn_protocols` a zapne sa extrakcia kľúčov prenosu.
- `with_root_cert(der)`: Pridá DER kotvu dôvery navyše nad vstavané koreňové certifikáty Mozilly (`webpki-roots`).

Predvolene sú povolené vstavané koreňové certifikáty Mozilly (`webpki-roots`), priame požiadavky na bežné HTTPS lokality nevyžadujú ďalšiu konfiguráciu; ak sú potrebné samostatne podpísané alebo súkromné CA, možno volať `.with_root_cert(der)` na pridanie kotvy dôvery, alebo cez `.with_tls_cfg(cfg)` plne prispôsobiť konfiguráciu.

```rust
// Priamy prístup na verejné HTTPS lokality pomocou vstavaných koreňových certifikátov; pre súkromné CA možno volať .with_root_cert(der) na pridanie kotvy dôvery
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

`Client` ponúka `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`. Metódy `RequestBuilder<'a, D, C>` sú reťazcové, URL a polia používajú `Cow` na požičanie vstupov volajúceho:

- `header(name, value)`: Pridá pole, názov sa jednotne prevedie na malé písmená; názov aj hodnota možno požičať ako `&str`, polia do 8 ks sa skladajú inline.
- `body_buf(impl IoBuf)`: skopíruje viditeľnú predponu do pamäťového tela.
- `body_local(LocalBuf)`: prehodí pamäťové telo priamo bez kopírovanie.
- `body_file(file, offset, len)`: použije súborový interval ako telo požiadavky.
- `timeout(Duration)`: prepíše limit tohto konkrétneho requestu.
- `read_timeout(Duration)`: Prekryje nečinný časový limit čítania pre túto požiadavku.
- `json_body(&T)`: serializuje do JSON tela a nastaví content type.
- `send()`: odosielame cez výchozí pipeline.
- `send_with(mid)`: obalí `Client::execute` ešte jednou vrstvou middleware.
- `into_request()`: len parsi URL a vráti `Request`, vhodné pre vlastné service kompozície.

`Response` expozuje:

- `status()`: `StatusCode`, možno prečítať `as_u16()` a `reason()`, a pomocou `is_success()` / `is_bodyless()` určiť kategóriu.
- `header(name)`: nájde prvé pole podľa mena, nekazí rozlišovanie veľkosti a malej písmena.
- `header_li()`: Vráti iterátor s nulovou alokáciou, ktorý prechádza všetky polia v poradí na kábli.
- `chunk_managed()`: vráti ďalší `LocalBuf` chunk, na konci vráti `None`.
- `into_buf()`: Agreguje zvyšné telo odpovede do jedného `LocalBuf`. Predvolená odpoveď klienta už drží celé telo odpovede, jej `into_buf()` synchronne vráti bufer a už nie je obalené v `Result`.
- `json::<T>()`: dekóduje zvyšné telo odpovede do JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Prečíta alebo dynamicky upraví nečinný časový limit pre ďalšie prijímanie tela odpovede.

Typy tela požiadavky, metódy a stavového kódu sú `Body`, `Method`, `StatusCode` a `HeaderPair`; `Method` a `StatusCode` pochádzajú z `hio_http_base::vocab` a zdieľa sa s serverom. Rozšírené metódy sa overujú pomocou `custom_method(name)` podľa token syntaktiky RFC 9110 a vrácajú variant metódy s pôvodným tokenom; `method(name)` zostavovača metódu priamo nahradí.

## Middleware

Middleware sú postavené na `AsyncFn`: service je ľubovoľný `AsyncFn(Request) -> Result<Response>`, middleware je `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` ich skombinuje, `Middleware` ďalej zabali výsledok kompozície, celý reťazec nemá žiadny dynamický dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware, ktoré musia ukladať konfiguráciu, sa implementujú cez `Mid`: ich `run` metóda berie interný service ako generický parameter, takže aux funkcia nemusí menovať konkrétny typ service a stále je plne monomorfizovaná.

- `retry_mid(RetryCfg)`: Opakuje sa iba idempotentné metódy; predvolene sa opakuje dvakrát. `RetryCfg` podporuje `with_max_retry`, `with_delay` a `with_backoff`, zabudované rozhodnutie pokrýva `UnexpectedEof`, resetovanie pripojenia, broken pipe a časový limit. Požiadavky, ktorých telo odpovede nie je možné opätovne prehrať (napr. otvorený súbor), sa neopakovávajú.
- `timeout_mid(Duration)`: limit pre jeden pokus, po prekročení vráti `ReqError::Timeout`.
- `header_mid(name, value)`: vloží sa, ak požiadavka nemá toto pole.
- `bearer_auth_mid(token)`: vloží `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` pripojí raw `AsyncFn` middleware, `Middleware::with_mid` pripojí `Mid` konštruktor, dajú sa striedavo reťazovo kombinovať.

## Vláknový lokálny výchozí klient

`install_default_client(client)` nainštaluje konkrétny klient do aktuálneho vlákna, `clear_default_client()` ho odstráni. Následne sa dajú volať free funkcie bez explicitného držania klienta:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Voľné funkcie zahŕňajú `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`, vrácajú `DefaultRequestBuilder`, po odoslaní dostanete `DefaultResponse`. Predvolené sloty sa uchovávajú pomocou `thread_local! { LazyCell<RefCell<Option<...>>> }`, ak sa nepoužívajú, nealokuje sa.

Táto convenience cesta musí smažať konkrétny typ drivera, preto sa pri každom volaní zaobalí jeden lokálny future; typizovaný `Client` a celý middleware pipeline zostávajú bez boxovania. Bez nainštalovaného klienta odoslanie vráti `ReqError::NoDefaultClient`.

## Opätovné použitie pripojení a vyjednávanie protokolu

Pripojenia HTTP/1.1 sa umiestňujú do `ConnPool` podľa lokality. Ak sa telo odpovede úplne vyprázdní a `keep-alive` je platné, nájom sa vráti do poolu cez `mark_reusable`; ak hlavička požiadavky obsahuje `Connection: close`, pripojenie sa do poolu nevráti ani keď odpoveď deklaruje perzistentné pripojenie, pripojenia predčasne zahodnuté, s chybou protokolu alebo s prekráčením časového limitu sa priamo uzavrie. 1 Hz hák úberu na executori vyčistí expirované nečinné pripojenia, `Client::idle_conn_cnt()`, `idle_site_cnt()` slúžia na sledovanie stavu poolu; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` a `driver` sú ďalšie pozorovacie vstupy.

Spojenia HTTP/2 sa podľa hostiteľa ukladajú v mapovaní viazanom na jedno jadro; viaceré požiadavky na rovnakom spojení majú každý svoj samostatný `H2Stream`. Keď spojenie prijme `GOAWAY`, zlyhá pri prenose alebo sa zavrie, pri ďalšom vyhľadaní sa odstráni a v prípade potreby sa vytvorí nové; mapovanie má stanovený horný limit počtu hostiteľov, po jeho prekročení sa najprv odstránia nepoužiteľné spojenia. Počet súbežných tokov sa podľa RFC 9113 §5.1.2 počíta vrátane registrovaných tokov: toky, na ktorých sa lokálne odosla `END_STREAM`, sa stále považujú za polozatvorené (half-closed) a zaberajú sloty na protistrane, kým sa tok neukončí aj v smere odpovede. Medziľahlé odpovede `1xx` sa odhadzujú a nezapočítavajú sa do limitu súbežnosti; odpoveď `1xx` s `END_STREAM` aj viac ako 8 odpovedí `1xx` spôsobia reset toku ako chybu toku; `te` sa prenáša iba vtedy, keď má hodnotu `trailers`, ostatné polia súvisiace so spojením sa neposielajú na linku. Meškané správy `DATA` na už zatvorených tokoch sa stále započítavajú do okna spojenia; ich kapacita sa, rovnako ako pri bežnom prijímaní, vracia hromadne v polovičných oknách, takže `WINDOW_UPDATE` sa nezväčšuje po každom rámci.

Pri výbere protokolu:

- Plain + `H2PriorKnowledge`: priamo sa rozdelí `TcpStream`, odosle sa HTTP/2 predznanie.
- Plain + iná policy: použije sa HTTP/1.1.
- TLS: po naviazaní spojenia sa prečíta ALPN; ak sa dohodne `h2`, tok TLS sa rozdelí a prejde na HTTP/2. Pri `H2PriorKnowledge`, ak sa `h2` nedohodne, priamo sa vráti chyba protokolu; pri iných stratégiách sa prejde na HTTP/1.1.

Ak je URL host IPv4 alebo IPv6 literal, pripojenie sa vykoná priamo bez DNS dotazu; ostatné hosty sa spracujú podľa RFC 8305 Happy Eyeballs v2: paralelný dotaz AAAA a A, prekrížené zoradenie podľa famílie, každých 250 ms sa spustí ďalšie pripojenie, prvý úspech vyhrá a zruší zvyšné pokusy. Zlyhanie alebo prázdna odpoveď jednej famílie nebrzdí druhú.

Presmerovanie výchozitne sleduje najviac 5 skokov, podporuje 301, 302, 303, 307, 308. Pri 303 a 301/302 sa neidempotentné requesty zmenia na `GET` a telo požiadavky sa zahodí, súčasne sa odstránia polia opisujúce toto telo; 307/308 zachová metódu a replayovateľné telo, keď sa nedá replayovať, vráti odpoveď nezmienenú. Relatívny `Location` sa merge podľa RFC 3986, len fragment referencie ako `#fragment` zachovávajú aktuálny path a query string, cross-origin skok odstráni polia `authorization`, `cookie`, `proxy-authorization` a staré `host`. Po vyčerpaní skokov vráti `ReqError::TooManyRedirect`; nastavením `with_max_redirect` na 0 sa presmerovanie nesleduje, vráti sa priamo `3xx` odpoveď.

## Usporiadanie súborov

- `src/client/`: klient, tvorca, požiadavky a odpovede, predvolený klient a rozdeľovač protokolov. Podľa zodpovednosti rozdelené do `mod.rs` (jadro klienta a rozdeľovač protokolov), `builder.rs` (stratégia klienta a konfigurácia TLS), `h2_pool.rs` (tabuľka multipleksovaných spojení a čistenie nečinných), `request.rs` (model požiadavky a tvorca), `response.rs` (hlavičky odpovede a prúdové telo odpovede), `conn.rs` (prenos a nájom spojenia), `redirect.rs` (opätovné odoslanie presmerovania) a `default.rs` (predvolený klient viazaný na vlákno).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` a retry, timeout, hlavičkové inject.
- `src/auth.rs`: URL parsing a 24-bajtový inline authority.
- `src/pool/`: nečinný pool spojení s ovládaním podľa hostiteľa a celkového počtu a odvolávacie háky, rozdelené do `mod.rs` (stratégia), `inner.rs` (tabuľka hostiteľov a LRU zásobník), `lease.rs` (rukoväť poolu a nájom) a `reclaim.rs` (odvolávacie háky).
- `src/h1/`: zobrazenie hlavičiek HTTP/1.1, čítanie s rozdelením na bloky a kódovanie požiadaviek, rozdelené do `scan.rs`, `head.rs`, `conn.rs` a `encode.rs`; všeobecná gramatika a čítacie okno pochádzajú z `hio_http1`, pričom `scan.rs` zachováva iba tenké obalenie špecifické pre HTTP/1.1.
- `src/h2/`: multiplexovanie klienta HTTP/2, obojsmerné riadenie toku, stavový automat tokov a vstup do spojenia, rozdelené do `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` a `stream.rs`; kódovanie a dekódovanie rámcov a konštanty pochádzajú z `hio_h2::frame`.
- `src/error.rs`: jednotný `ReqError`, transparentné forwardovanie závislých chýb.
- `tests/client.rs`: HTTP/1.1, HTTP/2, súborové upload, presmerovanie, JSON, middleware, výchozí klient a TLS end-to-end testy.
- `tests/read_timeout.rs`: testy časového limitu nečinnosti pri čítaní, resetovania pomalých tokov, orezania veľkých tiel, dedičstva presmerovaní a vypudzovania zombíckych spojení multiplexovania HTTP/2.
- `tests/h1.rs`: testy skenovania správ a analýzy hlavičiek HTTP/1.1.
- `tests/h2.rs`: HPACK kódovanie/dekódovanie, frame stavový automat, prenosové riadenie, cancel a wake regression testy.
- `tests/pool.rs`: testy nájmu v pooli spojení, horného limitu hostiteľov a odvolávania.
- `tests/miri_mem.rs`: cancel, half-packet retry, stotisíc stream cancel, reclamation na nulu a audit tisíc pripojení hustoty.

## Testy

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simulačná časť `tests/miri_mem.rs` beží pod Miri Tree Borrows a striktným origin checkom; reálna loopback časť na Linux a macOS vytvorí tisíc keep-alive pripojení, vytlačí `ktls_cnt`, `user_tls_size`, `rss_delta_kb` a `kb_per_conn` a overí, že počet deskriptorov sa vráti na východiskovú hodnotu. Na Linuxe s povoleným `ktls` a načítaným modulom `tls` v kerneli má byť `ktls_cnt` 1000 a `user_tls_size` 0; inak sa prepne na userspace TLS, kde obsadenie per pripojenie zostane pod 2 KB.

## Podrobnosti hodnotenia výkonu

${ ./bench/detail.md }
