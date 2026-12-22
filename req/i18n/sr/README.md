# hio_req

Локални за нити HTTP клијент за hio.

Он спаја URL са базом веза, HTTP/1.1 порукама, HTTP/2 мултиплексирањем, HPACK-ом, DNS-ом, TLS-ом и JSON-ом у истом слоју, али је сваки део међусобно независан: свака веза припада једном јеру, стање се управља помоћу `Rc`, `RefCell`, `Cell`, а на топом путу нема брава нити атомских операција.

Горњи слој може да пише `get`, `post` и `.await` као код обични клијенти, а доњи слој и даље поново користи једнојерну базу веза и мултиплексиране везе; middleware-и се комбују у Rust 2024 помоћу `AsyncFn`, цела ланка се мономорфише у времену компилације, без генерисања `Box<dyn ...>`.

## Процена перформанси

${ ./bench.md }

## Основне карактеристике

- Једнојерно без брава: база веза, табла потока и прозор протока су моделирани према нити-власништву, без дељења између јера.
- Поновна употреба веза: HTTP/1.1 неактивне везе се рециклирају по сајту, након исцрпљивања `keep-alive` одговора се аутоматски враћају у базу; HTTP/2 везе остају по сајту и поново се користе.
- Аутоматски преговор протокола: TLS пружа `h2` и `http/1.1` преко `AlpnPolicy`, након рукања се према `alpn_protocol` бира мултиплексирање или поруковна веза; у отвореном тексту се директно може користити HTTP/2 претходно знање.
- Нулта копија при слању: `.body_file(file, offset, len)` иде кроз `send_file` у отвореном тексту или на вези са кернелским откивањем; на корисничком TLS-у се аутоматски враћа на енкриптовано читање и писање, никада не заобилази заштиту записа.
- Нулта копија при пријему: `chunk_managed` за HTTP/2 директно враћа пул-фрам блокове; HTTP/1.1 копира један пут из прозора везе и одмах врати прозор.
- Мономорфизовани middleware: `AsyncFn`, `Next`, `pipe` и `Middleware` формирају цевовод без паковања, понављање, истек времена и ауторизациона заглавља се инлайнирају у времену компилације.
- Стриктна заштита порука: сукобљење `Content-Length`, истовремено постојање `Transfer-Encoding` и `Content-Length`, obs-fold и други ризици крађе захтева биће одбијени.
- Опционални JSON: `sonic-rs` се уводи само када је укључена `json` карактеристика, подразумевана изградња нема JSON зависности.
- Подразумевана селекција садржаја и стриминг деконпресија: када позивалац изричито не наведе `accept-encoding` и не користи `Range`/`HEAD`, аутоматски се шаље `zstd, br, gzip`, а тело одговора се инкрементално декодира у `chunk_managed`, `into_buf` и `json`; `auto_decompress(false)` задржава изворне компримоване бајтове, а неуспех деконпресије оштећује везу и не враћа је у пул. Карактеристика `compress` подразумевано је укључена.

## Употреба и интерфејс

Примери доле одговарају `examples/req_basic.rs`, на детерминистичком симулационом позадини покрећу keep-alive сервер, редом демонстрирају middleware за понављање, middleware за ауторизационо заглавље, нити-локални `get`/`post` и `into_buf`.

```rust
//! Демонстрација HTTP/1.1 која ради на детерминистичком симулационом позадини.
//!
//! Програм прво покрене keep-alive сервер у процесу, намерно пресече први одговор да би middleware за понављање имала посла,
//! затим шаље захтеве одвојено кроз типизовани клијент и нити-локалне функције за лакше коришћење.
//! Ништа не додирује стварне сокове, стога се одмах заврши на било којој платформи.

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

/// Највећи број бајта које сервер чита у једном прочитом.
const READ_CHUNK: usize = 4096;

/// Тело одговора које сервер враћа након што се веза обично успостави.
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

    // Први захтев наиђе на прекинути одговор, middleware за понављање отвори нову везу и успостави га.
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

    // Middleware за заглавље додаје поље у обичан захтев.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Лакши пут користи нити-локални подразумевани клијент.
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

    // Конструктор middleware-а је обична вредност; ова линија само демонстрира да се заглавље-помоћна вредност може конструисати без држања клијента.
    let _mid = header_mid("x-example", "value");
  });
}

/// Настави да читаш више бајтова и пиши у `buf`, враћа `false` када се улаз заврши.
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

/// Прочитај једно захтевно заглавље и врати његову дужину.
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

/// Сервирај keep-alive захтеве; први одговор је намерно прекинут.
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

## Контрола функција

Подразумевано није укључена нити једна опционална зависност.

- `json`: укључује `sonic-rs` код/декод, додаје `.json_body()`, `Response::json()` и `DefaultResponse::json()`.
- `tls`: омогућава `hio_tls`, `rustls` и `webpki-roots`, додаје HTTPS, уграђене Mozilla коренске сертификате, ALPN преговарање, `ClientBuilder::with_tls_cfg` и `with_root_cert`.

kTLS нема засебну функцију `hio_req`: одређује га `hio_tls/ktls` у графу зависности. `Client::ktls_conn_cnt()` и `user_tls_size()` пријављују стање офлоадовања неактивних веза.

У зависности `Cargo.toml`-а отворите према потреби, на пример истовремено укључите JSON и TLS: `features = ["json", "tls"]`.

## Клијент

`ClientBuilder::new(driver)` прима један драйвер, након изградње даје клонирајући `Client`. Клонирање само повећа један број референци, све ручке деле базу веза, парсер и TLS конфигурацију.

Клок за `Client<D, C = SystemClock>` и `ClientBuilder<D, C = SystemClock>` представља генерички параметар, а подразумевано се користи системски часовник.

Честа конфигурација:

- `with_timeout(Duration)`: подразумевани рок за цео захтев, `.timeout()` може по захтеву преписати.
- `with_read_timeout(Duration)`: време истека на неактивност за једно читање, подразумевано `None`; покрива TLS рукавање, заглавље одговора и пријем тела одговора у деловима, време се аутоматски ресетује при сваком примљеном податку, неактивне мртве везе у HTTP/2 аутоматски се затварају и уклањају, `.read_timeout()` може се подесити по захтеву.
- `with_pool_cfg(PoolCfg)`: лимит неактивних веза по сајту и глобално, време живљења неактивних.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` или `H2PriorKnowledge`.
- `with_max_redirect(u32)`: подразумева 5; постављање на 0 значи да се не прати прерускирање.
- `with_resolver(Resolver)`: замењује подразумевани DNS резолвер (подразумевано учитава системску DNS конфигурацију преко `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: замењује часовник који се користи за временске ознаке неактивности и мења параметар часовника у конструктору на `C2`; у детерминистичним тестовима уноси се симулирани погон.
- `with_tls_cfg(ClientConfig)`: користи потпуну rustls конфигурацију коју је изградио позивалац (замењује уграђене коренске сертификате); приликом изградње и даље се преклапају `alpn_protocols` и омогућава извлачење кључева саобраћаја.
- `with_root_cert(der)`: додаје један DER поверени сидро поред уграђених Mozilla коренских сертификата (`webpki-roots`).

Подразумевано су омогућени уграђени Mozilla коренски сертификати (`webpki-roots`), па за директан захтев уобичајених HTTPS сајтова није потребна додатна конфигурација; ако су потребни самопотписани или приватни CA, позивом `.with_root_cert(der)` може се додати поверени сидро, а помоћу `.with_tls_cfg(cfg)` може се у потпуности прилагодити конфигурација.

```rust
// Директан приступ јавним HTTPS сајтовима помоћу уграђених коренских сертификата; за приватне CA може се додатно позвати .with_root_cert(der) ради додавања повереног сидра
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

`Client` пружа `get`, `post`, `put`, `delete`, `head`, `patch`, `options` и `request(method, url)`. Сви методи `RequestBuilder<'a, D, C>` су ланчани, а URL и поља преузимају улазне податке позиваоца преко `Cow`:

- `header(name, value)`: додаје поље, назив се увек претвара у мала слова; назив и вредност могу бити преузети као `&str`, а до 8 поља чува се инлајн.
- `body_buf(impl IoBuf)`: копира видио префикс као меморијско тело.
- `body_local(LocalBuf)`: директно предаје меморијско тело, више се не копира.
- `body_file(file, offset, len)`: користи интервал фајла као тело захтева.
- `timeout(Duration)`: преписује рок за овај захтев.
- `read_timeout(Duration)`: замењује време истека на неактивност при читању за овај захтев.
- `json_body(&T)`: серијализује у JSON тело и поставља садржајни тип.
- `send()`: шаље кроз подразумевани цевовод.
- `send_with(mid)`: додаје још један middleware слој ван `Client::execute`.
- `into_request()`: само парсира URL и враћа `Request`, погодно за комбиновање сопствених сервиса.

`Response` излаже:

- `status()`: `StatusCode`, може се прочитати преко `as_u16()` и `reason()`, а категорија се одређује помоћу `is_success()` / `is_bodyless()`.
- `header(name)`: тражи прво поље према имену, без разлике величине слова.
- `header_li()`: враћа итератор без алокације који прелази сва поља у редоследу на линији.
- `chunk_managed()`: враћа следећи `LocalBuf` одломак, враћа `None` када се заврши.
- `into_buf()`: обједињује преостало тело одговора у један `LocalBuf`. Пошто одговор подразумеваног клијента већ поседује цело тело одговора, његов `into_buf()` синхроно враћа бафер и више не опакује у `Result`.
- `json::<T>()`: декодује преостало тело одговора у JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: чита или динамички подешава време истека на неактивност за наредни пријем тела одговора.

Tipovi za telo zahteva, metod i kod statusa su redom `Body`, `Method`, `StatusCode` i `HeaderPair`; `Method` i `StatusCode` potiču iz `hio_http_base::vocab` i zajednički su sa servisnom stranom. Prošireni metodi se validiraju preko `custom_method(name)` prema token sintaksi iz RFC 9110, a vraća se metodu varijanta i originalni token; `method(name)` na builder-u direktno zamenjuje metodu.

## Middleware

Middleware-и се граде на `AsyncFn`: сервис је било који `AsyncFn(Request) -> Result<Response>`, middleware је `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` комбује обоја, `Middleware` даље пакује комбиновани резултат, цела ланка нема динамичку диспетчу.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware-и који морају да чувају конфигурацију се реализују преко `Mid`: његова `run` метода користи унутрашњи сервис као генерички параметар, стога помоћне функције не морају да назову конкретан тип сервиса, и даље потпуно мономорфизовани.

- `retry_mid(RetryCfg)`: ponavlja se samo za idempotentne metode; podrazumevano se ponavlja dva puta. `RetryCfg` podržava `with_max_retry`, `with_delay` i `with_backoff`, a ugrađena detekcija pokriva `UnexpectedEof`, resetovanje veze, prekid cevi i istek tajmera. Zahtevi čije telo odgovora se ne može ponovo emitovati (npr. otvorena datoteka) neće biti ponovljeni.
- `timeout_mid(Duration)`: рок за један покушај, при истек враћа `ReqError::Timeout`.
- `header_mid(name, value)`: додаје када поље недостаје.
- `bearer_auth_mid(token)`: додаје `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` повезује оригинални `AsyncFn` middleware, `Middleware::with_mid` повезује `Mid` конструктор, оба се могу алтернативно ланчано комбиновати.

## Нити-локални подразумевани клијент

`install_default_client(client)` инсталира конкретан клијент на тренутну нит, `clear_default_client()` обрише. Након тога директно се могу позивати слободне функције, не мораш да експлицитно држиш клијент:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

Slobodne funkcije uključuju `get`, `post`, `put`, `delete`, `head`, `patch`, `options` i `request(method, url)`; vraćaju `DefaultRequestBuilder`, a nakon slanja se dobija `DefaultResponse`. Podrazumevano slot se čuva pomoću `thread_local! { LazyCell<RefCell<Option<...>>> }` i ne alokira se dok se ne koristi.

Овај лакши пут мора да уклони конкретан тип драйвера, стога сваки позив пакује локални future; типизовани `Client` и цео middleware цевовод остају без паковања. Када нема инсталираног клијента, слање враћа `ReqError::NoDefaultClient`.

## Поновна употреба веза и преговор протокола

HTTP/1.1 veze se raspoređuju po sajtu u `ConnPool`. Kada je telo odgovora potpuno ispražnjeno i `keep-alive` važi, najam se vraća u pool pomoću `mark_reusable`; ako zahtev ima `Connection: close` u zaglavlju, veza se ne vraća u pool čak ni ako odgovor deklariše trajnu vezu, a veze koje su unapred odbačene, imaju grešku protokola ili istek tajmera se direktno zatvaraju. 1 Hz hook za oslobađanje na izvršavaču čisti istekle neaktivne veze, `Client::idle_conn_cnt()` i `idle_site_cnt()` omogućavaju praćenje stanja pool-a; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` i `driver` su ostale tačke za opservabilnost.

HTTP/2 везе се чувају по сајту у мапирању на једно језгро, а више захтева на истој вези сваки поседује засебан `H2Stream`. Након што веза прими `GOAWAY`, дође до грешке у преносу или се затвори, следећа потрага ће је уклонити и по потреби креирати нову; мапирање има горњу границу по сајту, а када се она пређе, најпре се избацују недоступне везе. Број истовремених токова рачуна се у складу са RFC 9113 §5.1.2 при чему се локално послати токови са `END_STREAM` и даље сматрају half-closed и заузимају квоту на супротној страни све док и одговор не заврши. Привремени одговори `1xx` одбацују се и не рачунају се у горњу границу истовремености; `1xx` са `END_STREAM` и више од 8 `1xx` доводе до ресетовања грешком токова; `te` се прослеђује само када је вредност `trailers`, док се остала поља везана за везу не шаљу. Задоцњени `DATA` на већ затвореном току и даље се рачуна у прозор везе, а његов лимит се, као и код нормалног пријема, враћа у пакетима од половине прозора, без појединачног повећања `WINDOW_UPDATE` за сваки оквир.

При избору протокола:

- Отворени текст са `H2PriorKnowledge`: директно расцепај `TcpStream`, пошаљи HTTP/2 претходно знање.
- Отворени текст са другим стратегијама: користи HTTP/1.1.
- TLS: након руковања чита се ALPN; ако се договори `h2`, TLS ток се раздваја и прелази на HTTP/2; ако `H2PriorKnowledge` не договори `h2`, директно се враћа грешка протокола, док се за остале политике прелази на HTTP/1.1.

Када је домаћин URL-а IPv4 или IPv6 литерал, директно се везује, без DNS упита; други домови се обрађују према RFC 8305 Happy Eyeballs v2: паралелни упити AAAA и A, наизменичко поредање по породицама, на сваких 250 милисекунда покрени следећу везу, први успешан побеђује и поништи остале покушаје. Неуспех или празнина упита једне породице неће успорити другу.

Прерускирање подразумева највише 5 скока, подржава 301, 302, 303, 307, 308. Неидемпотентни захтеви са 303 и 301/302 се конвертују у `GET` и одбацују тело захтева, истовремено бришу поља која описују тело захтева; 307/308 задржавају метод и поново пуштано тело, када се не може поново пуштати враћа одговор као што је. Релативни `Location` се споја према RFC 3986, `#fragment` и сличне само фрагментне референце задржавају тренутни пут и стринг упита, међуизворни скок брише `authorization`, `cookie`, `proxy-authorization` и старо `host` поље. Када се скокови потроше, враћа `ReqError::TooManyRedirect`; постављање `with_max_redirect` на 0 значи да се не прати, директно враћа `3xx` одговор.

## Структура датотека

- `src/client/`: клијент, конструктори, захтеви и одговори, подразумевани клијент и распоређивач протокола. По одговорностима је подељен на `mod.rs` (основни клијент и распоређивач протокола), `builder.rs` (подешавања клијента и TLS конфигурација), `h2_pool.rs` (табела мултиплексованих веза и чишћење неискоришћених веза), `request.rs` (модел захтева и конструктори), `response.rs` (заглавља одговора и токовни садржај одговора), `conn.rs` (пренос и закуп веза), `redirect.rs` (поновно слање преусмеравања) и `default.rs` (подразумевани клијент по нити).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` и понављање, истек времена, инжектирање заглавља.
- `src/auth.rs`: URL парсирање и 24-бајтски инлајн authority.
- `src/pool/`: пул неискоришћених веза и хукови за повраћај ресурса, контролисани по сајту и укупном броју, подељен на `mod.rs` (политика), `inner.rs` (табела сајтова и LRU куп), `lease.rs` (ручице пула и закупи) и `reclaim.rs` (хукови за повраћај ресурса).
- `src/h1/`: приказ заглавља HTTP/1.1, читање по деловима и кодирање захтева, подељен на `scan.rs`, `head.rs`, `conn.rs` и `encode.rs`; општа граматика и прозор за читање потичу из `hio_http1`, док `scan.rs` задржава само танку облогу специфичну за HTTP/1.1.
- `src/h2/`: мултиплексовање HTTP/2 клијента, двосмерна контрола протока, стање токова и улазне тачке везе, подељен на `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs` и `stream.rs`; кодирање и декодирање оквира и константе потичу из `hio_h2::frame`.
- `src/error.rs`: уједначени `ReqError`, зависне грешке се транспарентно преносе.
- `tests/client.rs`: HTTP/1.1, HTTP/2, фајл слање, прерускирање, JSON, middleware, подразумевани клијент и TLS крај-до-крај случајеви.
- `tests/read_timeout.rs`: тестови за истека времена неактивности при читању, ресетовање спорих токова, скраћивање великих тела захтева, наслеђивање преусмеравања и уклањање мртвих веза насталих HTTP/2 мултиплексовањем.
- `tests/h1.rs`: тестови за скенирање порука и парсирање заглавља HTTP/1.1.
- `tests/h2.rs`: HPACK енкод/декод, фрам стање машина, контрола протока, поништавање и буди регресија случајеви.
- `tests/pool.rs`: тестови за закуп веза у пулу, горњу границу по сајту и повраћај ресурса.
- `tests/miri_mem.rs`: поништавање, пола пакет понављање, сто поток поништавање, рециклеријања на нулу и хиљада веза густина аудит.

## Тестови

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

Симулациони део `tests/miri_mem.rs`-а ради под Miri Tree Borrows и строгом изворном провером; стварни лупбек део на Линукс и macOS-у успостави хиљаду keep-alive веза, исписује `ktls_cnt`, `user_tls_size`, `rss_delta_kb` и `kb_per_conn`, и провери да број дескриптора врати на почетну тачку. На Линуксу када је `ktls` укључен и кернел је учитао `tls` моду, `ktls_cnt` треба да буде 1000, `user_tls_size` треба да буде 0; иначе се враћа на кориснички TLS, по вези заузимање мање од 2 KB.

## Детаљи процене перформанси

${ ./bench/detail.md }
