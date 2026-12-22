# hio_req

A hio szál-specifikus HTTP-kliense.

A URL-t és a kapcsolatkezelési medencét, az HTTP/1.1-közleményeket, az HTTP/2 multiplexolást, a HPACK-ot, a DNS-t, az TLS-t és a JSON-t egy rétegbe helyezi, de minden komponens egymástól elválasztható: minden kapcsolathoz csak egyetlen mag tartozik, az állapotot `Rc`, `RefCell` és `Cell` kezeli, a forró úton nincs zárolás és atomi művelet.

A felső rétegben a szokásos kliensekhez hasonlóan írhatók `get`, `post` és `.await` hívások, alulra pedig továbbra is a magonkénti kapcsolatkezelési medence és a multiplexolt kapcsolatok újrahasznosításával működik; a middleware-eket a Rust 2024 `AsyncFn`-jei fogják össze, az egész lánc fordási időben monomorfizálódik, nem jön létre `Box<dyn ...>`.

## Teljesítményértékelés

${ ./bench.md }

## Főbb jellemzők

- Magonkénti zárolásmentes: a kapcsolatkezelési medence, az áramtáblázat és a forgalmi ablak mind a szál tulajdonjoga alapján modellezett, nem oszlik meg magok között.
- Kapcsolat-újrahasznosítás: az HTTP/1.1 inaktív kapcsolatok siteonként kerülnek visszakerülésre, a `keep-alive` válaszok kiürítése után automatikusan visszatérnek a medencébe; az HTTP/2 kapcsolatok siteonként perzisztensek és újrahasznosíthatók.
- Protokoll-automatikus egyeztetés: a TLS az `AlpnPolicy` szerint kínálja a `h2`-t és az `http/1.1`-et, a kézrázást követően az `alpn_protocol` alapján választ multiplexolt vagy közleményszerű kapcsolatot; szöveges módban közvetlenül használható az HTTP/2 előzetes tudás.
- Zéró másolású feltöltés: a `.body_file(file, offset, len)` szöveges vagy kernel-offload kapcsolaton a `send_file`-t használja; user-space TLS-en automatikusan visszatér titkosított írás/olvasásra, soha nem kerül meg a rekordvédelem.
- Zéró másolású fogadás: az HTTP/2 `chunk_managed` közvetlenül visszaadja a medencézett keretdarabot; az HTTP/1.1 a kapcsolati olvasási ablakból egyetlen másolatot készít, majd azonnal visszaadja az ablakot.
- Monomorf middleware: az `AsyncFn`, `Next`, `pipe` és a `Middleware` nulladobozozású csövet alkot, az újrapróbálás, az időtúllépés és a hitelesítési fejlépek mind fordási időben inlinálnak.
- Szigorú közleményvédelem: az ütköző `Content-Length`, a `Transfer-Encoding` és `Content-Length` egyidejű jelenléte, az obs-fold és más kérésrabló kockázatok mind elutasításra kerülnek.
- Opcionális JSON: csak a `json` funkció engedélyezése esetén vonja be a `sonic-rs`-t, az alapértelmezett buildben nincs JSON-függőség.
- Alapértelmezett tartalomtárgyalás és folyamatos dekódolás: ha a hívó fél nem adja meg expliciten az `accept-encoding`-et, és nem használ `Range`/`HEAD`-et, automatikusan `zstd, br, gzip` értéket küld; a választestet a `chunk_managed`, az `into_buf` és a `json` útvonalakon fokozatosan dekódolják. Az `auto_decompress(false)` megőrzi az eredeti tömörített bájtokat; dekódolási hiba esetén a kapcsolat tönkremegy, és nem kerül vissza a kapcsolattárolóba. A `compress` funkció alapértelmezés szerint engedélyezett.

## Használat és interfészek

Az alábbi példa a `examples/req_basic.rs` mintát követi: determinisztikus szimulált hátlapon indít keep-alive szervert, majd sorban bemutatja az újrapróbáló middlewared, a hitelesítési fejléc-middlewared, a szállokális `get`/`post` hívásokat és az `into_buf`-ot.

```rust
//! HTTP/1.1 demó determinisztikus szimulált hátlapon.
//!
//! A program először processzen belüli keep-alive szervert indít, szándékosan levágja az első választ, hogy az újrapróbáló middleware-nek legyen mit tennie,
//! majd tippezett kliens és szállokális kényelmi függvényeken keresztül ad kéréseket.
//! A teljes folyamat nem érint valódi socketeket, így bármilyen platformon azonnal lefut.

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

/// A demószerver egyetlen olvasási ciklusának maximális bájtszáma.
const READ_CHUNK: usize = 4096;

/// A válasz törzse, amelyet a szerver normál kapcsolat után visszaküld.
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

    // Az első kérés egy levágott válaszba ütközik, az újrapróbáló middleware új kapcsolatot nyit, és az sikeresen elvégezi.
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

    // A fejlécmiddleware egy mezőt injektál egy sima kérésbe.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // A kényelmi útvonal a szállokális alapértelmezett klienst használja.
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

    // A middleware konstruktor csak egy sima érték; ez a sor csak azt mutatja, hogy a klient tárolása nélkül is létrehozható egy fejléckiegészítő érték.
    let _mid = header_mid("x-example", "value");
  });
}

/// További byte-ok olvasása a `buf`-ba, végekor `false`-t ad vissza.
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

/// Egy kérésfej beolvasása és hosszának visszaadása.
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

/// Keep-alive kérések kiszolgálása; az első válasz szándékosan levágott.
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

## Jellemzőkapcsolók

Alapértelmezetten nincs engedélyezve opcionális függőség sem.

- `json`: engedélyezi a `sonic-rs` kódolást/dekódolást, hozzáadja a `.json_body()`-t, a `Response::json()`-t és a `DefaultResponse::json()`-t.
- `tls`: engedélyezi a `hio_tls`, a `rustls` és a `webpki-roots` használatát; hozzáadja az HTTPS-t, a beépített Mozilla-gyökértanúsítványokat, az ALPN-tárgyalást, a `ClientBuilder::with_tls_cfg` és a `with_root_cert` lehetőséget.

A kTLS-hez nincs külön `hio_req` jellemző: ezt a függőségi grafikonban szereplő `hio_tls/ktls` határozza meg. A `Client::ktls_conn_cnt()` és a `user_tls_size()` az üres kapcsolatok hardveres leterhelését jelzi.

A `Cargo.toml` függőségeiben igény szerint nyitható meg, például a JSON és TLS egyidejű engedélyezéséhez: `features = ["json", "tls"]`.

## Klient

A `ClientBuilder::new(driver)` egy meghajtót vesz fel, építés után klónozható `Client`-et ad. A klónozás csak egy referenciaszámlálót növel, minden kezelő megosztja a kapcsolatkezelési medencét, a parsert és a TLS-konfigurációt.

A `Client<D, C = SystemClock>` és a `ClientBuilder<D, C = SystemClock>` órája generikus paraméter; alapértelmezés szerint a rendszeróra szerepel.

Gyakori beállítások:

- `with_timeout(Duration)`: egy teljes kérésre vonatkozó alapértelmezett határidő, amelyet a `.timeout()` kérésenként felülírhat.
- `with_read_timeout(Duration)`: az adott olvasás üresjárat-időtúllépése, alapértelmezés szerint `None`; lefedi a TLS-kézfogást, a válaszfejlécet és a választest tömbönkénti fogadását. Minden adatbejövételkor automatikusan újraindul, az HTTP/2 néma, halott kapcsolatai automatikusan bezáródnak és eltávolítandóvá válnak; a `.read_timeout()` kérésenként felülírható.
- `with_pool_cfg(PoolCfg)`: siteonkénti és globális inaktív kapcsolatok felső korlátja, inaktív élettartama.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` vagy `H2PriorKnowledge`.
- `with_max_redirect(u32)`: alapértelmezetten 5; 0-ra állítva nem követi az átirányításokat.
- `with_resolver(Resolver)`: lecserli az alapértelmezett DNS-feloldót (alapértelmezés szerint a `load_system_cfg` betölti a rendszer DNS-beállításait).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: lecserli az üresjárat-időbélyegzéshez használt órát, és a konstruktor óraparaméterét `C2`-re módosítja; determinisztikus tesztekben szimulált meghajtót adhat meg.
- `with_tls_cfg(ClientConfig)`: a hívó által összeállított teljes rustls-konfigurációt használja (felülírva a beépített gyökértanúsítványokat); összeállítás közben továbbra is felülírja az `alpn_protocols` értéket, és engedélyezi az adatforgalmi kulcsok kinyerését.
- `with_root_cert(der)`: egy további DER-alapú megbízhatósági horgonyt ad hozzá a beépített Mozilla-gyökértanúsítványokhoz (`webpki-roots`).

Alapértelmezés szerint engedélyezve van a beépített Mozilla-gyökértanúsítványok (`webpki-roots`) használata, így a gyakori HTTPS-oldalak közvetlenül, további konfiguráció nélkül érhetők el. Saját aláírt vagy magán CA esetén a `.with_root_cert(der)` hívásával további megbízhatósági horgony adható hozzá, vagy a `.with_tls_cfg(cfg)` segítségével teljesen testreszabható a konfiguráció.

```rust
// Közvetlenül a beépített gyökértanúsítványokkal érhető el a nyilvános HTTPS; magán CA esetén további megbízhatósági horgony adható hozzá a .with_root_cert(der) hívásával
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

A `Client` a következőket biztosítja: `get`, `post`, `put`, `delete`, `head`, `patch`, `options` és `request(method, url)`. A `RequestBuilder<'a, D, C>` összes módszere láncolható; az URL-ek és mezők `Cow` segítségével kölcsönzik a hívó bemenetét:

- `header(name, value)`: további mezőt ad hozzá; a nevek egységesen kisbetűre alakulnak. A név és az érték `&str` referenciaként is megadható; legfeljebb 8 mező esetén inline módon kerülnek tárolásra.
- `body_buf(impl IoBuf)`: a látható előtagot memóriabeli törzsként másolja.
- `body_local(LocalBuf)`: közvetlenül átadja a memóriabeli törzst, további másolás nélkül.
- `body_file(file, offset, len)`: fájli tartományt használ kéréstörzsként.
- `timeout(Duration)`: felülírja az aktuális kérés határidejét.
- `read_timeout(Duration)`: felülírja az aktuális kérés olvasási üresjárat-időtúllépését.
- `json_body(&T)`: JSON-törzsként sorosítja és beállítja a tartalom típusát.
- `send()`: az alapértelmezett csövön keresztül küldi.
- `send_with(mid)`: a `Client::execute`-en kívül egy további middleware-réteget tesz köré.
- `into_request()`: csak a URL-t parsesz és `Request`-et ad vissza, így egyedi szolgáltatási kombinációkhoz használható.

A `Response` a következőket teszi elérhetővé:

- `status()`: `StatusCode`; az `as_u16()` és a `reason()` segítségével lekérdezhető, az `is_success()` / `is_bodyless()` pedig meghatározza a kategóriáját.
- `header(name)`: név alapján az első mezőt keresi, kis- és nagybetűk közötti különbségtétel nélkül.
- `header_li()`: nullakiosztású iterátort ad vissza, amely sorrendben végigmegy az összes mezőn.
- `chunk_managed()`: a következő `LocalBuf` darabot adja vissza, végén `None`-t.
- `into_buf()`: az összes fennmaradó választestet egyetlen `LocalBuf`-ba gyűjti össze. Alapértelmezés szerint a kliens válasza már tartalmazza a teljes választestet, ezért az `into_buf()` szinkronosan adja vissza a puffert, és nem csomagolja `Result`-ba.
- `json::<T>()`: a maradék választörzset JSONként dekódolja.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: lekérdezi vagy dinamikusan módosítja a további választest fogadásának üresjárat-időtúllépését.

A kérés testének, a módszernek, az állapotkódnak és a fejlécpárnak a típusa rendre `Body`, `Method`, `StatusCode` és `HeaderPair`. A `Method` és a `StatusCode` a `hio_http_base::vocab` modulból származik, és közös a szerverrel. Egyéni módszerek a `custom_method(name)` segítségével hozhatók létre; az RFC 9110 token-szintaxisa szerint érvényesítve a módszerváltozatot és az eredeti tokent adja vissza. A konstruktor `method(name)` módszere közvetlenül lecseréli a módszert.

## Middleware

A middleware az `AsyncFn`-en alapul: a szolgáltatás bármilyen `AsyncFn(Request) -> Result<Response>`, a middleware pedig `AsyncFn(Request, Next<&S>) -> Result<Response>`. A `pipe` a kettőt kombinálja, a `Middleware` pedig tovább csomagolja az eredményt, az egész láncban nincs dinamikus elosztás.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

A konfigurációt mentő middleware-k a `Mid`-et használják: a `run` metódusa a belső szolgáltatást általános paraméterként adja meg, így a segédfüggvényeknek nem kell a konkrét szolgáltatástípust nevezniük, mégis teljesen monomorfizált marad.

- `retry_mid(RetryCfg)`: csak az idempotens módszereket próbálja meg újra; alapértelmezés szerint kétszer. A `RetryCfg` támogatja a `with_max_retry`, a `with_delay` és a `with_backoff` beállításokat; beépített feltételei lefedik az `UnexpectedEof`-t, a kapcsolatújraállítást, a csőmegszakítást és az időtúllépést. Az újra elküldhetetlen választestű kérések (pl. megnyitott fájlok) nem kerülnek újrapróbálásra.
- `timeout_mid(Duration)`: egy próbálkozás határideje, időtúllépés esetén `ReqError::Timeout`-ot ad vissza.
- `header_mid(name, value)`: ha hiányzik a mező, injektálja.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` mezőt injektál.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

A `Middleware::with` nyers `AsyncFn` middlewaredet csatlakoztat, a `Middleware::with_mid` pedig `Mid` konstruktorokat; a kettő váltakozva láncolható.

## Szállokális alapértelmezett klient

Az `install_default_client(client)` egy konkrét klienst telepít az aktuális szálra, a `clear_default_client()` eltávolítja. Ezután szabad függvények közvetlenül hívhatók, nincs szükség explicit módon klienta tárolni:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

A szabad függvények közé tartozik a `get`, a `post`, a `put`, a `delete`, a `head`, a `patch`, az `options` és a `request(method, url)`. Ezek `DefaultRequestBuilder`-t adnak vissza, amelynek elküldése után `DefaultResponse` érkezik. Az alapértelmezett helyet a `thread_local! { LazyCell<RefCell<Option<...>>> }` őrzi; használat nélkül nem történik memóriaallokáció.

Ez a kényelmi útvonal a konkrét meghajtótípus eltávolítását igényli, így minden hívás egy helyi future-t dobozol; a tippezett `Client` és a teljes middleware-cső nulla dobozozást biztosít. Ha nincs telepített klient, a küldés `ReqError::NoDefaultClient`-t ad vissza.

## Kapcsolat-újrahasznosítás és protokoll-egyeztetés

Az HTTP/1.1 kapcsolatok webhelyenként kerülnek a `ConnPool`-ba. Ha a választest teljesen kiolvasásra került, és a `keep-alive` érvényes, a bérletet a `mark_reusable` visszahelyezi a poolba; ha a kérésfejlécben `Connection: close` szerepel, akkor a kapcsolat akkor sem kerül vissza a poolba, ha a válasz tartós kapcsolatot jelez – ilyenkor előzetesen eldobásra kerül. A protokollhiba vagy időtúllépés miatt létrejött kapcsolatokat közvetlenül bezárják. A végrehajtón futó, 1 Hz-es visszanyerési horog eltávolítja a lejárt üres kapcsolatokat; a `Client::idle_conn_cnt()` és az `idle_site_cnt()` segítségével figyelhető a pool állapota. További megfigyelési pontok a `h2_conn_cnt`, a `buf_live_block_cnt`, a `buf_pool` és a `driver`.

Az HTTP/2 kapcsolatok hostonként egy maghoz rendelt táblázatban tárolódnak; ugyanazon a kapcsolaton futó több kérés mindegyike saját, független `H2Stream` példányt tart. Ha a kapcsolat `GOAWAY` üzenetet kap, a továbbítás hiba, vagy bezárul, a következő keresés eltávolítja azt, és szükség esetén újat hoz létre. A táblázat hostszámkorlátja van; túllépés esetén először a nem használható kapcsolatokat szorítja ki. Az egyidejű folyamatok számát az RFC 9113 §5.1.2 szerinti nyilvántartott folyamatok alapján számolják: a helyileg már `END_STREAM`-nel lezárt folyamatok továbbra is half-closed státuszúak, és addig foglalják a másik fél kapacitását, amíg a válasz irányában is be nem fejeződnek. Az `1xx` közötti válaszokat eldobják, és nem számítják az egyidejűségi korlátba; az `END_STREAM`-mel érkező `1xx`-eket és a nyolcnál több `1xx`-et folyamathibaként visszaállítják. A `te`-t csak akkor továbbítják, ha értéke `trailers`; a többi kapcsolathoz tartozó mezőt nem viszik tovább. A bezárt folyamaton késve érkező `DATA`-t továbbra is beleszámítják a kapcsolati ablakba; keretét a normál fogadási útvonalhoz hasonlóan, félablaknyi adagokban adják vissza, így nem növelik keretenként a `WINDOW_UPDATE` üzenetszámát.

Protokollválasztásnál:

- Szöveges mód + `H2PriorKnowledge`: közvetlenül szétválasztja a `TcpStream`-et, HTTP/2 előzetes tudást küld.
- Szöveges mód + más stratégia: HTTP/1.1-et használ.
- TLS: a kézfogás után elolvassa az ALPN-értéket; ha az `h2`-t sikerül egyeztetni, a TLS-folyamot HTTP/2-re bontja. Ha a `H2PriorKnowledge` nem egyezik meg az `h2`-ről, közvetlenül protokollhibát ad vissza; egyéb stratégiák esetén HTTP/1.1-re áll vissza.

Ha a URL hostja IPv4- vagy IPv6-literál, közvetlen csatlakozás történik DNS-keresés nélkül; a többi hostot az RFC 8305 Happy Eyeballs v2 szerint kezeli: párhuzamosan keres AAAA és A rekordokat, családok szerint átszőtt sorrendben, 250 ms-enként indít egy új kapcsolatot, az első sikeres nyer és lemondja a többit. Egy család sikertelen vagy üres keresése sem lassítja a másik családot.

Az átirányítás alapértelmezetten max. 5 ugrás, 301, 302, 303, 307 és 308 támogatása. A 303 és a 301/302 nem idempotens kérései `GET`-re alakulnak, a kéréstörzs elvetetik, a törzst leíró mezők is törlődnek; a 307/308 megtartja a módszert és a újrafuttatható kéréstörzset, ha nem újrafuttatható, az eredeti választ adja vissza. A relatív `Location`-t az RFC 3986 szerint egyesíti, a `#fragment`-szerű, csupán darabra mutató hivatkozások megőrzik az aktuális útvonalat és lekérdezési sztringet, források közötti ugrásnál az `authorization`, `cookie`, `proxy-authorization` és a régi `host` mezők törlődnek. Ha a ugrások kimerülnek, `ReqError::TooManyRedirect`-t ad vissza; a `with_max_redirect` 0-ra állítása esetén nem követi az átirányítást, közvetlenül `3xx` választ ad vissza.

## Fájlszerkezet

- `src/client/`: kliens, építő, kérések és válaszok, alapértelmezett kliens és protokollkiszolgálás. Feladatszerinti bontás: `mod.rs` (a kliens magja és a protokollkiszolgálás), `builder.rs` (a kliens stratégiái és TLS-konfigurációja), `h2_pool.rs` (többszörös használatú összeköttetésekről szóló táblázat és inaktív tisztítás), `request.rs` (kérésmodell és építő), `response.rs` (válaszfejlécek és folyamatos választestek), `conn.rs` (továbbítás és összeköttetés-leszállítás), `redirect.rs` (újrahelyezés újrafeldolgozása), `default.rs` (szálhelyi alapértelmezett kliens).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware`, újrapróbálás, időtúllépés, fejlécinjekció.
- `src/auth.rs`: URL-parselés és 24 bájtos inline authority.
- `src/pool/`: hostonkénti és összmennyiség-alapú szabályozású inaktív összeköttetés-pool és visszanyerési horogok, bontás: `mod.rs` (stratégia), `inner.rs` (hosttáblázat és LRU-gödör), `lease.rs` (pool-kezelők és leszállítások), `reclaim.rs` (visszanyerési horogok).
- `src/h1/`: HTTP/1.1 fejlécnézet, darabolt olvasás és kérésenkódolás, bontás: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; az általános szintaxis és az olvasási ablak a `hio_http1` könyvtárból származik, `scan.rs` csak az HTTP/1.1 specifikus vékony burkolatot tartja meg.
- `src/h2/`: HTTP/2 kliens-többszörös használat, kétirányú áramlás-vezérlés, folyamatállapot-gép és összeköttetési belépési pontok, bontás: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; a keretek kódolása/dekódolása és az állandók a `hio_h2::frame` könyvtárból származnak.
- `src/error.rs`: egységes `ReqError`, függőségi hibák átlátszó továbbítása.
- `tests/client.rs`: HTTP/1.1, HTTP/2, fájlfeltöltés, átirányítás, JSON, middleware, alapértelmezett klient és TLS végponttól végpontig tesztelések.
- `tests/read_timeout.rs`: az olvasási inaktivitási időtúllépés, a lassú folyamatok visszaállítása, a nagy testű válaszok csonkítása, az újrahelyezések öröklése, valamint az HTTP/2 többszörös használat során létrejövő zombi összeköttetések eltávolítása elleni tesztesetek.
- `tests/h1.rs`: HTTP/1.1-üzenetek beolvasásának és fejlécek elemzésének tesztesetei.
- `tests/h2.rs`: HPACK kódolás/dekódolás, keret-állapotgépezet, forgalomirányítás, lemondás és ébresztés regressziós tesztelések.
- `tests/pool.rs`: az összeköttetés-pool leszállításának, a hostkorlátnak és a visszanyerésnek a tesztesetei.
- `tests/miri_mem.rs`: lemondás, félkész csomag újrapróbálása, száz áram lemondása, visszaállítás nullázása és ezer kapcsolatos sűrűségvizsgálat.

## Tesztelés

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

A `tests/miri_mem.rs` szimulációs része a Miri Tree Borrows és szigorú forrásellenőrzés alatt fut; a valódi loopback része Linuxon és macOS-on ezer keep-alive kapcsolatot állít, kinyomtatja a `ktls_cnt`-et, `user_tls_size`-t, `rss_delta_kb`-t és `kb_per_conn`-t, és ellenőrzi, hogy a deskriptorok száma visszatért az induláshoz. Amikor Linuxon `ktls` engedélyezve van és a kernel betöltötte a `tls` modult, a `ktls_cnt` legyen 1000, a `user_tls_size` 0; egyébként user-space TLS-re tér vissza, kapcsolatanként 2 KB-nál kevesebb foglalással.

## Teljesítményértékelés részletei

${ ./bench/detail.md }
