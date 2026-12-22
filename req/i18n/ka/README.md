# hio_req

hio-ს ნაწარმის-ლოკალური HTTP კლიენტი.

ის URL-ს, მიერთების აუზს, HTTP/1.1 შეტყობენებს, HTTP/2 მულტიპლექსირებას, HPACK-ს, DNS-ს, TLS-ს და JSON-ს ერთ სართულზე აერთიანებს, თუმცა თითოეული კომპონენტი მარტოხეულია: თითოეული მიერთება მხოლოდ ერთ კერას ეკუთვნის, მდგომარეობას `Rc`, `RefCell`, `Cell` მართავს, ცხელი გზაზე კი ღობილები და ატომური ოპერაციები არ არის.

ზედა ფენა ჩვეულებრივ კლიენტს მსგავსადაა – `get`, `post` და `.await` იწერება; ქვედა ფენა კვლავ იყენებს ერთკერის მიერთების აუზს და მულტიპლექსირებულ მიერთებებს; middleware Rust 2024-ის `AsyncFn`-ით კომბინირდება, მთლიანი ჯაჭვი კომპილაციის დროს მონოსტატიზდება და `Box<dyn ...>` არ ქმნის.

## პერფორმანსის შეფასება

${ ./bench.md }

## ძირითადი მახასიათებლები

- ერთკერა, ღობილამოც: მიერთების აუზი, ნაკადის ცხრილი და სირჩოს ფანჯარა ყველა ფილარის მფლობლობით არის მოდელირებული და კერებს შორის არ იზიარება.
- მიერთების ხელახლა გამოყენება: HTTP/1.1 სიცარიელის მიერთებები საიტების მიხედვით აუზში ბრუნდება, `keep-alive` პასუხის გამორუგების შემდეგ ავტომატურად მიერთების აუზში ადის; HTTP/2 მიერთებები საიტების მიხედვით მუდმივია და ხელახლა გამოიყენება.
- პროტოკოლის ავტომატური შეთანხმება: TLS `AlpnPolicy`-ის მიხედვით აყავს `h2` და `http/1.1`, ხელის შეკრის შემდეგ `alpn_protocol`-ის მიხედვით ირჩევს მულტიპლექსირებას ან შეტყობენის მიერთებას; მკაფიო ტექსტში HTTP/2 წინასწარი ცოდნის პირდაპირი გამოყენება შესაძლებელია.
- ნულოვანი კოპირების ატვირთვა: `.body_file(file, offset, len)` მკაფიო ტექსტში ან ბირთვში გადატვირთულ მიერთებაზე `send_file`-ს იყენებს; მომხმარებლის მოდის TLS-ზე ავტომატურად უბრუნდება კრიფტოგრაფირულ წაკითხვა-დაწერას, რეკორდების დაცვას არასოდეს აგვლებს.
- ნულოვანი-კოპირების მიღება: HTTP/2-ის `chunk_managed` პირდაპირ pool-ში ჩაჭრილ frame-ბლოკებს დაბრუნავს; HTTP/1.1 კონექციის წაკითხვის ფანჯრიდან ერთს კოპირას აკეთებს და მაშინვე დაბრუნავს ფანჯარას.
- მონოსტატიზებული middleware: `AsyncFn`, `Next`, `pipe` და `Middleware` შექმნიან ნულოვანი შეფუთვის კანალს; retry, ვადის გასვლა და ავთენტიფიკაციის ჯიხვა ყველა კომპილაციის დროს ინლაინდება.
- მკაცრი შეტყობენების დაცვა: წინააღმდეგობითი `Content-Length`, `Transfer-Encoding` და `Content-Length`-ის პარალელური არსებობა, obs-fold და სხვა მოთხოვნების მიტაცვის რისკები – ყველა უარდება.
- ვარუდი JSON: `sonic-rs` მხოლოდ `json` ფუნქციონალის გააქტიურების შემთხვევაში ჩართავს, ნაგულისხმევ აწყობაში JSON-ის დამოკიდებულება არ არის.
- შუალედური შიგნითა მოლაპარაკებისა და ნაკადური დეკომპრესიის დეფოლტური მართვა: როდესაც მომხმარებელი ღიად არ აცხადებს `accept-encoding`-ს და არ იყენებს `Range`/`HEAD`-ს, ავტომატურად იგზავნება `zstd, br, gzip`; პასუხის სხეული კი `chunk_managed`-ში, `into_buf`-ში და `json`-ში ინკრემენტულად დეკოდირდება; `auto_decompress(false)` ინარჩუნებს საწყის კომპრესირებულ ბაიტებს, ხოლო დეკომპრესიის ჩავარდნის შემთხვევაში კავშირს აფუქტება და ბაქში არ აბრუნებს. `compress` ფუნქცია დეფოლტურად ჩართულია.

## გამოყენება და ინტერფეისი

ქვემოთ მოცემული მაგალიტი შეესაბამება `examples/req_basic.rs`-ს; განსაზღვრადი მსგავსი უკანა პლანზე აყენებს keep-alive სერვერს და თანმიმდევრულად ასაჩქარებს retry middleware-ს, ავთენტიფიკაციის ჯიხვის middleware-ს, ფილარზე მოკავშირებულ `get`/`post`-ს და `into_buf`-ს.

```rust
//! HTTP/1.1 დემონსტრაცია, რომელიც განსაზღვრადი მსგავსი უკანა პლანზე მუშაობს.
//!
//! პროგრამა ჯერ პროცესში აყენებს keep-alive სერვერს, ეყონი მონაკვეთით კვეთს პირველ პასუხს, რათა retry middleware-ს გასაღალის საშუალება მიეცეს,
//! შემდეგ გამოაგზავნის მოთხოვნებს ტიპიზებული კლიენტისა და ფილარზე მოკავშირებული გასაწევი ფუნქციების გავლით.
//! მთლიანი პროცესის განმავლობაში რეალური სოკეტები არ შეეხება, ამიტომ ნებისმიერ პლატფორმაზე მყისიერად იტარება.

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

/// დემონსტრაციის სერვერის ერთჯერადი წაკითხვის მაქსიმალური ბაიტების რაოდენობა.
const READ_CHUNK: usize = 4096;

/// მიერთების სტაბილური მდგომარეობის შემდეგ სერვერის მიერ დაბრუნებული პასუხის სხეული.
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

    // პირველი მოთხოვნა ეყონი მონაკვეთით კვეთილ პასუხს ემყარება, retry middleware დამატებითი მიერთების გახსნის შემდეგ წარმატებით აბრუნდება.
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

    // ჯიხვის middleware ჩვეულებრივ მოთხოვნაში ერთ მინიშვნას ატყობს.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // გასაწევი გზა ფილარზე მოკავშირებულ ნაგულისხმევ კლიენტს იყენებს.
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

    // middleware-ის კონსტრუქტორი უბრალო მნიშვნოობაა; ეს სტრიქონი მხოლოდ იმას აჩვენებს, რომ კლიენტის მფლობლობის გარეშეც შეიძლება შექმნას ჯიხვის დამხმარე მნიშვნოობა.
    let _mid = header_mid("x-example", "value");
  });
}

/// მუდმივად კითხულობს დამატებით ბაიტებს და წერს `buf`-ში; შეყვანის დასრულებისას ბრუნავს `false`.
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

/// კითხულობს ერთ მოთხოვნის ჯიხვს და აბრუნებს მის სიგრძეს.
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

/// ამბავს keep-alive მოთხოვნებს; პირველი პასუხი ეყონი მონაკვეთით კვეთილია.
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

## ფუნქციონალური კონტროლი

ნაგულისხმევად რომელიმე ვარუდი დამოკიდებულება არ არის გააქტიურებული.

- `json`: აყავს `sonic-rs` კოდირება/დეკოდირება, იმატება `.json_body()`, `Response::json()` და `DefaultResponse::json()`.
- `tls`: ააქტიურებს `hio_tls`-ს, `rustls`-ს და `webpki-roots`-ს; დამატებით HTTPS, ჩაშენებული Mozilla root-სერტიფიკატი, ALPN მორალი, `ClientBuilder::with_tls_cfg` და `with_root_cert`.

kTLS-ს დამოუკიდებელი `hio_req` ფიჩერა არ აქვს: მას დამოკიდებულების გრაფიკში `hio_tls/ktls` განსაზღვრავს. `Client::ktls_conn_cnt()` და `user_tls_size()` აჩვენებს idle კონექციების offload-ის სტატუსს.

`Cargo.toml`-ის დამოკიდებულებებში საჭიროებისამებრ გახსენით, მაგალითად JSON და TLS ერთდროულად: `features = ["json", "tls"]`.

## კლიენტი

`ClientBuilder::new(driver)` მიიღებს ერთ მომქმედს; აწყობის შემდეგ მიიღება კლონირებადი `Client`. კლონირება მხოლოდ ერთხელს ზრდის მითითების რაოდენობას; ყველა ხელსაწემა იზიარებს მიერთების აუზს, განმტვრევს და TLS კონფიგურაციას.

`Client<D, C = SystemClock>` და `ClientBuilder<D, C = SystemClock>`-ის საათი ჯენერის პარამეტრია, დეფოლტურად სისტემური საათი გამოიყენება.

ხშირად გამოყენებული კონფიგურაცია:

- `with_timeout(Duration)`: მთლიანი მოთხოვნის ნაგულისხმევ ვადა, `.timeout()` მოთხოვნის მიხედვით გადაწერა შესაძლებელია.
- `with_read_timeout(Duration)`: ერთი წაკითხვის idle-თაიმაუტი, დეფოლტურად `None`; მოიცავს TLS handshake-ს, რესპონსის header-ებს და body-ს chunk-ების მიღებას, ყოველი მონაცემის მიღებისას ავტომატურად იფიქსირება, HTTP/2-ის უმეტისი მკვდარი კონექცია ავტომატურად იხსნება და pool-დან გაწმენდილია, `.read_timeout()` request-ით გადავარგებადი.
- `with_pool_cfg(PoolCfg)`: თითოეული საიტისა და ჯამური სიცარიელის მიერთების ზედადაღმული ზღვარი, სიცარიელის ხანგრძლივობა.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ან `H2PriorKnowledge`.
- `with_max_redirect(u32)`: ნაგულისხმევია 5; 0-ზე დაყენებისას რედაირექტი არ ითვლება.
- `with_resolver(Resolver)`: ჩანაცვლებს დეფოლტურ DNS resolver-ს (დეფოლტურად `load_system_cfg`-ით სისტემური DNS კონფიგურაცია იტვირთება).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: ჩანაცვლებს idle timestamp-ისთვის გამოყენებულ საათს და builder-ის საათის პარამეტრს `C2`-ზე ცვლის; დეტერმინისტული ტესტებში mock driver-ი გადაეცემა.
- `with_tls_cfg(ClientConfig)`: იყენებს caller-ის მიერ შექმნილ სრულ rustls კონფიგურაციას (ჩანაცვლებს ჩაშენებულ root-სერტიფიკატს); build-ისას მაინც `alpn_protocols`-ს გადავარგებს და traffic-key-ის extrakts-ს ჩართავს.
- `with_root_cert(der)`: ჩაშენებულ Mozilla root-სერტიფიკატზე (`webpki-roots`) ერთ DER trust anchor-ს აძლევს.

დეფოლტურად ჩაშენებული Mozilla root-სერტიფიკატი (`webpki-roots`) აქტივური; სტანდартული HTTPS საიტებისკენ პირდაპირი მოთხოვნისთვის დამატებითი კონფიგურაცია არ არის საჭირო; self-signed ან private CA-ს შემთხვევაში `.with_root_cert(der)`-ით trust anchor-ის დასაწყობა, ან `.with_tls_cfg(cfg)`-ით სრულად კარმის კონფიგურაცია შესაძლებელია.

```rust
// პირდაპირ ჩაშენებული root-სერტიფიკატით public HTTPS-ის აქსესი; private CA-სთვის .with_root_cert(der) trust anchor-ის დასაწყობად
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

`Client` აძლევს `get`, `post`, `put`, `delete`, `head`, `patch`, `options` და `request(method, url)`. `RequestBuilder<'a, D, C>`-ის მეთოდი ყველა chain-ადა, URL და field-ები `Cow`-ით იყენებს caller-ის input-ს:

- `header(name, value)`: აძლევს field-ს, name ერთიანად დაბადებაში იქცევა; name და value `&str`-ით იყენება, 8-ზე ნაკლები field-ებისთვის inline-ში ინახება.
- `body_buf(impl IoBuf)`: ხილული წინა ნაწილის მეხსიერებაში სხეულად კოპირება.
- `body_local(LocalBuf)`: მეხსიერებაში სხეულის პირდაპირი გადაცემა, კოპირების გარეშე.
- `body_file(file, offset, len)`: ფაილის დიაპაზონი მოთხოვნის სხეულად გამოყენება.
- `timeout(Duration)`: ამ მოთხოვნის ვადის გადაწერა.
- `read_timeout(Duration)`: გადავარგებს ამ request-ის წაკითხვის idle-თაიმაუტს.
- `json_body(&T)`: JSON სხეულად სერიალიზაცია და კონტენტის ტიპის დაყენება.
- `send()`: ნაგულისხმევ კანალში გაგზავნა.
- `send_with(mid)`: `Client::execute`-ის გარეთ კიდევ ერთი middleware ფენის გარსში აყენება.
- `into_request()`: მხოლოდ URL-ის განმტვრევა და `Request`-ის დაბრუნება, შექმნილია თვითნებურ სერვისების კომპოზიციისთვის.

`Response` ახსნის:

- `status()`: `StatusCode`, `as_u16()` და `reason()` კითხვადი, `is_success()` / `is_bodyless()` კატეგორიის განსაზღვრა.
- `header(name)`: სახელის მიხედვით პირველი მინიშვნის მოძიება, რეგისტრის მიუხედობით.
- `header_li()`: დაბრუნავს header-ების on-wire traversal-ის zero-allocation iterator-ს.
- `chunk_managed()`: შემდეგ `LocalBuf` ნაწილს აბრუნებს; დასრულებისას `None`-ს.
- `into_buf()`: დარჩენილი body-ს `LocalBuf`-ში აგროვებს. დეფოლტური client-ის response უკვე სრულ body-ს ატარებს, მისი `into_buf()` sync-ით buffer-ს დაბრუნავს, `Result`-ით აღარ აფუძნებს.
- `json::<T>()`: დარჩენილი პასუხის სხეულს JSON-ად დეკოდირებს.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: კითხვავს ან dynamic-ად აწესებს მომდევნო body მიღების idle-თაიმაუტს.

Body, Method და StatusCode ტიპები შესაბამისად `Body`, `Method`, `StatusCode` და `HeaderPair`-ია; `Method` და `StatusCode` `hio_http_base::vocab`-დან მოდის, server-თან ერთად საერთოა. გაფართოებული მეთოდი `custom_method(name)` RFC 9110-ის token სინტაქსით სწორდება, დაბრუნავს method variant-ს და original token-ს; builder-ის `method(name)` პირდაპირ method-ს ცვლის.

## Middleware

Middleware დაფუძნებულია `AsyncFn`-ზე: სერვისი ნებისმიერი `AsyncFn(Request) -> Result<Response>`-ია, middleware კი `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` აერთიანებს ორს, `Middleware` კი კომბინირებული შედეგს კიდევ უფრო აფუძნებს; მთელ ჯაჭვში დინამიური დისპატირება არ არის.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

კონფიგურაციის შენახვაზე საჭირო middleware `Mid`-ით რეალიზდება: მისი `run` მეთოდი შიდა სერვისს ჯენერიკულ პარამეტრად იღებს, ამიტომ დამხმარე ფუნქციებს კონკრეტული სერვისის ტიპის დასახელება არ სჭირდებათ, მაინც სრულად მონოსტატიზებულია.

- `retry_mid(RetryCfg)`: მხოლოდ idempotent მეთოდებს retry-ებს; დეფოლტურად ორჯერ. `RetryCfg` `with_max_retry`-ს, `with_delay`-ს და `with_backoff`-ს მხარდაჭერს, builtin-ში `UnexpectedEof`, კონექციის reset, broken pipe და timeout კრიტერიუმები. Non-replayable body-ს (მაგ., გახსნილი ფაილი) არ retry-ებს.
- `timeout_mid(Duration)`: ერთი მცდელობის ვადა; ვადის გასვლისას `ReqError::Timeout`-ს აბრუნებს.
- `header_mid(name, value)`: მინიშვნის არარსებობის შემთხვევაში ინექტირება.
- `bearer_auth_mid(token)`: ატყობს `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` პრიმიტიულ `AsyncFn` middleware-ს აერთებს, `Middleware::with_mid` კი `Mid` კონსტრუქტორს; ორივე მონაცვლეობით ჯაჭვურად კომბინირდება.

## ფილარზე მოკავშირებული ნაგულისხმევ კლიენტი

`install_default_client(client)` კონკრეტულ კლიენტს მიმდინარე ფილარზე აყენებს, `clear_default_client()` ხსნის. შემდეგ ლიბერალურ ფუნქციებს პირდაპირ გამოიძახებთ, კლიენტის ღია მფლობლობის გარეშე:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

free-funktsia-ები: `get`, `post`, `put`, `delete`, `head`, `patch`, `options` და `request(method, url)`, `DefaultRequestBuilder`-ს დაბრუნავს, დასგზავნის შემდეგ `DefaultResponse`-ს. დეფოლტური slot-ი `thread_local! { LazyCell<RefCell<Option<...>>> }`-ით ინახება, გამოყენებისას არ ანაწილებს.

ეს გასაწევი გზა კონკრეტული მომქმედის ტიპის ამოგდებას მოითხოვს, ამიტომ თითოეულ გამოძახებაზე ლოკალური future იფუძნება; ტიპიზებული `Client` და მთელი middleware კანალი ნულოვანი შეფუთვას ზრდის. კლიენტის დაყენებამდე გაგზავნა `ReqError::NoDefaultClient`-ს აბრუნებს.

## მიერთების ხელახლა გამოყენება და პროტოკოლის შეთანხმება

HTTP/1.1 კონექციები site-თი `ConnPool`-ში ათავსდება. Body სრულად დაუსმენია და `keep-alive` მოქმედია, lease-ი `mark_reusable`-ით pool-ში დაბრუნდება; request header-ში `Connection: close`-ია, response-მაც persistent-კონექცია აცხადებს, pool-ში არ დაბრუნდება, ადრეული drop, პროტოკოლის შეცდომა ან timeout-ის კონექცია პირდაპირ იხსნება. executor-ის 1 Hz reclamation hook-ი expired idle კონექციებს წმენდის, `Client::idle_conn_cnt()`, `idle_site_cnt()` pool-ის სტატუსს აჩვენებს; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` და `driver` დანარჩენი observability-ის წერტილია.

HTTP/2 კავშირები საიტის მიხედვით ინახება ერთბირთვიან მრუჩში; ერთი და იმავე კავშირის მრავალი მოთხოვნა თითოეულს აქვს დამოუკიდებელი `H2Stream`. როდესაც კავშირს `GOAWAY` მიუღია, გადაცემა ჩავარდა ან დაიხურა, შემდეგი ძიებისას იგი ამოიღება და საჭიროებისამებრ ახალი შეიქმნება; მრუჩს აქვს საიტების ზედა ზღვარი, რომლის გადაჭარბებისას ჯერ გამოუსადეგარი კავშირები იწმინდება. პარალელური ნაკადების რაოდენობა ითვლება RFC 9113 §5.1.2-ის შესაბამისად დარეგისტრირებულ ნაკადებზე: ადგილობრივად `END_STREAM`-ით დასრულებული ნაკადები კვლავ ითვლება half-closed-ად და იკავებს მეორე მხარის ნომინალს მანამ, სანამ პასუხის მხრივაც არ დასრულდება. `1xx` შუალედური პასუხები იგება და პარალელურობის ზედა ზღვარში არ ითვლება; `END_STREAM`-იანი `1xx` და 8-ზე მეტი `1xx` ნაკადის შეცდომად რეცეტირდება; `te` გადაიცემა მხოლოდ მაშინ, როცა მისი მნიშვნელობაა `trailers`, ხოლო კავშირთან დაკავშირებული დანარჩენი ველები ონლაინ არ გადის. დახურულ ნაკადზე დაგვიანებით მიღებული `DATA` კვლავ ითვლება კავშირის ფანჯარაში; მისი მოცულობა, ჩვეულებრივი მიღების გზის მსგავსად, ნახევარი ფანჯრის ზომით პაკეტებად ბრუნდება და `WINDOW_UPDATE`-ს ჩარჩო-ჩარჩო არ ზრდება.

პროტოკოლის არჩევნისას:

- მკაფიო ტექსტი + `H2PriorKnowledge`: `TcpStream`-ის პირდაპირი განცალკევება, HTTP/2 წინასწარი ცოდნის გაგზავნა.
- მკაფიო ტექსტი + სხვა პოლიტიკა: HTTP/1.1-ის გამოყენება.
- TLS: ხელშეკრულების დასრულების შემდეგ კითხულობს ALPN-ს; თუ მოლაპარაკებით `h2` მიიღწევა, TLS ნაკადი იყოფა და HTTP/2-ში გადადის; როდესაც `H2PriorKnowledge`-მა `h2` ვერ მოილაპარაკა, პირდაპირ პროტოკოლის შეცდომას აბრუნებს, ხოლო სხვა სტრატეგიების შემთხვევაში HTTP/1.1-ზე ბრუნდება.

თუ URL-ის მასტერი IPv4 ან IPv6 ლიტერალურია, მიერთება პირდაპირ ხდება, DNS ჯილდო არ იმუშავება; სხვა მასტერები RFC 8305-ის Happy Eyeballs v2-ით ტრიალდება: AAAA და A პარალელურად ჯილდოვდება, ოჯახების მიხედვით ნაცვლადებულად მარტავდება, ყოველ 250 მილიწამში შემდეგი მიერთება იწყება, პირველი წარმატებული გრძელდება და დარჩენილი მცდელობები გაუქმდება. ერთი ოჯახის ჯილდოს შექცევა ან ცარილობა მეორეს არ შეაფერხებს.

რედაირექტი ნაგულისხმევად მაქსიმუმ 5 ხტოლას აკეთებს, მხარს უჭერს 301, 302, 303, 307, 308. 303-ის და 301/302-ის არაიდემპოტენტი მოთხოვნები `GET`-ად გარდაიქმნება და მოთხოვნის სხეული გადარტყამული იქნება, ერთდროულად ამიშვქება მოთხოვნის სხეულის აღმკვეთი მინიშვნებიც; 307/308 მეთოდსა და გამაყენებელ მოთხოვნის სხეულს ინარჩუნებს, განმეორებითი გამოყენების შეუძლებლობისას პასუხს უცვლელად აბრუნებს. relatvie `Location` RFC 3986-ით ერგება, `#fragment`-ის ტიპის მხოლოდ ფრაგმენტული მითითება მიმდინარე ბილიკსა და საკვები წრფეს ინარჩუნებს, წყაროს გადაკვეთის ხტოლა აწმინდებს `authorization`, `cookie`, `proxy-authorization` და ძველ `host` მინიშვნებს. ხტოლების ზღვრის ამოწურვისას `ReqError::TooManyRedirect`-ს აბრუნებს; `with_max_redirect` 0-ზე დაყენებისას რედაირექტი არ იგულისხმება და პირდაპირ `3xx` პასუხი ბრუნდება.

## ფაილების განლაგება

- `src/client/`: კლიენტი, ბილდერი, მოთხოვნები და პასუხები, ნაგულისხმევი კლიენტი და პროტოკოლის განაწილება. ფუნქციის მიხედვით დაყოფილია: `mod.rs` (კლიენტის ბირთვი და პროტოკოლის განაწილება), `builder.rs` (კლიენტის სტრატეგიები და TLS კონფიგურაცია), `h2_pool.rs` (მულტিপლექსირებული კავშირების ცხრილი და უქმის გაწმენდა), `request.rs` (მოთხოვნის მოდელი და ბილდერი), `response.rs` (პასუხის თავსახურები და ნაკადური სხეული), `conn.rs` (გადაცემა და კავშირის ქირაობა), `redirect.rs` (გადამისამართების ხელახლა გაგზავნა), `default.rs` (ტრედი-ლოკალური ნაგულისხმევი კლიენტი).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` და retry, ვადის გასვლა, ჯიხვის ინექტირება.
- `src/auth.rs`: URL-ის განმტვრევა და 24 ბაიტიანი ინილიანი authority.
- `src/pool/`: საიტისა და მთლიანი რაოდენობის მიხედვით მართული უქმი კავშირების ბაზა და აღდგენის ჰუკები; დაყოფილია: `mod.rs` (სტრატეგია), `inner.rs` (საიტების ცხრილი და LRU სხლედი), `lease.rs` (ბაზის ხელსაყრელები და ქირაობა), `reclaim.rs` (აღდგენის ჰუკები).
- `src/h1/`: HTTP/1.1 თავსახურების ხედვა, ნაწილ-ნაწილ წაკითხვა და მოთხოვნის კოდირება; დაყოფილია: `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; საერთო გრამატიკა და წაკითხვის ფანჯარა მომდინარეობს `hio_http1`-დან, `scan.rs` ინახავს მხოლოდ HTTP/1.1-ისთვის სპეციალიზებულ თხელ ფასადს.
- `src/h2/`: HTTP/2 კლიენტის მულტিপლექსირება, ორმხრივი ნაკადის კონტროლი, ნაკადის მდგომარეობის ავტომატი და კავშირის შესასვლელი; დაყოფილია: `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; ჩარჩოების კოდირება-დეკოდირება და მუდმივები მომდინარეობს `hio_h2::frame`-დან.
- `src/error.rs`: გაერთიანებული `ReqError`, დამოკიდებულების შეცდომების გამჭვირვალე გადაცემა.
- `tests/client.rs`: HTTP/1.1, HTTP/2, ფაილის ატვირთვა, რედაირექტი, JSON, middleware, ნაგულისხმევ კლიენტი და TLS ჩვეულებრივი/სრული ტესტები.
- `tests/read_timeout.rs`: წაკითხვის უქმო დროის ზღვარი, ნელი ნაკადის რეზეტი, დიდი სხეულის შეკვეცა, გადამისამართების მემკვიდრეობა და HTTP/2-ის მულტিপლექსირების მკვდარი კავშირების განდევნის შემთხვევები.
- `tests/h1.rs`: HTTP/1.1 შეტყობინებების სკანირებისა და თავსახურების დეკოდირების შემთხვევები.
- `tests/h2.rs`: HPACK კოდირება/დეკოდირება, ჩარჩოს მდგომარეობის მანქანა, სირჩოს კონტროლი, გაუქმება და გამოღვიძება – რეგრესიის ტესტები.
- `tests/pool.rs`: კავშირების ბაზის ქირაობის, საიტების ზედა ზღვრისა და აღდგენის შემთხვევები.
- `tests/miri_mem.rs`: გაუქმება, ნახევარ ჩანჭრეკილი retry, ასი ნაკადის გაუქმება, ციკლურ აუზში ნულოვანი და ათიას მიერთების სიმკვრივის აუდიტი.

## ტესტირება

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`-ის მსგავსი ნაწილი Miri-ის Tree Borrows-ისა და მკაცრი წყაროს შემოწმების პირობებში მუშაობს; რეალური loopback ნაწილი Linux და macOS-ზე ადგენს ათას keep-alive მიერთებას, ატეხავს `ktls_cnt`, `user_tls_size`, `rss_delta_kb` და `kb_per_conn`-ს და შემოწმებს, რომ დესკრიპტორების რაოდენობა საწყის წერტილში ბრუნდება. Linux-ზე `ktls`-ის გააქტიურებისა და ბირთვში `tls` მატრიცულის ჩატვირთვის შემთხვევაში `ktls_cnt` უნდა იყოს 1000, `user_tls_size` – 0; სხვა შემთხვევაში მომხმარებლის მოდის TLS-ზე ბრუნდება და თითო მიერთების მოხმარება 2 KB-ზე ნაკლებია.

## წარმადობის შეფასების დეტალები

${ ./bench/detail.md }
