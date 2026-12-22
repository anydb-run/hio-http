# hio_req

Клиенти HTTP-и маҳаллии риштавӣ барои hio.

Он URL-ро бо пули пайвастҳо, пакомҳои HTTP/1.1, multiplexing-и HTTP/2, HPACK, DNS, TLS ва JSON-ро дар як қабат ҷойгир мекунад, вале ҳар як қисм аз дигарон ҷудост: ҳар пайваст танҳо ба як ядро тааллуқ дорад, ҳолат бо `Rc`, `RefCell` ва `Cell` идора мешавад, дар роҳи гарм на қулф ва на амалиёти атомӣ вуҷуд надоранд.

Қабати боло метавонад мисли клиентҳои маъмул `get`, `post` ва `.await` навишт; қабати поён ҳанӯз пули пайвастҳои яядро ва пайвастҳои multiplexed-ро такроран истифода мебарад; middleware бо `AsyncFn`-и Rust 2024 ҷамъ шудааст, тамоми занҷир дар давраи компилатсия моноизатсия мешавад, `Box<dyn ...>`-ро ҳосил намекунд.

## Арзёбии суръати иҷро

${ ./bench.md }

## Хусусиятҳои асосӣ

- Яядро бе қулф: пули пайвастҳо, jadval-и оқимҳо, нафезаҳои оқим ҳама бо соҳибдории тред моделсозӣ шудаанд ва байни ядрӯҳо тақсим нестанд.
- Такроран истифодаи пайвастҳо: пайвастҳои кушои HTTP/1.1 бо сайт баргардонӣ мешаванд, пас аз холӣ шудани ҷавоби `keep-alive` худбахуд ба пу бармегарданд; пайвастҳои HTTP/2 бо сайт доимӣ ва такроран истифода мешаванд.
- Музоҳироти худкори протокол: TLS мувофиқи `AlpnPolicy` `h2` ва `http/1.1`-ро пешниҳод мекунад, пас аз дастидоштан бо `alpn_protocol` оқими multiplexed ё пайвастии пакомӣ интихоб мешавад; дар матни оддӣ HTTP/2 prior knowledge-ро мустақиман истифода бурдан мумкин аст.
- Боркунии бе копия: `.body_file(file, offset, len)` дар пайвастҳои матни оддӣ ё kernel offload бо `send_file` мегузарад; дар TLS-и фазои корбар худбахуд ба хондан-навиштани муғайяшуда бармегардад, ҳаргиз ҳимояи сабрро партояд намешавад.
- Гирфтан бе копия: `chunk_managed`-и HTTP/2 блокҳои рамҳои пулӣшударо мустақиман бармегардонад; HTTP/1.1 нахӯши навиштаҳоро аз пайваст мехонад ва фавран нафезаро бармегардонад.
- Middleware-и моноизатсия: `AsyncFn`, `Next`, `pipe` ва `Middleware` лӯлаи бе boxing-ро ташкил медиҳанд; такрор, тайм-аут ва сари ҳушуд ҳама дар давраи компилатсия инлайн мешаванд.
- Ҳимояи сахти пакомҳо: ихтилофи `Content-Length`, ҳамзамон будани `Transfer-Encoding` ва `Content-Length`, obs-fold ва дигар хатарҳои request smuggling ҳама рад карда мешаванд.
- JSON-и интихобӣ: танҳо вақти фаъолшудани хусусияти `json` `sonic-rs` ворид мешавад; сохтани поён вобастагии JSON надорад.
- Мувофиқакунии пешфарзи муҳтаво ва декомпрессияи ҷараёнӣ: ҳангоми эълон накардани возеҳи `accept-encoding` тарафи даънокорӣ ва истифода набурдани `Range`/`HEAD`, ба таври худкор `zstd, br, gzip` фиристода мешавад; бадани ҷавоб дар `chunk_managed`, `into_buf` ва `json` ба таври иловагӣ декод карда мешавад; `auto_decompress(false)` байтҳои аслии фишурдашударо нигоҳ медорад, нокомии декомпрессия пайвастшавиро заҳролуд мекунад ва онро ба пул барнамегардонад. Хусусияти `compress` ба таври пешфарз фаъол аст.

## Истифода ва сёрнак

Намунаи зер мувофиқ бо `examples/req_basic.rs`; дар бекэнди симулосии муайян сервери keep-alive-ро оғоз мекунад ва ба тартиб middleware-и такрор, middleware-и сари ҳушуд, `get`/`post`-и маҳаллии тред ва `into_buf`-ро намоиш медиҳад.

```rust
//! Намунаи HTTP/1.1, ки дар бекэнди симулосии муайян иҷро мешавад.
//!
//! Барнома аввал дар дохили равон сервери keep-alive-ро оғоз мекунад, ҷавоби аввалро ҳаддираҳбун қатъ мекунад, то middleware-и такрор кор дошта бошад,
//! сипас бо клиентҳои типдор ва функсияҳои осони маҳаллии тред дархостҳо фиристонида мешаванд.
//! Дар тамоми раванд socket-ҳои воқеӣ истифода намешаванд, бинобар ин дар ҳар платформа фавран иҷро мешавад.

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

/// Аксар шумораи байтҳоеро, ки сервери намуна дар як маротиба мехонад.
const READ_CHUNK: usize = 4096;

/// Ҷисми ҷавобе, ки сервер пас аз пайвастшавии муқаррарӣ бармегардонад.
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

    // Дахости аввал ба ҷавоби қатъшуда мерасад, middleware-и такрор пайвасти нав мекушояд ва муваффақ мешавад.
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

    // Middleware-и сар ба дахости оддӣ як ҳудуд мегузорад.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Роҳи осон аз клиенти поёнии маҳаллии тред истифода мебарад.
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

    // Конструктори middleware танҳо қимати оддӣ аст; ин сатр намоиш медиҳад, ки бе доштани клиент низ қимати ёрдамкунандаи сар созӣ мумкин аст.
    let _mid = header_mid("x-example", "value");
  });
}

/// Боз хондан ва навиштани бештар байтҳо ба `buf`; дар охири дархуст `false`-ро бармегардонад.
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

/// Яке сари дархостро мехонад ва дарозии онро бармегардонад.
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

/// Хизматрасонии дахости keep-alive; ҷавоби аввал ҳаддираҳбун қатъ шудааст.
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

## Гейт кардани хусусиятҳо

Дар ҳолати поён ҳеҷ вобастагии интихобӣ фаъол нест.

- `json`: codec-и `sonic-rs`-ро фаъол мекунад, `.json_body()`, `Response::json()` ва `DefaultResponse::json()`-ро илова мекунад.
- `tls`: `hio_tls`, `rustls` ва `webpki-roots`-ро фаъол мекунад, HTTPS, сертификатҳои решаи дохилии Mozilla, музокираи ALPN, `ClientBuilder::with_tls_cfg` ва `with_root_cert`-ро илова мекунад.

kTLS хусусияти мустақили `hio_req` надорад: онро `hio_tls/ktls` дар графи вобастагӣ муайян мекунад. `Client::ktls_conn_cnt()` ва `user_tls_size()` вазъи фарёзшудаи пайвастагиҳои холӣ-ро ифода мекунанд.

Дар вобастагиҳои `Cargo.toml` мувофиқи ниёз кушоед; масалан JSON ва TLS-ро якҷо фаъол кунед: `features = ["json", "tls"]`.

## Клиент

`ClientBuilder::new(driver)` як драйвер қабул мекунад; пас аз сохтан `Client`-и clone-шаванда ҳосил мешавад. Clone танҳо ҳисобкунандаи ишоратро як бор зиёд мекунад; тамоми handle-ҳо пули пайвастҳо, parser ва созмони TLS-ро мутақобила мекунанд.

Соати `Client<D, C = SystemClock>` ва `ClientBuilder<D, C = SystemClock>` параметри генерикӣ буда, аз рӯйи фарз аз соати системавӣ истифода мекунад.

Созмониҳои маъмулӣ:

- `with_timeout(Duration)`: муҳлати поёнии тамоми дархост; `.timeout()` метавонад барои ҳар дархост иваз шавад.
- `with_read_timeout(Duration)`: муҳлати холӣ мондани як маротибагии хондан; фарзаш `None` аст. Музокираи TLS, сарлавҳаи ҷавоб ва қабули қисмҳои бадани ҷавобро фаро мегирад, ҳар дафъаи гирифтани додаҳо худкор сифр карда мешавад, пайвастагиҳои хомӯши мурди HTTP/2 худкор баста ва хориҷ карда мешаванд, `.read_timeout()`-ро метавон барои ҳар дархост иваз кард.
- `with_pool_cfg(PoolCfg)`: ҳадди аксари пайвастҳои кушои ҳар сайт ва умумӣ, вақти зиндагии пайвастҳои кушо.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ё `H2PriorKnowledge`.
- `with_max_redirect(u32)`: поён 5 аст; агар 0 гӯзоред, ба redirect пайравӣ намешавад.
- `with_resolver(Resolver)`: тафсирикунандаи фарзии DNS-ро иваз мекунад (аз рӯйи фарз танзимоти DNS-и системавиро тавассути `load_system_cfg` бор мекунад).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: соати истифодашаванда барои тамғаи вақти холӣ-ро иваз мекунад ва параметри соати созандаро ба `C2` тағйир медиҳад; дар санҷишҳои дақиқ драйвери тақлидшударо ворид кардан мумкин аст.
- `with_tls_cfg(ClientConfig)`: конфигуратсияи пурраи rustls-ро, ки тарафи даъваткунанда сохтааст, истифода мебарад (сертификатҳои решаи дохилиро иваз мекунад); ҳангоми сохтан бо вуҷуди ин `alpn_protocols` иваз шуда, истихроҷи калиди трафик фаъол карда мешавад.
- `with_root_cert(der)`: як анкори эътимоди DER-ро ба сертификатҳои решаи дохилии Mozilla (`webpki-roots`) илова мекунад.

Аз рӯйи фарз сертификатҳои решаи дохилии Mozilla (`webpki-roots`) фаъоланд ва барои дархостҳои мустақим ба сомонаҳои маъмулии HTTPS танзимоти иловагӣ талаб намешавад. Агар сертификати худимзошуда ё CA-и хусусӣ лозим бошад, метавон бо `.with_root_cert(der)` анкори эътимод илова кард ё бо `.with_tls_cfg(cfg)` конфигуратсияро пурра фармоишӣ сохт.

```rust
// Барои дастрасӣ ба HTTPS-и ҷаҳонӣ мустақиман сертификатҳои решаи дохилиро истифода баред; барои CA-и хусусӣ метавон `.with_root_cert(der)`-ро барои илова кардани анкори эътимод даъват кард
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

`Client` функсияҳои `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ва `request(method, url)`-ро пешниҳод мекунад. Ҳамаи усулҳои `RequestBuilder<'a, D, C>` занҷирашавандаанд ва URL-ҳо ва майдонҳо тавассути `Cow` дахлҳои тарафи даъваткунандаро истифода мебаранд:

- `header(name, value)`: майдонро илова мекунад ва номи онро ба таври ягона ба ҳарфҳои хурд табдил медиҳад; ном ва арзиш метавонанд `&str`-ро истифода баранд ва агар шумораи майдонҳо аз 8 зиёд набошад, онҳо ба таври дохилӣ нигоҳ дошта мешаванд.
- `body_buf(impl IoBuf)`: пешниҳоди диданӣ-шаванда-ро ба ҷисми ҳафиза копия мекунад.
- `body_local(LocalBuf)`: ҷисми ҳафизаро мустақиман супорӣ мекунад, боз копия намешавад.
- `body_file(file, offset, len)`: нақшаи файлро ба ҳисоби ҷисми дархост мегирад.
- `timeout(Duration)`: муҳлати ин дархостро иваз мекунад.
- `read_timeout(Duration)`: муҳлати холӣ мондани хонданро барои ҳамин дархост иваз мекунад.
- `json_body(&T)`: ба JSON serialize мекунад ва намуди мундариҷаро мегузорad.
- `send()`: бо лӯлаи поён мефиристад.
- `send_with(mid)`: дар берун аз `Client::execute` як қабати middleware илова мекунад.
- `into_request()`: танҳо URL-ро parse мекунад ва `Request`-ро бармегардонад, барои ҷамъшавии хизматҳои худмуайян омода аст.

`Response` пешниҳод мекунад:

- `status()`: `StatusCode` аст; метавон `as_u16()` ва `reason()`-ро хонд ва бо `is_success()` / `is_bodyless()` категорияи онро муайян кард.
- `header(name)`: ҳудуди аввалро бо ном меҷӯяд, ба ҳарфи калон-хурд ғайрибояд аст.
- `header_li()`: итератори бе тақсимоти ҳофизаро барои гузаштан аз ҳамаи майдонҳо ба тартиби хаттӣ бармегардонад.
- `chunk_managed()`: қисми навбатии `LocalBuf`-ро бармегардонад; дар охир `None` бармегардонад.
- `into_buf()`: қисми боқимондаи бадани ҷавобро дар як `LocalBuf` муттаҳид мекунад. Дар ҳолати фарз, ҷавоби клиент аллакай бадани пурраи ҷавобро нигоҳ медорад ва `into_buf()`-и он буферро ҳамзамон бармегардонад, дигар `Result`-ро печонда намедиҳад.
- `json::<T>()`: боқимондаи ҷисми ҷавобро ба JSON decode мекунад.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: муҳлати холӣ монданро барои қабули бадани ҷавоби баъдӣ хондан ё динамикӣ тағйир додан.

Навъҳои бадани дархост, усул, коди ҳолат ва ҷуфти сарлавҳа мутаносибан `Body`, `Method`, `StatusCode` ва `HeaderPair` мебошанд; `Method` ва `StatusCode` аз `hio_http_base::vocab` гирифта шуда, бо сервер як намунаи муштараки онҳоро истифода мебаранд. Усулҳои васеъшударо бо `custom_method(name)` тавассути синтаксиси token-и RFC 9110 санҷида метавонанд, ки варианти усул ва token-и аслиро бармегардонад; `method(name)`-и созанда усулро мустақиман иваз мекунад.

## Middleware

Middleware бар `AsyncFn` такя медиҳад: хизмат ҳар гуна `AsyncFn(Request) -> Result<Response>` аст, middleware `AsyncFn(Request, Next<&S>) -> Result<Response>` аст. `pipe` ҳардуеро ҷамъ мекунад, `Middleware` натиҷаи ҷамъшударо баш интиқол медиҳад; тамоми занҷир бе тақсими динамикӣ аст.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware-ҳое, ки бояд созмони худро нигоҳ доранд, бо `Mid` иҷро мешаванд: усули `run`-и он хизмати дохилӣ-ро ҳамчун параметри ҷинсӣ мегирад, бинобар ин функсияҳои ёрдамкунанда ном кардани намуди мушаххиси хизматро лозим намедиҳад ва ҳамон тавр пурра моноизатсия мешаванд.

- `retry_mid(RetryCfg)`: танҳо усулҳои идэмпотентиро аз нав иҷро мекунад; аз рӯйи фарз ду бор такрор мешавад. `RetryCfg` функсияҳои `with_max_retry`, `with_delay` ва `with_backoff`-ро дастгирӣ мекунад ва санҷишҳои дохилии он `UnexpectedEof`, бозгашти пайвастагӣ, қатъи нохоста ва муҳлати гузаштаро фаро мегиранд. Дархостҳое, ки бадани онҳо дубора истифода бурда намешавад (масалан, файлҳои кушода), аз нав иҷро намешаванд.
- `timeout_mid(Duration)`: муҳлати як маротиба кӯшиш; тайм-аут `ReqError::Timeout`-ро бармегардонад.
- `header_mid(name, value)`: вақте ҳудуд нест, мегузорad.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>`-ро мегузорad.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` middleware-и аслӣ `AsyncFn`-ро пайваст мекунад, `Middleware::with_mid` конструктори `Mid`-ро пайваст мекунад; ҳарду метавонанд боззанҷирӣ ҷамъ шаванд.

## Клиенти поёнии маҳаллии тред

`install_default_client(client)` як клиенти мушаххисро ба треди ҷорӣ насб мекунад, `clear_default_client()` онро тоза мекунад. Пас аз он метавон функсияҳои озодро мустақиман фиристод, бе лозими доштани клиент:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Функсияҳои озод `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ва `request(method, url)`-ро дар бар мегиранд, `DefaultRequestBuilder`-ро бармегардонанд ва пас аз фиристодан `DefaultResponse`-ро ба даст меоранд. Ҷойи фарз тавассути `thread_local! { LazyCell<RefCell<Option<...>>> }` нигоҳ дошта мешавад ва ҳангоми истифода нашудан ҳеҷ тақсимоте сурат намегирад.

Ин роҳи осон лозим аст, ки намуди мушаххиси драйверро пинҳон кунад, бинобар ин дар ҳар фиристодан як future-и маҳаллӣ ба дохил мегиряд; `Client`-и типдор ва тамоми лӯлаи middleware бе boxing мемонад. Вақте клиент насб нашуда бошад, фиристодан `ReqError::NoDefaultClient`-ро бармегардонад.

## Такроран истифодаи пайвастҳо ва музоҳироти протокол

Пайвастагиҳои HTTP/1.1 мувофиқи сомона ба `ConnPool` ҷойгир карда мешаванд. Пас аз пурра холӣ кардани бадани ҷавоб ва агар `keep-alive` эътибор дошта бошад, иҷора бо `mark_reusable` ба маҷмӯа бармегардад; агар сарлавҳаи дархост `Connection: close` дошта бошад, ҳатто агар ҷавоб пайвастагии доимиро эълон кунад ҳам, пайвастагӣ ба маҷмӯа барнамегардад ва пешакӣ партофта мешавад; пайвастагиҳои аз сабаби хатои протокол ё гузаштани муҳлат мустақиман баста мешаванд. Хуки барқароркунии 1 Hz-и дар иҷрокунанда пайвастагиҳои холӣ-и гузаштаи муҳлатро тоза мекунад; `Client::idle_conn_cnt()` ва `idle_site_cnt()` вазъи маҷмӯаро мушоҳида карда метавонанд; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ва `driver` дигар роҳҳои мушоҳида мебошанд.

Пайвастшавиҳои HTTP/2 мувофиқи сомона дар харитаи якахастаӣ нигоҳ дошта мешаванд; чанд талабот дар як пайвастшавӣ ҳар кадоме `H2Stream`-и мустақил доранд. Пас аз қабули `GOAWAY`, нокомии интиқол ё баста шудани пайвастшавӣ, дар ҷустуҷӯи навбатӣ он аз харита хориҷ ва ҳангоми зарурат аз нав сохта мешавад; харита ҳадди балоии сомонаҳо дорад ва ҳангоми гузаштан аз он аввал пайвастшавиҳои дастраснашаванда ғайб карда мешаванд. Шумораи ҷараёнҳои ҳамзамон мувофиқи RFC 9113 §5.1.2 барои ҷараёнҳои ҳисобшуда ҳисоб карда мешавад: ҷараёне, ки ҷониби маҳаллӣ аллакай `END_STREAM`-ро фиристодааст, ҳанӯз ҳам half-closed ҳисоб мешавад ва ҷойи тарафи муқобилро то анҷоми самти ҷавоб ишғол мекунад. Ҷавобҳои миёнаи `1xx` партофта шуда, ба ҳадди балоии ҳамзамонӣ дохил намешаванд; `1xx` бо `END_STREAM` ва зиёда аз 8 адади `1xx` ҳама ҳамчун хатои ҷараён сифр карда мешаванд; `te` танҳо ҳангоми қимати `trailers` пешравонида мешавад, дигар майдонҳои марбут ба пайвастшавӣ ба хат намерасанд. `DATA`-ҳои деррасанда бар ҷараёни басташуда ҳанӯз ҳам ба тирезаи пайвастшавӣ дохил карда мешаванд; сатҳи онҳо мисли роҳи муқаррарии қабул бо нисфи тиреза ба таври дастаҷамъона баргардонӣ карда мешавад ва `WINDOW_UPDATE`-ро кадр ба кадр зиёд намекунад.

Вақти интихобии протокол:

- Матни оддӣ бо `H2PriorKnowledge`: `TcpStream`-ро мустақиман ҷудо мекунад ва HTTP/2 prior knowledge мефирастад.
- Матни оддӣ бо дигар сиёсатҳо: HTTP/1.1 истифода мешавад.
- TLS: пас аз дастдиҳӣ ALPN хонда мешавад; агар `h2` мувофиқа карда шавад, ҷараёни TLS ҷудо ва ба HTTP/2 гузаронида мешавад, ҳангоми ғайримувофиқии `H2PriorKnowledge` бо `h2` бевосита хатои протокол бармегардад, дигар стратегияҳо ба HTTP/1.1 бармегарданд.

Агар хостгоҳи URL адади IPv4 ё IPv6 бошад, пайвастшавӣ мустақиман сурат мегирад ва ҷустуҷӯи DNS ибор нашудааст; хостгоҳҳои дигар мувофиқи Happy Eyeballs v2-и RFC 8305 кор карда мешаванд: ҷустуҷӯи AAAA ва A бо ҳамзамон, бо тартиби зинаи оилаҳо, ҳар 250 миллисекунда пайвасти навбатӣ оғоз мешавад, аввали муваффақ ғолиб мешавад ва бозмонда кӯшишҳоро бекор мекунад. Ноками ҷустуҷӯи яке аз оилаҳо ё холӣ будан дигар оиларо дер некунад.

Redirect поён то 5 қабат аст, 301, 302, 303, 307 ва 308 дастгирӣ мешаванд. Дархостҳои ғайри-idempotent барои 303 ва 301/302 ба `GET` табдил дода шуда ва ҷисми дархост партофта мешавад, ҳамзамон ҳудудҳое, ки вобаста ба ҷисми дархостанд, нест карда мешаванд; 307/308 усул ва ҷисми такроршаванда-ро нигоҳ медоранд, агар такрор ғайриимкон бошад, ҷавоб бо ҳамон ҳолат бармегардонида мешавад. `Location`-и нисбӣ мувофиқи RFC 3986 ҷамъ мешавад, ишораҳои танҳо ба fragment мисли `#fragment` роҳи ҷорӣ ва query string-ро нигоҳ медоранд, қабати ғайри-масъадӣ `authorization`, `cookie`, `proxy-authorization` ва `host`-и кӯҳноро нест мекунад. Вақте шумораи қабатҳо тамом шавад, `ReqError::TooManyRedirect` бармегардонида мешавад; агар `with_max_redirect`-ро 0 гӯзоред, redirect пайравӣ намешавад ва мустақиман ҷавоби `3xx` бармегардонӣ мешавад.

## Тарҳбандии файлҳо

- `src/client/`: муштарӣ, сохтмондиҳанда, дархосту ҷавоб, муштарии пешфарз ва тақсимкунандаи протоколҳо. Мувофиқи вазифаҳо ба `mod.rs` (ҳастаи муштарӣ ва тақсимкунандаи протоколҳо), `builder.rs` (сиёсати муштарӣ ва танзими TLS), `h2_pool.rs` (ҷадвали пайвастагиҳои мультиплексишуда ва поксозии пайвастагиҳои холӣ), `request.rs` (модели дархост ва сохтмондиҳанда), `response.rs` (сарлавҳаҳои ҷавоб ва бадани ҷараёнии ҷавоб), `conn.rs` (интиқол ва иҷораи пайвастагӣ), `redirect.rs` (тақроран иҷро кардани бозгашт), `default.rs` (муштарии пешфарзи маҳаллии ришта) ҷудо шудаанд.
- `src/mid.rs`: middleware-и `AsyncFn`, `Next`, `pipe`, `Middleware` ва такрор, тайм-аут, гирифтани сар.
- `src/auth.rs`: parse-и URL ва authority-и 24-байтаи дар дохил.
- `src/pool/`: захираи пайвастагиҳои холӣ бо назорат мувофиқи домен ва ҳаҷми умумӣ, бо қанҷҳои барқарорсозӣ; ба `mod.rs` (сиёсат), `inner.rs` (ҷадвали доменҳо ва тӯдаи LRU), `lease.rs` (дастакҳои захира ва иҷора), `reclaim.rs` (қанҷҳои барқарорсозӣ) ҷудо шудаанд.
- `src/h1/`: диди сарлавҳаҳои HTTP/1.1, хондани қисмат-ба-қисмат ва рамзгузории дархост; ба `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` ҷудо шудаанд; грамматикаи умумӣ ва тирезаи хондан аз `hio_http1` гирифта мешаванд, дар `scan.rs` танҳо муҳоссаи тунуки махсус барои HTTP/1.1 нигоҳ дошта мешавад.
- `src/h2/`: мультиплекси муштарии HTTP/2, назорати дуҷонибаи ҷараён, мошини ҳолати ҷараён ва даромадгоҳи пайвастагӣ; ба `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` ҷудо шудаанд; рамзкушоӣ ва рамзгузории кадрҳо ва константаҳо аз `hio_h2::frame` гирифта мешаванд.
- `src/error.rs`: `ReqError`-и мутаваққиф, хатоҳои вобастаҳо бо шакли шаффоф интиқол меёбанд.
- `tests/client.rs`: ҳолатҳои end-to-end барои HTTP/1.1, HTTP/2, боркунии файл, redirect, JSON, middleware, клиенти поёнӣ ва TLS.
- `tests/read_timeout.rs`: санҷишҳои муҳлати холӣ дар хондан, сифр кардани ҷараёнҳои суст, буриши бадани калон, мерос гирифтани бозгашт ва хориҷ кардани пайвастагиҳои зомбии мультиплекси HTTP/2.
- `tests/h1.rs`: санҷишҳои скан кардани паёмҳо ва таҳлили сарлавҳаҳои HTTP/1.1.
- `tests/h2.rs`: ҳолатҳои regression барои codec-и HPACK, машинаи ҳолати рамҳо, идоракунии оқим, бекоркунӣ ва бигардонӣ.
- `tests/pool.rs`: санҷишҳои иҷораи захираи пайвастагӣ, ҳадди доменҳо ва барқарорсозӣ.
- `tests/miri_mem.rs`: бекоркунӣ, такрори нима-пакет, бекоркунии сад оқим, баргашти пу ба сифр ва санҷиши зичии ҳазор пайваст.

## Таҳлис

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Қисми симулосии `tests/miri_mem.rs` дар зер Tree Borrows ва санҷиши сахти сарчашмаи Miri иҷро мешавад; қисми воқеии loopback дар Linux ва macOS ҳазор пайвисти keep-alive месозад, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ва `kb_per_conn`-ро мебарорад ва санҷиш мекунад, ки шумораи дескрипторҳо ба оғоз баргардонида шудааст. Дар Linux, агар `ktls` фаъол бошад ва ядро модули `tls`-ро бор карда бошад, `ktls_cnt` бояд 1000 ва `user_tls_size` бояд 0 бошад; агар на, ба TLS-и фазои корбар бармегардад ва ҳар пайваст камтар аз 2 KB ишғол мекунад.

## Тафсилоти арзёбии самаранокӣ

${ ./bench/detail.md }
