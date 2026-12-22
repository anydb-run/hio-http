# hio_req

Wątkowo-lokalny klient HTTP dla hio.

Zbija URL, pulę połączeń, komunikaty HTTP/1.1, multiplexowanie HTTP/2, HPACK, DNS, TLS i JSON na jednej warstwie, przy czym każdy komponent jest od siebie niezależny: każde połączenie należy wyłącznie do jednego rdzenia, a stan zarządzany jest przez `Rc`, `RefCell` i `Cell`; ścieżki gorące są bez bloków i operacji atomowych.

Warstwa wyższa pozwala pisać `get`, `post` i `.await` jak w typowym kliencie, a pod spodem nadal działa pula połączeń per rdzeń i multiplexowane połączenia; middleware jest łączone przez `AsyncFn` z Rusta 2024, cały łańcuch jest monomorfizowany w czasie kompilacji i nie generuje `Box<dyn ...>`.

## Ocena wydajności

${ ./bench.md }

## Główne cechy

- Pojedynczy rdzeń, bez bloków: pula połączeń, tablica strumieni i okna przepływu są modelowane według własności wątkowej – nie są współdzielone między rdzeniami.
- Wiele użyć połączeń: nieaktywne połączenia HTTP/1.1 są odzyskiwane per serwis; po opróżnieniu odpowiedzi `keep-alive` automatycznie wracają do puli; połączenia HTTP/2 pozostają stałe per serwis i są ponownie wykorzystywane.
- Automatyczne negocjowanie protokołu: TLS, zgodnie z `AlpnPolicy`, oferuje `h2` oraz `http/1.1`; po uzgodnieniu, na podstawie `alpn_protocol`, wybierane jest wielokanałowe przesyłanie lub połączenie oparte na wiadomościach; w przypadku tekstu jawnego można bezpośrednio wykorzystać wiedzę wstępną o HTTP/2.
- Zero-copy upload: `.body_file(file, offset, len)` korzysta z `send_file` na połączeniach jawnych lub odciążonych w jądrze; na TLS w przestrzeni użytkownika automatycznie przechodzi na szyfrowane odczyty i zapisy, nigdy nie omijając ochrony rekordów.
- Zero-copy receive: `chunk_managed` w HTTP/2 zwraca bezpośrednio zpoolowane bloki ramek; HTTP/1.1 kopiuje okno odczytu z połączenia i natychmiast je zwraca.
- Monomorfizowany middleware: `AsyncFn`, `Next`, `pipe` i `Middleware` tworzą rurociąg bez boxingowania; ponowienia, timeouty i nagłówki uwierzytelniania są inlinowane w czasie kompilacji.
- Ścisła ochrona komunikatów: konflikty `Content-Length`, współistnienie `Transfer-Encoding` i `Content-Length`, obs-fold oraz inne ryzyka request smuggling są odrzucane.
- Opcjonalny JSON: `sonic-rs` jest wprowadzane dopiero przy włączeniu funkcji `json`; domyślne zbudowanie nie zawiera zależności od JSON.
- Domyślna negocjacja treści i dekompresja strumieniowa: gdy wywołujący nie zadeklaruje jawnie `accept-encoding` i nie użyje `Range`/`HEAD`, automatycznie wysyłane są `zstd, br, gzip`, a treść odpowiedzi jest dekodowana przyrostowo w `chunk_managed`, `into_buf` i `json`; `auto_decompress(false)` zachowuje oryginalne skompresowane bajty, a niepowodzenie dekompresji uszkadza połączenie bez zwracania go do puli. Funkcjonalność `compress` jest domyślnie włączona.

## Użycie i interfejsy

Poniższy przykład odpowiada `examples/req_basic.rs` – uruchamia w-processowy serwer keep-alive na deterministycznym symulowanym backendzie, kolejno demonstrując middleware ponowień, middleware nagłówka uwierzytelniania, thread-local `get`/`post` oraz `into_buf`.

```rust
//! Demonstracja HTTP/1.1 na deterministycznym symulowanym backendzie.
//!
//! Program najpierw uruchamia w-processowy serwer keep-alive, celowo obcina pierwszą odpowiedź, żeby middleware ponowień miało robotę,
//! a następnie wysyła żądania zarówno przez typowany klient, jak i funkcje wygodne thread-local.
//! Cały czas bez dotykania rzeczywistych gniazd, więc kończy się natychmiast na każdej platformie.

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

/// Maksymalna liczba bajtów, które serwer demonstracyjny odczytuje jednorazowo.
const READ_CHUNK: usize = 4096;

/// Ciało odpowiedzi zwracane przez serwer po nawiązaniu normalnego połączenia.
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

    // Pierwsze żądanie spotyka obciętą odpowiedź – middleware ponowień otwiera nowe połączenie i osiąga sukces.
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

    // Middleware nagłówka wstrzykuje pole do zwykłego żądania.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Ścieżka wygodna korzysta z domyślnego klienta thread-local.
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

    // Konstruktor middleware to zwykła wartość; ten wiersz tylko demonstruje, że można skonstruować pomocniczą wartość nagłówka bez trzymania klienta.
    let _mid = header_mid("x-example", "value");
  });
}

/// Czyta kolejne bajty do `buf`, zwracając `false` po końcu wejścia.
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

/// Przeczytuje jeden nagłówek żądania i zwraca jego długość.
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

/// Obsługuje żądanie keep-alive; pierwsza odpowiedź jest celowo obcięta.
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

## Sterowanie funkcjonalnością

Domyślnie nie włączono żadnych opcjonalnych zależności.

- `json`: włącza kodowanie/dekodowanie `sonic-rs`, dodaje `.json_body()`, `Response::json()` i `DefaultResponse::json()`.
- `tls`: Włącza `hio_tls`, `rustls` oraz `webpki-roots`, dodając obsługę HTTPS, wbudowane certyfikaty zaufane Mozilli, negocjację ALPN, `ClientBuilder::with_tls_cfg` oraz `with_root_cert`.

kTLS nie posiada osobnej funkcjonalności `hio_req`: jest ona determinowana przez `hio_tls/ktls` w grafie zależności. `Client::ktls_conn_cnt()` oraz `user_tls_size()` informują o odciążeniu wolnych połączeń.

Włączaj w zależnościach `Cargo.toml` w miarę potrzeby, np. jednoczesne włączenie JSON i TLS: `features = ["json", "tls"]`.

## Klient

`ClientBuilder::new(driver)` przyjmuje sterownik; po zbudowaniu otrzymujemy klonowalny `Client`. Klonowanie zwiększa licznik referencji o jeden; wszystkie uchwaile dzielą pulę połączeń, parser i konfigurację TLS.

Zegar w `Client<D, C = SystemClock>` oraz `ClientBuilder<D, C = SystemClock>` jest parametrem generycznym; domyślnie używany jest zegar systemowy.

Popularne konfiguracje:

- `with_timeout(Duration)`: domyślny limit czasu dla całego żądania; `.timeout()` pozwala nadpisać per-żądanie.
- `with_read_timeout(Duration)`: Czas bezczynności dla pojedynczego odczytu; domyślnie `None`. Obejmuje uzgadnianie TLS, nagłówki odpowiedzi oraz odbieranie treści w blokach; po każdym odebraniu danych licznik jest automatycznie resetowany, a ciche, martwe połączenia HTTP/2 są automatycznie zamykane i usuwane. `.read_timeout()` pozwala nadpisać to ustawienie dla pojedynczego żądania.
- `with_pool_cfg(PoolCfg)`: górna granica nieaktywnych połączeń per serwis i globalnie, czas przeżycia nieaktywności.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` lub `H2PriorKnowledge`.
- `with_max_redirect(u32)`: domyślnie 5; ustawienie na 0 wyłącza podążanie za przekierowaniami.
- `with_resolver(Resolver)`: Zastępuje domyślny resolver DNS (domyślnie konfiguracja DNS systemu jest ładowana przez `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: Zastępuje zegar używany do znaczników czasu bezczynności i zmienia parametr zegara konstruktora na `C2`; w testach deterministycznych przekazuje się symulowany sterownik.
- `with_tls_cfg(ClientConfig)`: Używa pełnej konfiguracji rustls przygotowanej przez wywołującego (zastępując wbudowane certyfikaty zaufane); podczas tworzenia nadal nadpisuje `alpn_protocols` i włącza ekstrakcję kluczy ruchu.
- `with_root_cert(der)`: Dodaje dodatkowy punkt zaufania DER na wierzchu wbudowanych certyfikatów zaufanych Mozilla (`webpki-roots`).

Domyślnie włączone są wbudowane certyfikaty zaufane Mozilla (`webpki-roots`), dzięki czemu bezpośrednie żądania do popularnych witryn HTTPS nie wymagają dodatkowej konfiguracji. W przypadku certyfikatów samopodpisanych lub prywatnego CA można wywołać `.with_root_cert(der)`, aby dodać punkt zaufania, albo przez `.with_tls_cfg(cfg)` całkowicie dostosować konfigurację.

```rust
// Bezpośredni dostęp do publicznych witryn HTTPS przy użyciu wbudowanych certyfikatów zaufanych; w przypadku prywatnego CA można dodatkowo wywołać .with_root_cert(der), aby dodać punkt zaufania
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

`Client` udostępnia metody `get`, `post`, `put`, `delete`, `head`, `patch`, `options` oraz `request(method, url)`. Metody `RequestBuilder<'a, D, C>` są łańcuchowe, a adresy URL i pola wykorzystują `Cow` do pożyczania danych wywołującego:

- `header(name, value)`: Dodaje pole; nazwa jest konsekwentnie konwertowana na małe litery. Nazwa i wartość mogą być pożyczane jako `&str`, a przy maksymalnie 8 polach są one przechowywane inline.
- `body_buf(impl IoBuf)`: kopiuje widoczny prefiks do ciała w pamięci.
- `body_local(LocalBuf)`: przenosi ciało w pamięci bezpośrednio, bez kopiowania.
- `body_file(file, offset, len)`: używa zakresu pliku jako ciała żądania.
- `timeout(Duration)`: nadpisuje limit czasu dla bieżącego żądania.
- `read_timeout(Duration)`: Nadpisuje czas bezczynności odczytu dla bieżącego żądania.
- `json_body(&T)`: serializuje do ciała JSON i ustawia typ zawartości.
- `send()`: wysyła przez domyślny rurociąg.
- `send_with(mid)`: owija dodatkową warstwą middleware wokół `Client::execute`.
- `into_request()`: tylko parsuje URL i zwraca `Request`, ułatwiając składanie niestandardowych usług.

`Response` udostępnia:

- `status()`: Zwraca `StatusCode`, który można odczytać przez `as_u16()` i `reason()`, a jego kategorię sprawdzić przez `is_success()` / `is_bodyless()`.
- `header(name)`: szuka pierwszego pola według nazwy, niezależnie od wielkości liter.
- `header_li()`: Zwraca iterator bez alokacji, który iteruje po wszystkich polach w kolejności występowania.
- `chunk_managed()`: zwraca kolejny kawałek `LocalBuf`; po zakończeniu zwraca `None`.
- `into_buf()`: Agreguje pozostałą część treści odpowiedzi w jeden `LocalBuf`. Domyślna odpowiedź klienta przechowuje już pełną treść odpowiedzi, więc jej `into_buf()` synchronicznie zwraca bufor, bez opakowywania w `Result`.
- `json::<T>()`: dekoduje pozostałe ciało odpowiedzi z JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: Odczytuje lub dynamicznie dostosowuje czas bezczynności przy odbieraniu dalszej treści odpowiedzi.

Typy treści żądania, metody, kodu statusu oraz par nagłówków to odpowiednio `Body`, `Method`, `StatusCode` i `HeaderPair`. `Method` i `StatusCode` pochodzą z `hio_http_base::vocab` i są współdzielone z serwerem. Rozszerzone metody tworzy się za pomocą `custom_method(name)`, która weryfikuje je zgodnie ze składnią tokenów z RFC 9110 i zwraca wariant metody oraz oryginalny token; `method(name)` konstruktora bezpośrednio zastępuje metodę.

## Middleware

Middleware opiera się na `AsyncFn`: usługa to dowolny `AsyncFn(Request) -> Result<Response>`, a middleware to `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` łączy oba, a `Middleware` dalej owija wynik składu; cały łańcuch jest bez dysponowania dynamicznego.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware wymagający zapisania konfiguracji implementuje `Mid`: jego metoda `run` przyjmuje wewnętrzną usługę jako parametr generyczny, więc funkcje pomocnicze nie muszą nazywać konkretnego typu usługi – pozostaje pełna monomorfizacja.

- `retry_mid(RetryCfg)`: Ponawia tylko żądania idempotentne; domyślnie próbuje dwukrotnie. `RetryCfg` obsługuje `with_max_retry`, `with_delay` i `with_backoff`, a wbudowane kryteria obejmują `UnexpectedEof`, reset połączenia, zerwane połączenie oraz przekroczenie czasu oczekiwania. Żądania, których treści odpowiedzi nie można odtworzyć (np. otwarte pliki), nie są ponawiane.
- `timeout_mid(Duration)`: limit czasu dla pojedynczej próby; po przekroczeniu zwraca `ReqError::Timeout`.
- `header_mid(name, value)`: wstrzykiwane, gdy pole jest nieobecne.
- `bearer_auth_mid(token)`: wstrzykuje `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` podłącza surowe middleware `AsyncFn`, a `Middleware::with_mid` podłącza konstruktory `Mid`; oba można łączyć łańcuchowo na przemian.

## Domyślny thread-local klient

`install_default_client(client)` instaluje konkretnego klienta w bieżącym wątku; `clear_default_client()` go usuwa. Następnie można bezpośrednio wywoływać funkcje wolne, bez jawnego trzymania klienta:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Funkcje swobodne obejmują `get`, `post`, `put`, `delete`, `head`, `patch`, `options` oraz `request(method, url)`; zwracają one `DefaultRequestBuilder`, a po wysłaniu otrzymuje się `DefaultResponse`. Domyślny slot jest przechowywany za pomocą `thread_local! { LazyCell<RefCell<Option<...>>> }` i nie jest alokowany, gdy nie jest używany.

Ta wygodna ścieżka wymaga usunięcia konkretnego typu sterownika, więc każde wywołanie boxuje lokalny future; typowany `Client` i cały rurociąg middleware pozostają bez boxingowania. Gdy klient nie jest zainstalowany, wysłanie zwraca `ReqError::NoDefaultClient`.

## Wiele użyć połączeń i negocjacja protokołu

Połączenia HTTP/1.1 są umieszczane w `ConnPool` według witryny. Gdy ciało odpowiedzi zostanie w pełni odczytane i `keep-alive` jest aktywne, wynajem wraca do puli za pomocą `mark_reusable`; jeśli nagłówek żądania zawiera `Connection: close`, połączenie nie wraca do puli nawet gdy odpowiedź deklaruje połączenie trwałe – połączenia odrzucone wcześniej, z błędami protokołu lub przekroczeniem czasu oczekiwania są zamykane natychmiast. Hak odśmiecania o częstotliwości 1 Hz na wykonawcy usuwa przeterminowane puste połączenia; `Client::idle_conn_cnt()` i `idle_site_cnt()` umożliwiają obserwację stanu puli, a `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` i `driver` to pozostałe punkty obserwacji.

Połączenia HTTP/2 są przechowywane według witryn w jednordzeniowym mapowaniu, a wiele żądań na tym samym połączeniu posiada niezależne instancje `H2Stream`. Po otrzymaniu `GOAWAY`, niepowodzeniu transmisji lub zamknięciu połączenia następne wyszukiwanie usunie je i utworzy nowe w razie potrzeby; mapowanie ma limit liczby witryn, a po jego przekroczeniu najpierw są usuwane niedostępne połączenia. Liczba jednoczesnych strumieni jest liczona zgodnie z RFC 9113 §5.1.2: strumienie, po których lokalnie wysłano `END_STREAM`, nadal są uznawane za half-closed i zajmują zasoby po stronie zdalnej, dopóki strumień odpowiedzi również się nie zakończy. Pośrednie odpowiedzi `1xx` są odrzucane i nie wliczane do limitu jednoczesnych strumieni; odpowiedzi `1xx` z `END_STREAM` oraz ich liczba przekraczająca 8 są traktowane jako błąd strumienia i powodują reset; `te` jest przekazywane tylko, gdy jego wartość to `trailers`, a pozostałe pola związane z połączeniem nie są przesyłane. Spóźnione komunikaty `DATA` na zamkniętym strumieniu nadal uwzględniane są w oknie połączenia, a ich limit jest zwracany partiami zgodnie z połową okna, analogicznie do standardowej ścieżki odbioru, bez zwiększania liczby komunikatów `WINDOW_UPDATE` dla każdej ramki.

Przy wyborze protokołu:

- Komunikacja jawna + `H2PriorKnowledge`: bezpośrednio dekomponuje `TcpStream` i wysyła prior knowledge HTTP/2.
- Komunikacja jawna + inne strategie: używa HTTP/1.1.
- TLS: po nawiązaniu połączenia odczytywany jest ALPN; jeśli wynegocjowano `h2`, strumień TLS jest dzielony i przechodzony do HTTP/2. Gdy `H2PriorKnowledge` nie wynegocjowało `h2`, zwracany jest błąd protokołu; w pozostałych strategiach następuje powrót do HTTP/1.1.

Gdy host URL to literal IPv4 lub IPv6, połączenie jest nawiązywane bezpośrednio, bez zapytania DNS; pozostałe hosty są obsługiwane według Happy Eyeballs v2 z RFC 8305: równoległe zapytania AAAA i A, przeplatanie według rodziny, inicjowanie kolejnego połączenia co 250 ms; pierwszy sukces wygrywa i anuluje pozostałe próby. Awaria lub puste zapytanie jednej rodziny nie blokuje drugiej.

Przekierowania domyślnie do 5 skoków; obsługiwane są 301, 302, 303, 307, 308. Przy 303 oraz 301/302 nieidempotentne żądania są konwertowane do `GET` z odrzuceniem ciała, a pola opisujące ciało są usuwane; 307/308 zachowują metodę i powtarzalne ciało – gdy nie można powtórzyć, odpowiedź zwracana jest bez zmian. Relatywne `Location` są scalane według RFC 3986; odwołania tylko do fragmentu typu `#fragment` zachowują bieżącą ścieżkę i łańcuch zapytania; przekroczenie źródła usuwa pola `authorization`, `cookie`, `proxy-authorization` i stary `host`. Po wyczerpaniu skoków zwracane jest `ReqError::TooManyRedirect`; ustawienie `with_max_redirect` na 0 wyłącza podążanie i zwraca bezpośrednio odpowiedź `3xx`.

## Układ plików

- `src/client/`: klient, konstruktory, żądania i odpowiedzi, domyślny klient oraz dystrybucja protokołów. Zgodnie z odpowiedzialnością podzielono na `mod.rs` (rdzeń klienta i dystrybucja protokołów), `builder.rs` (strategie klienta i konfiguracja TLS), `h2_pool.rs` (tabela połączeń multipleksowanych i czyszczenie pustych połączeń), `request.rs` (model żądania i konstruktory), `response.rs` (nagłówki odpowiedzi i strumieniowe ciała odpowiedzi), `conn.rs` (transmisja i wynajem połączeń), `redirect.rs` (ponowna wysyłka przekierowań) oraz `default.rs` (domyślny klient dla wątku).
- `src/mid.rs`: middleware `AsyncFn`, `Next`, `pipe`, `Middleware` oraz ponowienia, timeouty i wstrzykiwanie nagłówków.
- `src/auth.rs`: parsowanie URL i 24-bajtowy inline authority.
- `src/pool/`: pula pustych połączeń kontrolowana według
- `src/h1/`: widok nagłówków HTTP/1.1, odczyt w kawałkach i kodowanie żądań, podzielone na `scan.rs`, `head.rs`, `conn.rs` i `encode.rs`; ogólna gramatyka i okno odczytu pochodzą z `hio_http1`, a `scan.rs` zawiera jedynie cienką kapsułkę specyficzną dla HTTP/1.1.
- `src/h2/`: multipleksowanie klienta HTTP/2, dwukierunkowa kontrola przepływu, maszyna stanów strumieni i punkt wejścia połączenia, podzielone na `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` i `stream.rs`; kodowanie i dekodowanie ramek oraz stałe pochodzą z `hio_h2::frame`.
- `src/error.rs`: zjednoczone `ReqError`, przezroczyste przekazywanie błędów zależności.
- `tests/client.rs`: przypadki end-to-end dla HTTP/1.1, HTTP/2, uploadu plików, przekierowań, JSON, middleware, domyślnego klienta i TLS.
- `tests/read_timeout.rs`: przypadki testowe: czas wygaśnięcia przy bezczynym odczycie, reset wolnych strumieni, przycinanie dużych ciał, dziedziczenie przekierowań i usuwanie nieaktywnych połączeń w multipleksacji HTTP/2.
- `tests/h1.rs`: przypadki testowe skanowania komunikatów i analizy nagłówków HTTP/1.1.
- `tests/h2.rs`: przypadki regresyjne kodowania HPACK, automatów ramek, sterowania przepływem, anulowania i budzenia.
- `tests/pool.rs`: przypadki testowe dzierżawy w puli połączeń, limitów per witryna i odzyskiwania zasobów.
- `tests/miri_mem.rs`: anulowanie, ponowienie połów pakietu, anulowanie stu strumieni, odzyskiwanie do zera i audyt gęstości tysiąca połączeń.

## Testy

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Część symulacyjna `tests/miri_mem.rs` działa pod Miri z Tree Borrows i ścisłym sprawdzaniem provenancji; część z prawdziwą pętlą loopback na Linuxie i macOSu tworzy tysiąc połączeń keep-alive, wypisuje `ktls_cnt`, `user_tls_size`, `rss_delta_kb` i `kb_per_conn` oraz sprawdza, że liczba deskryptorów wróciła do stanu początkowego. Na Linuxie z włączonym `ktls` i załadowanym modułem `tls` w jądrze `ktls_cnt` powinno wynosić 1000, a `user_tls_size` 0; w przeciwnym razie wraca się do TLS w przestrzeni użytkownika, z zużyciem poniżej 2 KB per połączenie.

## Szczegóły pomiarów wydajności

${ ./bench/detail.md }
