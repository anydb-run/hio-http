# hio_req

hio өчен поток-аерым HTTP-клиенты.

Ул URL, бәйләнешләр пулын, HTTP/1.1 мәгълүматын, HTTP/2 мультиплексациясен, HPACK, DNS, TLS һәм JSON бер ук дәрәҗәгә урнаштыра, әмма һәр компонент бәйсез: һәр бәйләнеш бер ядрога гына карый, халәт `Rc`, `RefCell`, `Cell` аша идарә ителә, җылы юлда замоклар да атомар операцияләр дә юк.

Югары катлам гадәти клиент кебек `get`, `post` һәм `.await` яза ала; түбән катлам һан да бер ядролы бәйләнешләр пулын һәм мультиплексацияле бәйләнешләрне кабат куллана. Middleware Rust 2024нең `AsyncFn` аша берләштерелә, бөтен чылбыр компиляция вакытында моноформалаштырыла, `Box<dyn ...>` тудырылмый.

## Җитезлекне бәяләү

${ ./bench.md }

## Төп үзенчәлекләр

- Бер ядролы, замоксыз: бәйләнешләр пулы, агым таблицасы, агым терезәсе — барысы да поток милке буенча модельләнә, ядролар аша уртаклаштырылмый.
- Бәйләнешләрне кабат куллану: HTTP/1.1 буш бәйләнешләр сайт буенча җыела, `keep-alive` җавабы тулысынча унелгәннан соң автоматик рәвештә пулыга кайта; HTTP/2 бәйләнешләре сайт буенча даими саклана һәм кабат кулланыла.
- Протоколы автоматик килешү: TLS `AlpnPolicy` буенча `h2` һәм `http/1.1` тәкъдим итә, аңкытаннан соң `alpn_protocol` буенча мультиплексацияле яки пакет бәйләнеше сайлана; ачык мәгатта HTTP/2 алдан белемен турыдан-туры кулланырга мөмкин.
- Нуль-копирование йөкләү: `.body_file(file, offset, len)` ачык яки ядро оффлоад ителгән бәйләнештә `send_file` аша бара; кулланучы тавызындагы TLS-та автоматик рәвештә шифрланган уку/язуга кайта, TLS яздырылмаларының яклавын һичкайда атлап үтми.
- Нуль-копирование кабул итү: HTTP/2нең `chunk_managed` пулылашкан кадр блокларын турыдан-туры кире кайтара; HTTP/1.1 бәйләнеш укыу терезәсеннән бер кисәк копияләп ала һәм шунда ук терзәне кайтарып бирә.
- Моноформал middleware: `AsyncFn`, `Next`, `pipe` һәм `Middleware` нуль-квотулау конвейерен төзи; кабатлау, вакыт чыгу һәм авторизация тәрәзәләре барысы да компиляция вакытында инлайнлана.
- Каты мәгълүмат яклавы: бәрешкә килгән `Content-Length`, `Transfer-Encoding` һәм `Content-Length` бергә булу, obs-fold һ.б. тәкъдимне җибәрү хәүпсезлек факторлары барысы да кире кагыла.
- Ияртеп алына торган JSON: `json` функциясен активлашканда гына `sonic-rs` кертелә, тәкъдим ителгән төзүдә JSON бәйлелеге юк.
- Килешүнең стандарт режимы һәм агымлы декомпрессия: чакыручы `accept-encoding` кырын ачыктан-ачык күрсәтмәгән һәм `Range`/`HEAD` кулланмаган очракта `zstd, br, gzip` автоматик рәвештә җибәрелә, җавап гәүдәсе `chunk_managed`, `into_buf` һәм `json` эчендә өлешләп декодлана; `auto_decompress(false)` башлангыч компрессияләнгән байтларны саклый, декомпрессия уңышсыз булса, бәйләнеш зарарлана һәм пулга кире кайтарылмый. `compress` үзенчәлеге килешү буенча кабызылган.

## Куллану һәм интерфейслар

Түбәндәге мисал `examples/req_basic.rs` файлына туры килә; билгеле симуляция арыянда keep-alive сервисын йөртеп, кабатлау middlewareне, авторизация тәрәзә middlewareне, потка махсус `get`/`post` һәм `into_buf` тәртип белән күрсәтә.

```rust
//! Билгеле симуляция арыянда эшләүче HTTP/1.1 демонстрациясе.
//!
//! Программа башта процесс эчендә keep-alive сервисын йөртә, беренче җавапны максатчан кисеп бетерә,
//! аннары аерым аерым типлы клиент аша һәм потка махсус җиңел функцияләр аша тәкъдимнәр җибәрә.
//! Бөтен процесста чын socketларга тиеп бетми, шуңа күрә кайсы платформада да шунда ук тәмамлана。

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

/// Демонстрация сервисы бер ук укытуда ала ала иң зур байт саны.
const READ_CHUNK: usize = 4096;

/// Бәйләнеш нормаль хәлдә булганда сервис кире кайтаручы җавап теле.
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

    // Беренче тәкъдим киселгән җавапка очрый, кабатлау middleware яңа бәйләнеш ачканнан соң уңышлы тәмамлана.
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

    // Тәрәзә middleware гади тәкъдимгә бер өлеш кертә。
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Җиңел юл потка махсус тәкъдим ителгән клиентны куллана。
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

    // Middleware конструкторы гади кыйммәткә генә тәэсир итә; бу юл клиент сакламыйча да тәрәзә ярдәмче кыйммәтен төзергә мөмкинлеген күрсәтә。
    let _mid = header_mid("x-example", "value");
  });
}

/// `buf`-ка тагын да күбрәк байт укуны дәвам итә, кертеп тамамланганда `false` кире кайтара。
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

/// Тәкъдим тәрәзәсен укый һәм аның озынлыгын кире кайтара。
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

/// Keep-alive тәкъдимнәрен хезмәт итә; беренче җавап максатчан киселгән。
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

## Функцияләрне каплау

Тәкъдим ителгән рәвештә ияртеп алына торган бәйлелекләрнең берсе дә активлаштырылмый。

- `json`: `sonic-rs` кодлау/декодлау активлана, `.json_body()`, `Response::json()` һәм `DefaultResponse::json()` өстәлә.
- `tls`: `hio_tls`, `rustls` һәм `webpki-roots` активлаштырыла; HTTPS, эчке Mozilla тамыр сертификатлары, ALPN килешүе, `ClientBuilder::with_tls_cfg` һәм `with_root_cert` өстәлә.

kTLS өчен аерым `hio_req` функциясе юк: ул бәйлелекләр графындагы `hio_tls/ktls` белән билгеләнә. `Client::ktls_conn_cnt()` һәм `user_tls_size()` буш торган бәйләнешләрнең аермалы халәтен күрсәтә.

`Cargo.toml` бәйлелекләрендә кирәк булганда ача, мәсәлән JSON һәм TLS бергә активлаштыру: `features = ["json", "tls"]`.

## Клиент

`ClientBuilder::new(driver)` драйвер кабул итә, төзелгәннән соң клонлап була торган `Client` бирә. Клонлау референс санагын бер тапкыр гына арттыра; барлык дескрипторлар бәйләнешләр пулын, резолверны һәм TLS көйләнешләрен уртак куллана.

`Client<D, C = SystemClock>` һәм `ClientBuilder<D, C = SystemClock>` өчен сәгать — дөйем параметр, элеккечә система сәгате кулланыла.

Гадәти конфигурация:

- `with_timeout(Duration)`: бөтен тәкъдим өчен тәкъдим ителгән вакыт чиге, `.timeout()` тәкъдим буенча алмаштырыла ала。
- `with_read_timeout(Duration)`: бер уку буш торган вакыт чиге, элеккечә `None`; TLS кул селтәшүен, җавап башлыкларын һәм җавап тәнен өлешләп кабул итүне каплап китә, һәр мәгълүмат кабул ителгән саен автоматик яңартыла, HTTP/2дә тын калган үле бәйләнешләр автоматик ябылып пулдан чыгарыла, `.read_timeout()` сорау буенча аерым билгеләргә мөмкин.
- `with_pool_cfg(PoolCfg)`: һәр сайт һәм гомуми өчен буш бәйләнешләр өсте чиге, буш яшәү вакыты。
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` яки `H2PriorKnowledge`.
- `with_max_redirect(u32)`: тәкъдим ителгән 5; 0 иткәндә юнәлтеп җибәрүне тәмам итми。
- `with_resolver(Resolver)`: элекке DNS-резолверны алыштыра (элеккечә `load_system_cfg` аша система DNS көйләнешләре йөкләнә).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: буш торган вакыт тамгалары өчен кулланыла торган сәгатьне алыштыра һәм төзүченең сәгать параметрын `C2` итеп үзгәртә; билгеле сынауларда симуляцияләнгән драйвер тапшырыла.
- `with_tls_cfg(ClientConfig)`: чакыручы төзегән тулы rustls көйләнешен куллана (эчке тамыр сертификатларын алыштыра); төзү вакытында `alpn_protocols` барыбер каплап кителә һәм трафик ачкычларын чыгару активлаштырыла.
- `with_root_cert(der)`: эчке Mozilla тамыр сертификатларына (`webpki-roots`) өстәп, бер DER ышаныч тамыры өсти.

Элеккечә эчке Mozilla тамыр сертификатлары (`webpki-roots`) актив; гадәти HTTPS-сайтларга өстәмә көйләнешсез турыдан-туры сорау җибәрергә мөмкин. Үз-үзенә имзаланган яки шәхси CA кирәк булса, `.with_root_cert(der)` аша ышаныч тамырын өстәргә яки `.with_tls_cfg(cfg)` аша тулысынча үзгәртеп көйләргә мөмкин.

```rust
// эчке тамыр сертификатларын турыдан-туры кулланып җәдидә HTTPS-сайтларга керергә; шәхси CA өчен `.with_root_cert(der)` аша ышаныч тамырын өстәргә мөмкин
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

`Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` һәм `request(method, url)` ысулларын тәкъдим итә. `RequestBuilder<'a, D, C>` ысулларының барысы да чылбырлы; URL һәм кырлар өчен `Cow` аша чакыручы кереш мәгълүматы алына:

- `header(name, value)`: кыр өсти, исемнәр бердәй кечкенә хәрефкә әверелә; исем белән кыйммәт `&str` рәвешендә алынырга мөмкин, кырлар саны 8дән артмаса алар эчке урында саклана.
- `body_buf(impl IoBuf)`: күренүче алдан тирәлекне хәтердәге телгә копияли。
- `body_local(LocalBuf)`: хәтердәге телне турыдан-туры тапшыра, копияләми。
- `body_file(file, offset, len)`: файл кисәген тәкъдем теленә итеп куллана。
- `timeout(Duration)`: бу тәкъдимнең вакыт чиген алмаштыра。
- `read_timeout(Duration)`: бу сорау өчен уку буш торган вакыт чиген каплап китә.
- `json_body(&T)`: JSON теленә сериализацияли һәм эчке төрне бәяли。
- `send()`: тәкъдим ителгән конвейер аша җибәрә。
- `send_with(mid)`: `Client::execute` тышына тагын бер middleware катламын салап җибәрә。
- `into_request()`: URL гына парслый һәм `Request` кире кайтара, үз тәшкил ителгән хезмәтләрне берләштерү өчен ыңгай。

`Response` ача:

- `status()`: `StatusCode`; аннан `as_u16()` һәм `reason()` укырырга, `is_success()` / `is_bodyless()` ярдәмендә классын билгеләргә мөмкин.
- `header(name)`: исеменнән беренче өлешне таба, хәреф зурлыгына карами。
- `header_li()`: барлык кырларны сызык тәртибендә йөри торган, бүленмә ясамаучы итератор кайтара.
- `chunk_managed()`: киләсе `LocalBuf` фрагментын кире кайтара, тамамланганда `None` кире кайтара。
- `into_buf()`: калган җавап тәнен бер `LocalBuf` эчендә берләштерә. Элеккечә клиент җавабы тулы җавап тәнен үзендә саклый, аның `into_buf()` буферны синхрон кайтара, `Result` белән урамый.
- `json::<T>()`: калган җавап телен JSON-нан декодлый。
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: алдагы җавап тәнен кабул итүдәге буш торган вакыт чиген укый яки динамик рәвештә үзгәртә.

сорау тәне, ысул һәм хал коды типлары — `Body`, `Method`, `StatusCode` һәм `HeaderPair`; `Method` белән `StatusCode` `hio_http_base::vocab` модуленнән алына һәм сервер белән уртак кулланыла. Өстәмә ысуллар `custom_method(name)` ярдәмендә RFC 9110 токен синтаксисы буенча тикшерелә, ысул вариантын һәм оригиналь токенны кайтара; төзүченең `method(name)` ысулы ысулны турыдан-туры алыштыра.

## Middleware

Middleware `AsyncFn` нигезләнгән: хезмәт теләсә кайсы `AsyncFn(Request) -> Result<Response>`, middleware — `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` икесеңне берләштерә, `Middleware` берләштерелгән нәтиҗәне тагын урамлаштыра, бөтен чылбырда динамик таныклык юк。

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Конфигурация сакларга кирәк булган middleware `Mid` аша реализация ителә: аның `run` ысулы эчке хезмәтне дженерик параметр итеп ала, шуңа күрә ярдәмче функцияләр конкрет хезмәт типын атап булмый, һан да тулысынча моноформалаштырыла。

- `retry_mid(RetryCfg)`: бары тик идентик ысулларны гына кабат сорау итә; элеккечә ике тапкыр кабатлана. `RetryCfg` `with_max_retry`, `with_delay` һәм `with_backoff` ярдәмендә көйләнә; эчке тикшерүләр `UnexpectedEof`, бәйләнешнең яңадан тоташтырылуын, каналның өзелүен һәм вакыт чигенүен каплап китә. Кабат сорау итеп булмый торган җавап тәннәре (мәсәлән, ачык файллар) өчен кабат сорау ясалмый.
- `timeout_mid(Duration)`: бер тапкырлану өчен вакыт чиге, вакыт чыкканда `ReqError::Timeout` кире кайтара。
- `header_mid(name, value)`: бу өлеш булмаса кертә。
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` кертә。

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` баштагы `AsyncFn` middlewareне тоташтыра, `Middleware::with_mid` `Mid` конструкторын тоташтыра; икесе чылбырлап алышып алына ала。

## Потка махсус тәкъдим ителгән клиент

`install_default_client(client)` конкрет клиентны яңагы потка урнаштыра, `clear_default_client()` бетерә. Шуннан соң ирекле функцияләрне турыдан-туры чакырып була, клиентны ачык тотып торырга кирәк түгел:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ирекле функцияләр арасында `get`, `post`, `put`, `delete`, `head`, `patch`, `options` һәм `request(method, url)` бар; алар `DefaultRequestBuilder` кайтара, җибәрелгәннән соң `DefaultResponse` алына. Элеккечә урын `thread_local! { LazyCell<RefCell<Option<...>>> }` аша саклана; кулланылмаганда бүленмә ясалмый.

Бу ыңгай юл конкрет драйвер тиен бәяләргә тиеш, шуңа күрә һәр чакыруда бер локаль future квотулана; типлы `Client` һәм бөтен middleware конвейер нуль-квотулауны саклый。Клиент урнаштырылмаса җибәрү `ReqError::NoDefaultClient` кире кайтара。

## Бәйләнешләрне кабат куллану һәм протокол килешүе

HTTP/1.1 бәйләнешләре сайт буенча `ConnPool` эченә урнаштырыла. Җавап тәне тулысынча укылган һәм `keep-alive` актив булганда, аренда `mark_reusable` аша пулга кире кайтарыла; сорау башлыгында `Connection: close` булса, җавап даими бәйләнеш белдерсә дә бәйләнеш пулга кайтарылмый, алдан ташланган, протокол хатасы яки вакыт чигенүе очраган бәйләнешләр турыдан-туры ябыла. Башкаручыдагы 1 Гц ешлыктагы җыю чигерүчесе вакыты чыккан буш бәйләнешләрне чистарта; пул торышын `Client::idle_conn_cnt()` һәм `idle_site_cnt()` аша күзәтергә мөмкин; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` һәм `driver` — калган күзәтү кереш нокталары.

HTTP/2 бәйләнешләре сайт буенча һәр үзәккә аерым картада саклана, бер үк бәйләнештәге берничә сорауның һәркайсы үзенең аерым `H2Stream`-ын тотып тора. Бәйләнеш `GOAWAY` алганнан, тапшыру уңышсыз булганнан яки ул ябылганнан соң, киләсе эзләү вакытында ул алып ташлана һәм кирәк булса яңасы булдырыла; картада сайтлар саны чикләнгән, чиктән ашканда башта кулланып булмый торган бәйләнешләр чыгарыла. Бер үк вакыттагы агымнар саны RFC 9113 §5.1.2 буенча теркәлгән агымнар исәбенә санала: локаль якта `END_STREAM` җибәрелгән агымнар да half-closed дип санала һәм җавап юнәлеше дә тәмамланганчы каршы якның квотасын били. `1xx` арадаш җаваплар ташлана һәм бер үк вакыттагы агымнар чигенә кертелми; `END_STREAM` белән килгән `1xx` һәм 8 дән артык `1xx` агым хатасы буларак яңадан башлана; `te` кыры кыйммәте `trailers` булганда гына алга җибәрелә, бәйләнешкә кагылышлы башка кырлар челтәргә чыгарылмый. Ябылган агымга соңарып килгән `DATA` бәйләнеш тәрәзәсенә барыбер кертелә, аның квотасы гадәти кабул итү юлындагы кебек ярым тәрәзә күләмендә төркемләп кире кайтарыла һәм `WINDOW_UPDATE` һәр кадр өчен арттырылмый.

Протокол сайлаганда:

- Ачык мәгат + `H2PriorKnowledge`: `TcpStream`-ны турыдан-туры аералы, HTTP/2 алдан белем җибәрә。
- Ачык мәгат + башка сәяси: HTTP/1.1 куллана。
- TLS: кул селтәшүеннән соң ALPN укыла; `h2` килешелсә, TLS агымы бүленә һәм HTTP/2-гә күчә; `H2PriorKnowledge` белән `h2` килештерелмәсә, турыдан-туры протокол хатасы кайтарыла, башка стратегияләр HTTP/1.1-гә кире кайта.

URL хуҗысы IPv4 яки IPv6 литералы булганда турыдан-тури тоташа, DNS соравы җибәрми; башка хуҗалар RFC 8305нең Happy Eyeballs v2 буенча эшләнә: AAAA һәм A параллель сорала, адрес гаҗәләр буенча алышып тәртипләнә, 250 миллисекунт саң киләсе бәйләнеш башлана, беренче уңышлы җиңеп калган калган тырышлыкларны бетерә。Бер адрес гаҗәле соравы уңышсыз яки буш булса да икенче гаҗәлне тартып тормый。

Юнәлтеп җибәрү тәкъдим ителгән иң күп 5 адым; 301, 302, 303, 307, 308 тәкъдим ителә。303 һәм 301/302нең идемпотент булмаган тәкъдимнәре `GET`-ка әйләндерелә, тәкъдем теле атыла, шул ук вакытта шул телне тасвирлаучы өлешләр чыгарыла; 307/308 ысулны һәм кабатланырга мөмкин тәкъдем телен саклый, кабатлар мөмкин булмаса җавап үзлегенчә кире кайтарыла。Чагыштырмачы `Location` RFC 3986 буенча берләштерелә; `#fragment` кебек фрагмент гына чысылмалар яңагы юлны һәм сорав җисемен саклый; чәйрәчә аралашканда `authorization`, `cookie`, `proxy-authorization` һәм элекке `host` өлешләре бетерелә。Адымнар беткәндә `ReqError::TooManyRedirect` кире кайтара; `with_max_redirect` 0 иткәндә юнәлтеп җибәрүне тәмам итми, турыдан-туры `3xx` җавабын кире кайтара。

## Файл расламы

- `src/client/`: клиент, төзүче, сорау һәм җавап, тәгәй клиент һәм протокол бүлү. Үзәкләр буенча `mod.rs` (клиент төп өлеше һәм протокол бүлү), `builder.rs` (клиент стратегиясе һәм TLS көйләве), `h2_pool.rs` (мультиплекса бәйләнешләр таблицасы һәм буш тазалатуга), `request.rs` (сорау моделе һәм төзүчесе), `response.rs` (җавап башы һәм агымлы җавап бадәне), `conn.rs` (транспорт һәм бәйләнеш ижарасы), `redirect.rs` (юнәлтергә күчү яңарту), `default.rs` (үзәк җирле тәгәй клиент) өлешкә бүленә.
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` һәм кабатлау, вакыт чыгу, тәрәзә кертү。
- `src/auth.rs`: URL парсингы һәм 24 байтлык инлайн authority。
- `src/pool/`: сайт һәм гомуми көйләү белән буш бәйләнешләр пулы һәм кире кайтару кәкреләре, `mod.rs` (стратегия), `inner.rs` (сайт таблицасы һәм LRU җыелмасы), `lease.rs` (пул кулы һәм ижарасы), `reclaim.rs` (кире кайтару кәкреләре) өлешкә бүленә.
- `src/h1/`: HTTP/1.1 баш өлкәсе күренеше, кисемле укыу һәм сорау кодлау, `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` өлешкә бүленә; гомуми синтаксис һәм укыу тәрәзәсе `hio_http1` дән алына, `scan.rs` бары тик HTTP/1.1 махсус юнләштерелгән юнлек җилеп чыгара.
- `src/h2/`: HTTP/2 клиент мультиплекса, ике яклы агым көйләве, агым халәт машинасы һәм бәйләнеш керү урыны, `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` өлешкә бүленә; җыелма кодлау/декодлау һәм даими зурлыклар `hio_h2::frame` дән алына.
- `src/error.rs`: бердәм `ReqError`, бәйлелек хаталары ачык тапшырыла。
- `tests/client.rs`: HTTP/1.1, HTTP/2, файл йөкләү, юнәлтеп җибәрү, JSON, middleware, тәкъдим ителгән клиент һәм TLS баштан-ахырга тестлар。
- `tests/read_timeout.rs`: укыу буш вакыт чыгу, әкрен агым яңарту, зур бадән кисеп чыгару, юнәлтергә күчү ирешү һәм HTTP/2 мультиплекса җирле бәйләнеш чыгару очраклары.
- `tests/h1.rs`: HTTP/1.1 пакет сканерлау һәм баш өлкәсе ачу очраклары.
- `tests/h2.rs`: HPACK кодлау/декодлавы, кадр халәт машинасы, агым контроль, булдыру һәм уяту регрессия тестлары。
- `tests/pool.rs`: бәйләнеш пулы ижарасы, сайт өстән чик һәм кире кайтару очраклары.
- `tests/miri_mem.rs`: булдыру, ярты пакет кабатлау, йөз агым булдыру, җыю нульдә калу һәм мең бәйләнеш тыгызлыгы аудиты。

## Тестлар

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`нең симуляция өлеше Miriнең Tree Borrows һәм каты чыганак тикшерү астында эшли; чын loopback өлеше Linux һәм macOS-та мең keep-alive бәйләнеш тоташтыра, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` һәм `kb_per_conn` чыгара, ә дескрипторлар санын башлангыч ноктага кайтканын тикшерә。Linux-та `ktls` активланган һәм ядро `tls` модулен йөкләгән булса, `ktls_cnt` 1000 булырга тиеш, `user_tls_size` 0 булырга тиеш; юк иткән кулланучы тавызындагы TLS-ка кайта, һәр бәйләнеш 2 KB-тан аз урын билә。

## Эшкәртү тизлеге бәяләнеше чикле мәгълүматлары

${ ./bench/detail.md }
