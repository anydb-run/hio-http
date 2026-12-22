# hio_req

Lokální HTTP klient vlákna hio.

Integruje URL a connection pool, HTTP/1.1 zprávy, HTTP/2 multiplexing, HPACK, DNS, TLS i JSON do jedné vrstvy, přičemž každá součást zůstává nezávislá: každé spojení náleží přesně jednomu jádru, stav se spravuje přes `Rc`, `RefCell`, `Cell` a na horké cestě nejsou žádné závo

Horní vrstva umožňuje psát `get`, `post` i `.await` stejně jako u běžných klientů; spodní vrstva stále využívá jednovýkonové connection pool a multiplexovaná spojení. Middleware se skládá pomocí Rust 2024 `AsyncFn`, celý řetězec je v době kompilace monomorfizován a negeneruje `Box<dyn ...>`.

## Hodnocení výkonu

${ ./bench.md }

## Klíčové vlastnosti

- Jednovýkonové a bez závor: connection pool, stream tabulky i okna toku se modelují podle vlastnictví vlákna a nesdílejí se mezi jádry.
- Využívání spojení: volná HTTP/1.1 spojení se per site recyklují; po vyprázdnění `keep-alive` odpovědi se automaticky vrátí do poolu. HTTP/2 spojení zůstávají per site trvale a opakovaně se využívají.
- Automatické vyjednávání protokolu: TLS podle `AlpnPolicy` nabízí `h2` i `http/1.1`; po handshaku se podle `alpn_protocol` vybere multiplexované nebo zprávo-
- Zero-copy upload: `.body_file(file, offset, len)` na plaintext nebo kernel-offloaded spojení využívá `send_file`; na user-space TLS automaticky přepne na šifrovaný vstup/vý
- Zero-copy příjem: HTTP/2 `chunk_managed` přímo vrací poolované frame bloky; HTTP/1.1 z okna pro čtení spojení zkopíruje jednu porci a okno okamžitě v
- Monomorfizované middleware: `AsyncFn`, `Next`, `pipe` a `Middleware` tvoří zero-boxing potrubí; retry, timeout i auth hlavičky se inlineují v době komp
- Přísná ochrana zpráv: rizika request smugglingu, jako konfliktové `Content-Length`, soužití `Transfer-Encoding` a `Content-Length`, obs-fold aj., se veškerá zamítnou.
- Volitelné JSON: `sonic-rs` se tahne pouze při zapnutí feature `json`; výchozí build nemá žádnou JSON závislost.
- Výchozí dohoda o obsahu a streamovací dekomprese: pokud volající výslovně neuvedl `accept-encoding` a nepoužil `Range`/`HEAD`, automaticky odešle `zstd, br, gzip`; tělo odpovědi se postupně dekóduje v `chunk_managed`, `into_buf` a `json`; `auto_decompress(false)` zachovává původní komprimovaná data a selhání dekomprese poškodí spojení, které se nevrátí do fondu. Funkcionalita `compress` je výchoze povolena.

## Použití a rozhraní

Následující příklad odpovídá souboru `examples/req_basic.rs`. Na deterministickém simulačním backendu spustí server udržující spojení a postupně předvede middleware pro opakované pokusy, middleware pro ověřovací hlavičky, lokální vlákno pro `get`/`post` a `into_buf`.

```rust
//! Ukázka HTTP/1.1 běžící na deterministickém simulovaném backendu.
//!
//! Program nejdřív v procesu spustí keep-alive server a záměrně zkrácí první odpověď, aby měl retry middleware práci,
//! poté odešle požadavky přes typovaného klienta i thread-local utility funkce.
//! Po celý běh se nedotýká skutečných socketů, proto se na jakékoli platformě okamžitě spustí.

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

/// Maximální počet bajtů, které ukázkový server přečte najednou.
const READ_CHUNK: usize = 4096;

/// Tělo odpovědi, kterou server vrátí po správně navázání spojení.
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

    // První požadavek narazí na zkrácenou odpověď; retry middleware otevře nové spojení a dokončí úspěšně.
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

    // Header middleware vloží jedno pole do běžného požadavku.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Utility cesta používá thread-local výchozího klienta.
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

    // Konstruktory middleware jsou jen obyčejné hodnoty; tento řádek jen ukazuje, že lze konstruovat header helper bez držení klienta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Pokračuje v čtení dalších bajtů do `buf`; na konci vstupu vrací `false`.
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

/// Přečte jeden request header a vrátí jeho délku.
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

/// Obsluhuje keep-alive požadavky; první odpověď je záměrně zkrácena.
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

## Ovládání funkcí

Ve výchozím nastavení se žádná volitelná závislost neaktivuje.

- `json`: Aktivuje kódování/dekódování přes `sonic-rs`, přidává `.json_body()`, `Response::json()` a `DefaultResponse::json()`.
- `tls`: Povolí `hio_tls`, `rustls` a `webpki-roots`, přidá podporu HTTPS, vestavěné kořenové certifikáty Mozilly, vyjednávání ALPN, `ClientBuilder::with_tls_cfg` a `with_root_cert`.

kTLS nemá samostatnou funkci `hio_req`: ovládá ji položka `hio_tls/ktls` v grafu závislostí. `Client::ktls_conn_cnt()` a `user_tls_size()` informují o odlehčení volných spojení.

V závislostech v `Cargo.toml` se otevírají dle potřeby, např. zároveň JSON i TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` přijímá driver; po sestavení vzniká klonovatelný `Client`. Klonování pouze zvýší referenční počet o jedno; všechny handl

U `Client<D, C = SystemClock>` a `ClientBuilder<D, C = SystemClock>` je čas obecným parametrem, výchozí hodnotou jsou systémové hodiny.

Časté konfigurace:

- `with_timeout(Duration)`: Výchozí expirace celého požadavku; `.timeout()` umožňuje přepsat per-request.
- `with_read_timeout(Duration)`: Časový limit nečinnosti pro jednotlivé čtení, výchozí hodnota je `None`; přepisuje TLS handshake, přijímání hlaviček odpovědi i jejího těla po částech, automaticky resetuje čas po každém přijatém datu, nečinná mrtvá spojení HTTP/2 se automaticky zavírají a odstraňují, `.read_timeout()` lze přepsat pro konkrétní požadavek.
- `with_pool_cfg(PoolCfg)`: Limit volných spojení per site i globálně, doba životnosti volných spojení.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` nebo `H2PriorKnowledge`.
- `with_max_redirect(u32)`: Výchozí 5; nastavení na 0 znamená, že se redirecty nesledují.
- `with_resolver(Resolver)`: Nahradí výchozí DNS resolver (výchozí načítá systémovou DNS konfiguraci prostřednictvím `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Nahradí hodiny používané pro časové razítko nečinnosti a změní časový parametr buildéru na `C2`; v deterministických testech se předává simulační ovladač.
- `with_tls_cfg(ClientConfig)`: Použije kompletní konfiguraci rustls vytvořenou volajícím (nahradí vestavěné kořenové certifikáty); při sestavování stále přepíše `alpn_protocols` a zapne extrakci klíčů provozu.
- `with_root_cert(der)`: Přidá k vestavěným kořenovým certifikátům Mozilly (`webpki-roots`) další důvěryhodné kotvítko v DER.

Vestavěné kořenové certifikáty Mozilly (`webpki-roots`) jsou výchozí, takže běžné HTTPS servery lze oslovit bez další konfigurace. Pro samostatně podepsané nebo soukromé CA lze pomocí `.with_root_cert(der)` přidat důvěryhodné kotvítko, nebo pomocí `.with_tls_cfg(cfg)` konfiguraci zcela přizpůsobit.

```rust
// Přímý přístup k veřejným HTTPS serverům s vestavěnými kořenovými certifikáty; pro soukromé CA lze navíc zavolat .with_root_cert(der) a přidat důvěryhodné kotvítko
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

`Client` poskytuje metody `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`. Metody `RequestBuilder<'a, D, C>` jsou řetězitelné; URL i pole používají `Cow` k půjčování vstupů volajícího:

- `header(name, value)`: Přidá pole; názvy se standardně převedou na malá písmena. Názvy i hodnoty mohou být půjčené `&str`; při počtu polí do 8 se ukládají inline.
- `body_buf(impl IoBuf)`: Zkopíruje viditelný prefix jako paměťové tělo.
- `body_local(LocalBuf)`: Převádí paměťové tělo přímo bez dalšího kopírování.
- `body_file(file, offset, len)`: Používá souborový úsek jako tělo požadavku.
- `timeout(Duration)`: Přepíše expiraci tohoto požadavku.
- `read_timeout(Duration)`: Přepíše časový limit nečinnosti pro čtení u tohoto požadavku.
- `json_body(&T)`: Serializuje do JSON těla a nastaví obsahový typ.
- `send()`: Odešle výchozím potrubím.
- `send_with(mid)`: Obalí další vrstvu middleware kolem `Client::execute`.
- `into_request()`: Pouze zanalyzuje URL a vrátí `Request`, usnadňuje tak vlastní servisní kompozice.

`Response` nabízí:

- `status()`: `StatusCode`, lze z něj získat `as_u16()` a `reason()`, a pomocí `is_success()` / `is_bodyless()` určit kategorii.
- `header(name)`: Najde první pole podle názvu, nezávisle na velikosti písmen.
- `header_li()`: Vrací iterátor bez alokace, který prochází všechna pole v pořadí jejich výskytu v datovém toku.
- `chunk_managed()`: Vrátí další `LocalBuf` fragment; na konci vrací `None`.
- `into_buf()`: Shromáždí zbývající tělo odpovědi do `LocalBuf`. Výchozí klient již vlastní celé tělo odpovědi, takže jeho `into_buf()` synchronně vrátí buffer a již neobaluje `Result`.
- `json::<T>()`: Dekóduje zbývající tělo odpovědi jako JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Přečte nebo dynamicky upraví časový limit nečinnosti pro následné přijímání těla odpovědi.

Typy těla požadavku, metody a stavového kódu jsou `Body`, `Method`, `StatusCode` a `HeaderPair`; `Method` a `StatusCode` pocházejí z `hio_http_base::vocab` a jsou společné pro klienta i server. Rozšířené metody se ověřují pomocí `custom_method(name)` podle syntaxe tokenů z RFC 9110 a vrací variantu metody i původní token; `method(name)` v buildéru metodu přímo nahradí.

## Middleware

Middleware je postaveno na `AsyncFn`: služba je libovolná `AsyncFn(Request) -> Result<Response>`, middleware je `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` sloučí oba, `Middleware` dále obaluje složený výsledek; celý řetězec nepoužívá žádnou dynamickou dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware potřebující uchovat konfiguraci se implementuje přes `Mid`: její metoda `run` bere vnitřní službu jako generic parametr, takže helper funkce ne

- `retry_mid(RetryCfg)`: Opakuje pouze idempotentní metody; výchozí počet pokusů je dva. `RetryCfg` podporuje `with_max_retry`, `with_delay` a `with_backoff`, vestavěné podmínky pokrývají `UnexpectedEof`, reset spojení, přerušené potrubí a časový limit. Požadavky s neopakovatelným tělem odpovědi (např. otevřený soubor) se neopakují.
- `timeout_mid(Duration)`: Expirace jednoho pokusu; při timeoutu vrací `ReqError::Timeout`.
- `header_mid(name, value)`: Vloží se, pokud toto pole chybí.
- `bearer_auth_mid(token)`: Vloží `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` přijímá raw `AsyncFn` middleware, `Middleware::with_mid` přijímá konstruktory `Mid`; oba lze střídavě řetězit.

## Thread-local výchozí klient

`install_default_client(client)` nainstaluje konkrétního klienta do aktuálního vlákna, `clear_default_client()` ho smaže. Následně lze volat free funkc

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Volné funkce zahrnují `get`, `post`, `put`, `delete`, `head`, `patch`, `options` a `request(method, url)`, vrací `DefaultRequestBuilder` a po odeslání se získá `DefaultResponse`. Ve výchozím slotu se ukládají pomocí `thread_local! { LazyCell<RefCell<Option<...>>> }`; pokud nejsou použity, nealokují žádnou paměť.

Tato pohodlná cesta vyžaduje odstranění konkrétního typu ovladače, takže při každém volání se zabalí jeden lokální future; typovaný `Client` a celý middleware pipeline zůstávají bez balení. Při odeslání bez nainstalovaného klienta se vrátí `ReqError::NoDefaultClient`.

## Využívání spojení a vyjednávání protokolu

Spojení HTTP/1.1 se ukládají do `ConnPool` podle webu. Když je tělo odpovědi zcela vyprázdněno a `keep-alive` je platné, pronájem se pomocí `mark_reusable` vrací do poolu; pokud hlavička požadavku obsahuje `Connection: close`, spojení se do poolu nevrací, i když odpověď deklaruje trvalé spojení, a spojení předčasně zahozená, spojení s chybou protokolu nebo vypršeným časovým limitem se rovnou zavírají. Recyklační háček s frekvencí 1 Hz na exekutoru čistí prošlá nečinná spojení; stav poolu lze sledovat pomocí `Client::idle_conn_cnt()` a `idle_site_cnt()`; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` a `driver` jsou další vstupy pro sledování.

Spojení HTTP/2 se ukládají podle hostitele v mapování vázaném na jedno jádro a jednotlivé požadavky na témže spojení mají nezávislé `H2Stream`. Po přijetí `GOAWAY`, selhání přenosu nebo uzavření spojení se při příštím vyhledání odstraní a v případě potřeby vytvoří nové; mapování má stanovený limit počtu hostitelů a po jeho překročení se nejprve odstraní nepoužitelná spojení. Počet souběžných toků se podle RFC 9113 §5.1.2 počítá mezi registrované toky: lokálně již odeslané toky s `END_STREAM` se stále považují za half-closed a zabírají sloty na protější straně, dokud se tok neukončí i v odpovědi. Meziodezvy `1xx` se zahazují a nezapočítávají se do limitu souběžnosti; `1xx` s `END_STREAM` i více než 8 odezev `1xx` způsobí reset kvůli chybě toku; hlavička `te` se přeposílá pouze tehdy, má-li hodnotu `trailers`, ostatní pole související se spojením se nepřenášejí. Opozdělá data `DATA` na již uzavřeném toku se stále započítávají do okna spojení, jejich limit se stejně jako u běžné příjemní cesty vrací hromadně podle polovičního okna, aby se `WINDOW_UPDATE` nezesiloval snímek po snímku.

Při výběru protokolu:

- Plaintext s `H2PriorKnowledge`: Přímo rozdělit `TcpStream` a odeslat HTTP/2 prior knowledge.
- Plaintext s ostatními politikami: Použít HTTP/1.1.
- TLS: po navázání spojení se přečte ALPN; pokud se dohodne `h2`, TLS tok se rozdělí a přejde do HTTP/2; pokud `H2PriorKnowledge` nedohodne `h2`, vrátí se přímo chyba protokolu, zatímco ostatní strategie přecházejí na HTTP/1.1.

Pokud je host v URL IPv4 nebo IPv6 literál, spojí se přímo bez DNS dotazu; ostatní hosty se zpracovávají dle Happy Eyeballs v2 z RFC 8305: paral

Přesměrování má ve výchozím nastavení nejvýše 5 skoků a podporuje 301, 302, 303, 307 a 308. Neidempotentní požadavky u 303 a 301/302 se převedou na `GET` a jejich tělo se zahodí, současně se odstraní pole popisující toto tělo; u 307/308 se zachová metoda a přehratelné tělo požadavku, a pokud tělo nelze přehrát, vrátí se odpověď beze změny. Relativní `Location` se slučuje podle RFC 3986; odkazy pouze na fragment, jako je `#fragment`, si zachovávají aktuální cestu a řetězec dotazu; při přesměrování mezi zdroji se odstraní pole `authorization`, `cookie`, `proxy-authorization` a staré `host`. Po vyčerpání počtu skoků se vrátí `ReqError::TooManyRedirect`; nastavení `with_max_redirect` na 0 znamená, že se přesměrování nenásleduje a přímo se vrátí odpověď `3xx`.

## Uspořádání souborů

- `src/client/`: klient, konstruktory, požadavky a odpovědi, výchozí klient a rozdělování protokolů. Podle odpovědnosti je rozdělen na `mod.rs` (jádro klienta a rozdělování protokolů), `builder.rs` (strategie klienta a konfigurace TLS), `h2_pool.rs` (tabulka multipleksovaných spojení a čištění nečinných spojení), `request.rs` (model požadavku a konstruktory), `response.rs` (hlavičky odpovědi a streamované tělo odpovědi), `conn.rs` (přenos a pronájmy spojení), `redirect.rs` (opakování přesměrování) a `default.rs` (vláknově lokální výchozí klient).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` a retry, timeout, header injection.
- `src/auth.rs`: Parsování URL a 24-bytové inline authority.
- `src/pool/`: pool nečinných spojení řízený podle webu a celkového počtu spolu s recyklačním háčkem, rozdělený na `mod.rs` (strategie), `inner.rs` (tabulka webů a LRU halda), `lease.rs` (rukověť poolu a pronájmy) a `reclaim.rs` (recyklační háček).
- `src/h1/`: náhled na hlavičky HTTP/1.1, čtení po blocích a kódování požadavků, rozdělený na `scan.rs`, `head.rs`, `conn.rs` a `encode.rs`; obecná gramatika a čtecí okno pocházejí z `hio_http1`, přičemž `scan.rs` obsahuje pouze tenkou obálku specializovanou pro HTTP/1.1.
- `src/h2/`: klient HTTP/2 s multiplexováním, obousměrným řízením toku, stavovým automatem toků a vstupními body spojení, rozdělený na `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` a `stream.rs`; kódování a dekódování rámů i konstanty pocházejí z `hio_h2::frame`.
- `src/error.rs`: Uniﬁkovaný `ReqError`, chyby závislostí se transparentně forwardují.
- `tests/client.rs`: End-to-end testy HTTP/1.1, HTTP/2, upload souborů, redirecty, JSON, middleware, výchozí klient a TLS.
- `tests/read_timeout.rs`: případy vypršení časového limitu nečinnosti při čtení, resetu pomalých toků, oříznutí velkých těl, dědičnosti při přesměrování a vypuzení zombích spojení při multiplexování HTTP/2.
- `tests/h1.rs`: případy skenování zpráv a analýzy hlaviček HTTP/1.1.
- `tests/h2.rs`: Regresní testy HPACK kódování/dekódování, frame automat, řízení toku, zrušení a wake.
- `tests/pool.rs`: případy pronájmů v poolu spojení, horního limitu webů a recyklace.
- `tests/miri_mem.rs`: Zrušení, retry při polovině paketu, zrušení 100 streamů, resetování poolu a audit hustoty 1000 spojení.

## Testy

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Simulovaná část `tests/miri_mem.rs` běží v Miri pod Tree Borrows a přísnou kontrolou původu; skutečná loopback část na Linuxu a macOS vytvoří tisíc spojení udržovaných naživu, vypíše `ktls_cnt`, `user_tls_size`, `rss_delta_kb` a `kb_per_conn` a ověří, že počet deskriptorů se vrátí na počáteční hodnotu. Když je na Linuxu povoleno `ktls` a jádro již načetlo modul `tls`, má `ktls_cnt` být 1000 a `user_tls_size` 0; jinak se přejde zpět na TLS v uživatelském prostoru, kde každé spojení zabírá méně než 2 KB.

## Podrobnosti hodnocení výkonu

${ ./bench/detail.md }
