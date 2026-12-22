# hio_req

hio ના થ્રેડ-લોકલ HTTP ક્લાઇન્ટ.

તે URL અને કનેક્શન પૂલ, HTTP/1.1 મેસેજ, HTTP/2 મલ્ટિપ્લેક્સિંગ, HPACK, DNS, TLS અને JSON એક જ સ્તરે રાખે છે, પરંતુ દરેક ઘટક સ્વતંત્ર છે: દરેક કનેક્શન ફક્ત એક કોરને અનુભૂંધિત છે, સ્થિતિ `Rc`, `RefCell`, `Cell` દ્વારા પ્રબંધિત છે, હોટ પાથમાં કોઈ લોક અથવા એટોમિક ઓપરેશન નથી.

ઉપરના સ્તરો સામાન્ય ક્લાયન્ટની સમાન `get`, `post` અને `.await` લખી શકે છે, નીચેનું સ્તર હજી પણ સિંગલ-કોર કનેક્શન પૂલ અને મલ્ટિપ્લેક્સિંગ કનેક્શન પુનઃવન્ય કરે છે; મિડલવેર Rust 2024 ના `AsyncFn` સંયોજન વાપરે છે, સંપૂર્ણ શૃંખળા કંપાઈલ ટાઈમ પર મોનોમોર્ફાઈઝ થાય છે, `Box<dyn ...>` ઉત્પન્ન થતું નથી.

## પ્રદર્શન મૂલ્યાંકન

${ ./bench.md }

## મુખ્ય મુદ્દા

- સિંગલ-કોર લોક-ફ્રી: કનેક્શન પૂલ, ફ્લો ટેબલ, ટ્રાફિક વિન્ડો બધા થ્રેડ ઓનરશિપ પ્રમાણે મોડેલ કરવામાં આવે છે, કોર વચ્ચે શેર કરવામાં આવતા નથી.
- કનેક્શન પુનઃવન્ય: HTTP/1.1 ઇડલ કનેક્શન સાઇટ પ્રમાણે રિક્લેમ થાય છે, `keep-alive` રિસ્પોન્સ ખાલી થયા પછી આપોઆપ પૂલમાં પાછું ફેરતું; HTTP/2 કનેક્શન સાઇટ પ્રમાણે રેઝિડેન્ટ રહે છે અને પુનઃવન્ય થાય છે.
- પ્રોટોકોલ ઓટો-નિગોશિયેશન: TLS `AlpnPolicy` પ્રમાણે `h2` અને `http/1.1` પ્રદાન કરે છે, હેન્ડશેક પછી `alpn_protocol` મુજબ મલ્ટિપ્લેક્સિંગ અથવા મેસેજ કનેક્શન પસંદ કરે છે; પ્લેન્ટેક્સ્ટ સીધું HTTP/2 પ્રિયર કનોલેજ વાપરી શકે છે.
- શૂન્ય-કોપી અપલોડ: `.body_file(file, offset, len)` પ્લેન્ટેક્સ્ટ અથવા કર્નલ-ઓફલોડેડ કનેક્શન પર `send_file` વાપરે છે; યૂઝર-સ્પેસ TLS પર આપોઆપ એન્ક્રિપ્ટેડ રીડ/રાઇટ પર પાછું ફેરે છે, રેકોર્ડ પ્રોટેક્શન કદી બાયપાસ કરતું નથી.
- શૂન્ય-કોપી રિસિવ: HTTP/2 નું `chunk_managed` સીધું પૂલેડ ફ્રેમ ચક પરત કરે છે; HTTP/1.1 કનેક્શન રીડ વિન્ડોમાંથી એક કોપી કરે છે અને તરત વિન્ડો પાછી અપાવે છે.
- મોનોમોર્ફાઈઝ્ડ મિડલવેર: `AsyncFn`, `Next`, `pipe` અને `Middleware` શૂન્ય-બોક્સિંગ પાઈપલાઇન બનાવે છે, રિટ્રાય, ટાઈમઆઉટ અને ઓથન્ટિકેશન હેડર બધા કંપાઈલ ટાઈમ પર ઇનલાઈન થાય છે.
- સખત મેસેજ પ્રોટેક્શન: વિરોધાભાસી `Content-Length`, `Transfer-Encoding` અને `Content-Length` પરસ્પર હાજરી, obs-fold અને અન્ય રિક્વેસ્ટ સ્મગલિંગ જોખમ બધા અસ્વીકૃત કરવામાં આવે છે.
- વૈકલ્પિક JSON: `sonic-rs` ફક્ત `json` ફીચર સક્રિય હોય ત્યારે જ રજૂ થાય છે, ડિફોલ્ટ બિલ્ડમાં JSON આધાર નથી.
- ડિફોલ્ટ કન્ટેન્ટ નેગોશિયેશન અને સ્ટ્રીમિંગ ડીકમ્પ્રેશન: કોલરે સ્પષ્ટપણે `accept-encoding` જણાવ્યું ન હોય અને `Range`/`HEAD` વાપર્યાં ન હોય ત્યારે સ્વચાલિત રીતે `zstd, br, gzip` મોકલવામાં આવે છે, રિસ્પોન્સ બોડી `chunk_managed`, `into_buf` અને `json` માં ઇન્ક્રિમેન્ટલ રીતે ડીકોડ થાય છે; `auto_decompress(false)` મૂળ કમ્પ્રેસ્ડ બાઇટ્સ જાળવે છે, ડીકમ્પ્રેશન નિષ્ફળ જવાથી કનેક્શન દૂષિત થાય છે અને પૂલમાં પાછું નથી જાય. `compress` ફીચર ડિફોલ્ટપણે ચાલુ છે.

## ઉપયોગ અને ઇન્ટરફેસ

નીચેનું ઉદાહરણ `examples/req_basic.rs` સાથે અનુરૂપ છે, નિશ્ચિત મોક બેકએન્ડ પર કીપ-એલિવ સર્વર શરૂ કરે છે, ક્રમે રિટ્રાય મિડલવેર, ઓથન્ટિકેશન હેડર મિડલવેર, થ્રેડ-લોકલ `get`/`post` અને `into_buf` ની પ્રદર્શિત કરે છે.

```rust
//! નિશ્ચિત મોક બેકએન્ડ પર ચાલતું HTTP/1.1 ડેમો.
//!
//! પ્રોગ્રામ પહેલા પ્રોસેસમાં કીપ-એલિવ સર્વર શરૂ કરે છે, પ્રથમ રિસ્પોન્સ નિદાર્જથી કપી દે છે જેથી રિટ્રાય મિડલવેરને કામ મળે,
//! પછી ટાઈપેડ ક્લાયન્ટ અને થ્રેડ-લોકલ કન્વિનિયન્ટ ફંક્શન દ્વારા અનુક્રમે રિક્વેસ્ટ મોકલે છે.
//! સંપૂર્ણ પ્રક્રિયામાં કોઈ વાસ્તવિક સોકેટનો સંપર્ક થતો નથી, તેથી કોઈપણ પ્લેટફોર્મ પર તરત ચલાવી શકાય છે.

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

/// ડેમો સર્વરનું એક જ વારે વંચાયેલી મહત્તમ બાઈટ સંખ્યા.
const READ_CHUNK: usize = 4096;

/// કનેક્શન સામાન્ય હોયા પછી સર્વર દ્વારા પરત કરવામાં આવતું રિસ્પોન્સ બોડી.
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

    // પ્રથમ રિક્વેસ્ટ કપાયેલા રિસ્પોન્સનો સામનો કરે છે, રિટ્રાય મિડલવેર નવી કનેક્શન ખોલીને સફળ થાય છે.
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

    // હેડર મિડલવેર સામાન્ય રિક્વેસ્ટમાં એક ફીલ્ડ ઇન્જેક્ટ કરે છે.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // કન્વિનિયન્ટ પાથ થ્રેડ-લોકલ ડિફોલ્ટ ક્લાયન્ટ વાપરે છે.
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

    // મિડલવેર કન્સ્ટ્રક્ટર ફક્ત સામાન્ય મૂલ્ય છે; આ લાઈન ફક્ત તે પ્રદર્શિત કરે છે કે ક્લાયન્ટ રાખ્યા વગર પણ હેડર હેલ્પર મૂલ્ય બનાવી શકાય.
    let _mid = header_mid("x-example", "value");
  });
}

/// વધુ બાઈટ વંચીને `buf` માં લખવાનું ચાલુ રાખો, ઇનપુટ પૂરું થાય ત્યારે `false` પરત કરો.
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

/// એક રિક્વેસ્ટ હેડર વંચો અને તેની લંબાઈ પરત કરો.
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

/// કીપ-એલિવ રિક્વેસ્ટનું સેવા આપો; પ્રથમ રિસ્પોન્સ નિદાર્જથી કપાયેલો છે.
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

## સુવિધા-ગેટિંગ

ડિફોલ્ટમાં કોઈ વૈકલ્પિક આધાર સક્રિય નથી.

- `json`: `sonic-rs` કોડેક સક્રિય કરે છે, `.json_body()`, `Response::json()` અને `DefaultResponse::json()` ઉમેરે છે.
- `tls`: `hio_tls`, `rustls` અને `webpki-roots` સક્રિય કરે છે; HTTPS, અંતર્નિહિત Mozilla રૂટ સર્ટિફિકેટ્સ, ALPN નેગોશિએશન, `ClientBuilder::with_tls_cfg` અને `with_root_cert` ઉમેરે છે.

kTLS માટે કોઈ સ્વતંત્ર `hio_req` સુવિધા નથી: તે ડિપેન્ડન્સી ગ્રાફમાં રહેલા `hio_tls/ktls` દ્વારા નક્કી થાય છે. `Client::ktls_conn_cnt()` અને `user_tls_size()` ખાલી કનેક્શનોની અનલોડિંગ સ્થિતિ જણાવે છે.

`Cargo.toml` ના આધારોમાં જરૂર મુજબ ખોલો, ઉદાહરણ તરીકે JSON અને TLS બંને સક્રિય કરવા: `features = ["json", "tls"]`.

## ક્લાયન્ટ

`ClientBuilder::new(driver)` એ ડ્રાઈવર સ્વીકારે છે, બિલ્ડ પછી ક્લોન-યોગ્ય `Client` મળે છે. ક્લોન ફક્ત એક વાર રેફરન્સ કાઉન્ટ વધારે છે, બધા હેન્ડલ કનેક્શન પૂલ, પાર્સર અને TLS કન્ફિગ્યુરેશન શેર કરે છે.

`Client<D, C = SystemClock>` અને `ClientBuilder<D, C = SystemClock>` માટેનો ક્લોક એક જનેરિક પેરામીટર છે અને ડિફૉલ્ટ રીતે સિસ્ટમ ક્લોકનો ઉપયોગ થાય છે.

સામાન્ય કન્ફિગ્યુરેશન:

- `with_timeout(Duration)`: સંપૂર્ણ રિક્વેસ્ટ માટે ડિફોલ્ટ ડેડલાઈન, `.timeout()` રિક્વેસ્ટ પ્રમાણે ઓવરરાઈડ કરી શકે છે.
- `with_read_timeout(Duration)`: એક વાંચન દરમિયાન ખાલી રહેવાની સમયમર્યાદા; ડિફૉલ્ટ `None`. તે TLS હેન્ડશેક, રેસ્પોન્સ હેડર અને રેસ્પોન્સ બોડીના ચંક્સની રિસેપ્શનને આવરી લે છે; દરેક ડેટા મળતાં સમયમર્યાદા સ્વચાલિત રીતે રીસેટ થાય છે, HTTP/2 નિષ્ક્રિય ડેડ-લિંક્સ સ્વચાલિત રીતે બંધ કરીને દૂર થાય છે, અને `.read_timeout()` દ્વારા પ્રત્યેક રિક્વેસ્ટ માટે ઓવરરાઇટ કરી શકાય છે.
- `with_pool_cfg(PoolCfg)`: સાઇટ અને ગ્લોબલ પ્રમાણે ઇડલ કનેક્શન મર્યાદા, ઇડલ સર્વાઈવલ સમય.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` અથવા `H2PriorKnowledge`.
- `with_max_redirect(u32)`: ડિફોલ્ટ 5; 0 નિધારીને રિડાયરેક્ટ અનુસરતું નથી.
- `with_resolver(Resolver)`: ડિફૉલ્ટ DNS રિઝોલ્વરને બદલે છે (ડિફૉલ્ટ રીતે `load_system_cfg` દ્વારા સિસ્ટમની DNS કન્ફિગરેશન લોડ થાય છે).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: ખાલી સમયના ટાઇમસ્ટેમ્પ માટે ઉપયોગમાં લેવાતા ક્લોકને બદલે છે અને બિલ્ડરના ક્લોક પેરામીટરને `C2`માં ફેરવે છે; નિશ્ચિત પરીક્ષણોમાં સિમ્યુલેટેડ ડ્રાઇવર પસંદ કરવા માટે તેનો ઉપયોગ થાય છે.
- `with_tls_cfg(ClientConfig)`: કોલર દ્વારા બનાવાયેલી સંપૂર્ણ rustls કન્ફિગરેશનનો ઉપયોગ કરે છે (અંતર્નિહિત રૂટ સર્ટિફિકેટ્સને બદલે છે); બિલ્ડ સમયે `alpn_protocols` હજુ ઓવરરાઇટ થાય છે અને ટ્રાફિક કી એક્સટ્રેક્શન સક્રિય થાય છે.
- `with_root_cert(der)`: અંતર્નિહિત Mozilla રૂટ સર્ટિફિકેટ્સ (`webpki-roots`) ઉપર એક DER ટ્રસ્ટ એન્કર ઉમેરે છે.

ડિફૉલ્ટ રીતે અંતર્નિહિત Mozilla રૂટ સર્ટિફિકેટ્સ (`webpki-roots`) સક્રિય હોય છે, તેથી સામાન્ય HTTPS સાઇટ્સને સીધી રીતે રિક્વેસ્ટ કરતાં વધારાની કન્ફિગરેશનની જરૂર પડતી નથી; જો સ્વ-સહિત અથવા ખાનગી CAની જરૂર હોય, તો `.with_root_cert(der)` બોલીને ટ્રસ્ટ એન્કર ઉમેરી શકાય છે, અથવા `.with_tls_cfg(cfg)` દ્વારા સંપૂર્ણ કસ્ટમ કન્ફિગરેશન કરી શકાય છે.

```rust
// સીધા અંતર્નિહિત રૂટ સર્ટિફિકેટ્સનો ઉપયોગ કરીને પબ્લિક HTTPS સાઇટ્સને ઍક્સેસ કરો; ખાનગી CA માટે ટ્રસ્ટ એન્કર ઉમેરવા .with_root_cert(der) પણ બોલી શકાય છે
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

`Client` `get`, `post`, `put`, `delete`, `head`, `patch`, `options` અને `request(method, url)` પૂરા પાડે છે. `RequestBuilder<'a, D, C>`ની તમામ મેથડ્સ ચેઇનેબલ છે; URL અને ફિલ્ડ્સ માટે `Cow` દ્વારા કોલરના ઇનપુટને બોરો કરવામાં આવે છે:

- `header(name, value)`: ફિલ્ડ ઉમેરે છે; નામોને એકરૂપ રીતે નાના અક્ષરોમાં ફેરવવામાં આવે છે. નામ અને મૂલ્ય `&str` બોરો કરી શકાય છે, અને 8થી વધુ ન હોય ત્યાં સુધી ફિલ્ડ્સ ઇનલાઇન સંગ્રહિત થાય છે.
- `body_buf(impl IoBuf)`: દૃશ્યમાન પૂર્વવર્તીને મેમરી બોડીમાં કોપી કરે છે.
- `body_local(LocalBuf)`: સીધું મેમરી બોડી સોંપે છે, વધુ કોપી થતું નથી.
- `body_file(file, offset, len)`: ફાઈલ રેન્જને રિક્વેસ્ટ બોડી તરીકે વાપરે છે.
- `timeout(Duration)`: આ રિક્વેસ્ટ માટે ડેડલાઈન ઓવરરાઈડ કરે છે.
- `read_timeout(Duration)`: આ રિક્વેસ્ટની વાંચન-ખાલી સમયમર્યાદા ઓવરરાઇટ કરે છે.
- `json_body(&T)`: JSON બોડીમાં સિરિયલાઈઝ કરે છે અને કન્ટેન્ટ ટાઈપ સેટ કરે છે.
- `send()`: ડિફોલ્ટ પાઈપલાઈન દ્વારા મોકલે છે.
- `send_with(mid)`: `Client::execute` ની બહાર એક વધુ મિડલવેર સ્તર લપેટી દે છે.
- `into_request()`: ફક્ત URL પાર્સ કરે છે અને `Request` પરત કરે છે, કસ્ટમ સર્વિસ સંયોજન માટે સુવિધાજનક છે.

`Response` નીચેના પ્રદાન કરે છે:

- `status()`: `StatusCode`; તે `as_u16()` અને `reason()` દ્વારા વાંચી શકાય છે, અને `is_success()` / `is_bodyless()` દ્વારા તેની શ્રેણી નક્કી કરી શકાય છે.
- `header(name)`: નામ પ્રમાણે પ્રથમ ફીલ્ડ શોધે છે, કેસ-અસંવેદનશીલ.
- `header_li()`: તમામ ફિલ્ડ્સને લાઇન-ક્રમમાં ટ્રાવર્સ કરતો ઝીરો-એલોકેશન ઇટરેટર પાછો આપે છે.
- `chunk_managed()`: આગળનું `LocalBuf` ચક પરત કરે છે, પૂરું થાય ત્યારે `None` પરત કરે છે.
- `into_buf()`: બાકીના રેસ્પોન્સ બોડીને એક `LocalBuf`માં એકત્ર કરે છે. ડિફૉલ્ટ ક્લાઇન્ટના રેસ્પોન્સમાં પહેલેથી જ સંપૂર્ણ બોડી હોય છે, તેથી તેનો `into_buf()` સમકાલીન રીતે બફર પાછો આપે છે અને હવે `Result`માં વાળતો નથી.
- `json::<T>()`: બાકી રહેલા રિસ્પોન્સ બોડીને JSON માં ડિકોડ કરે છે.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: આગામી રેસ્પોન્સ બોડી રિસેપ્શન માટેની ખાલી સમયમર્યાદા વાંચે છે અથવા ગતિશીલ રીતે સમાયોજિત કરે છે.

રિક્વેસ્ટ બોડી, મેથડ અને સ્ટેટસ-કોડના પ્રકારો અનુક્રમે `Body`, `Method`, `StatusCode` અને `HeaderPair` છે. `Method` અને `StatusCode` `hio_http_base::vocab`માંથી આવે છે અને સર્વર સાથે એક જ સેટ શેર કરે છે. કસ્ટમ મેથડ્સ માટે `custom_method(name)`નો ઉપયોગ કરીને RFC 9110ની token સિન્ટેક્સ અનુસાર તપાસ કરવામાં આવે છે; તે મેથડ વેરિએન્ટ અને મૂળ ટોકન પાછા આપે છે. બિલ્ડરની `method(name)` સીધી રીતે મેથડ બદલે છે.

## મિડલવેર

મિડલવેર `AsyncFn` પર આધારિત છે: સર્વિસ કોઈ પણ `AsyncFn(Request) -> Result<Response>` છે, મિડલવેર `AsyncFn(Request, Next<&S>) -> Result<Response>` છે. `pipe` બંનેનું સંયોજન કરે છે, `Middleware` સંયોજન પરિણામને વધુ લપેટી રાખે છે, સંપૂર્ણ શૃંખળામાં કોઈ ડાયનેમિક ડિસ્પેચ નથી.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

સેટિંગ જાળવવા માટે મિડલવેર `Mid` અમલ ઉપયોગ કરે છે: તેનું `run` પદ્ધતી આંતરિક સર્વિસને જેનરિક પરામિત્ત તરીકે લે છે, તેથી હેલ્પર ફંક્શનને ચોક્કસ સર્વિસ ટાઈપનું નામ આપવું પડતું નથી, હજી પણ સંપૂર્ણ મોનોમોર્ફાઈઝ્ડ.

- `retry_mid(RetryCfg)`: માત્ર આઈડેમ્પોટન્ટ મેથડ્સને જ પુનઃપ્રયાસ કરે છે; ડિફૉલ્ટ રીતે બે વાર પુનઃપ્રયાસ થાય છે. `RetryCfg`માં `with_max_retry`, `with_delay` અને `with_backoff`નો સપોર્ટ છે; અંતર્નિહિત તપાસ `UnexpectedEof`, કનેક્શન રીસેટ, તૂટેલી પાઇપ અને ટાઇમઆઉટને આવરી લે છે. જે રિક્વેસ્ટ્સની બોડી ફરીથી મોકલી શકાય તેમ નથી (જેમ કે ખુલ્લી ફાઇલો), તેમને પુનઃપ્રયાસ કરવામાં આવતી નથી.
- `timeout_mid(Duration)`: એક જ પ્રયાસ માટે ડેડલાઈન, ટાઈમઆઉટ પર `ReqError::Timeout` પરત કરે છે.
- `header_mid(name, value)`: ફીલ્ડ ગાયબ હોય ત્યારે ઇન્જેક્ટ કરે છે.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>` ઇન્જેક્ટ કરે છે.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` રો `AsyncFn` મિડલવેર સ્વીકારે છે, `Middleware::with_mid` `Mid` કન્સ્ટ્રક્ટર સ્વીકારે છે, બંને વ્યત્યસ્ત ચેઈન-યોગ્ય છે.

## થ્રેડ-લોકલ ડિફોલ્ટ ક્લાયન્ટ

`install_default_client(client)` ચોક્કસ ક્લાયન્ટને વર્તમાન થ્રેડમાં ઇન્સ્ટોલ કરે છે, `clear_default_client()` તેને સાફ કરે છે. તે પછી, ફ્રી ફંક્શન સ્પષ્ટપણે ક્લાયન્ટ રાખ્યા વગર સીધા કોલ કરી શકાય:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ફ્રી ફંક્શન્સમાં `get`, `post`, `put`, `delete`, `head`, `patch`, `options` અને `request(method, url)` સામેલ છે; તેઓ `DefaultRequestBuilder` પાછા આપે છે અને સંદેશ મોકલ્યા પછી `DefaultResponse` મળે છે. ડિફૉલ્ટ સ્લોટ `thread_local! { LazyCell<RefCell<Option<...>>> }` દ્વારા સંગ્રહિત થાય છે અને ઉપયોગમાં ન હોય ત્યારે કોઈ એલોકેશન થતું નથી.

આ કન્વિનિયન્ટ પાથ ચોક્કસ ડ્રાઈવર ટાઈપ ઇસારા કરવાની જરૂર છે, તેથી દરેક કોલ એક લોકલ ફ્યુચર બોક્સ કરે છે; ટાઈપેડ `Client` અને સંપૂર્ણ મિડલવેર પાઈપલાઈન શૂન્ય-બોક્સિંગ રહે છે. ક્લાયન્ટ ઇન્સ્ટોલ ન હોય ત્યારે મોકલવા પર `ReqError::NoDefaultClient` પરત કરે છે.

## કનેક્શન પુનઃવન્ય અને પ્રોટોકોલ નિગોશિયેશન

HTTP/1.1 કનેક્શનોને સાઇટ અનુસાર `ConnPool`માં મૂકવામાં આવે છે. રેસ્પોન્સ બોડી સંપૂર્ણપણે ખાલી થઈ જાય અને `keep-alive` માન્ય હોય ત્યારે, રેન્ટલને `mark_reusable` દ્વારા પુનઃપ્રયોજન માટે પૂલમાં પાછી મૂકવામાં આવે છે; રિક્વેસ્ટ હેડરમાં `Connection: close` હોય તો રેસ્પોન્સ ડ્યુરેબલ કનેક્શન જાહેર કરે તો પણ કનેક્શન પૂલમાં પાછું નથી મૂકવામાં આવતું, તેને અગાઉથી ફેંકી દેવામાં આવે છે, જ્યારે પ્રોટોકોલ ભૂલો અથવા ટાઇમઆઉટને કારણે બંધ થયેલા કનેક્શનો સીધા બંધ કરવામાં આવે છે. એક્ઝિક્યુટર પરનો 1 Hz રિસાયકલ હુક સમયગાળો પૂરો થયેલા ખાલી કનેક્શનોને સાફ કરે છે; `Client::idle_conn_cnt()` અને `idle_site_cnt()` દ્વારા પૂલની સ્થિતિ જોઈ શકાય છે; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` અને `driver` અન્ય અવલોકન એન્ટ્રીઓ છે.

HTTP/2 કનેક્શન સાઇટ પ્રમાણે સિંગલ-કોર મેપમાં સંગ્રહિત રહે છે, એક જ કનેક્શન પરના અનેક રિક્વેસ્ટ પોતપોતાના સ્વતંત્ર `H2Stream` ધરાવે છે. કનેક્શનને `GOAWAY` મળ્યા પછી, ટ્રાન્સમિશન નિષ્ફળ ગયા પછી અથવા બંધ થયા પછી, આગામી લૂકઅપમાં તે દૂર કરવામાં આવે છે અને જરૂર પ્રમાણે નવું બનાવવામાં આવે છે; મેપમાં સાઇટની મર્યાદા છે, તે પાર થતાં પહેલાં અપ્રયોજ્ય કનેક્શન દૂર કરવામાં આવે છે. સમકાલીન સ્ટ્રીમ્સની સંખ્યા RFC 9113 §5.1.2 પ્રમાણે રજિસ્ટર્ડ સ્ટ્રીમ્સ પરથી ગણાય છે: સ્થાનિક રીતે `END_STREAM` મોકલેલી સ્ટ્રીમ હજુ half-closed ગણાય છે અને રિસ્પોન્સ દિશા પણ પૂર્ણ થાય ત્યાં સુધી સામે પક્ષના ક્વોટામાં સ્થાન રોકે છે. `1xx` મધ્યવર્તી રિસ્પોન્સ ફેંકી દેવાય છે અને સમકાલીન મર્યાદામાં ગણાય નથી; `END_STREAM` ધરાવતા `1xx` અને 8 કરતાં વધુ `1xx` બંનેને સ્ટ્રીમ એરર તરીકે રીસેટ કરવામાં આવે છે; `te` માત્ર તેનું મૂલ્ય `trailers` હોય ત્યારે જ ફોરવર્ડ થાય છે, અન્ય કનેક્શન સંબંધિત ફીલ્ડ્સ ઓનલાઇન થતાં નથી. બંધ થઈ ચૂકેલી સ્ટ્રીમ પર મોડેથી આવતું `DATA` હજુ પણ કનેક્શન વિન્ડોમાં ગણાય છે, તેની ક્વોટા સામાન્ય રિસિપ્શન પાથ જેવી અર્ધ-વિન્ડોમાં બેચમાં પાછી આપવામાં આવે છે અને ફ્રેમ-દર-ફ્રેમ `WINDOW_UPDATE` વધારતી નથી.

પ્રોટોકોલ પસંદ કરતી વખતે:

- પ્લેન્ટેક્સ્ટ સાથે `H2PriorKnowledge`: સીધું `TcpStream` વિભાજિત કરો, HTTP/2 પ્રિયર કનોલેજ મોકલો.
- પ્લેન્ટેક્સ્ટ સાથે અન્ય નિતીઓ: HTTP/1.1 વાપરો.
- TLS: હેન્ડશેક પછી ALPN વાંચાય છે; `h2` પર સહમતિ થાય તો TLS સ્ટ્રીમ વિભાજિત કરી HTTP/2 માં પ્રવેશ કરવામાં આવે છે, `H2PriorKnowledge` પર `h2` માટે સહમતિ ન થાય તો સીધી પ્રોટોકોલ એરર પાછી આપવામાં આવે છે, અન્ય સ્ટ્રેટેજી HTTP/1.1 પર પાછી ફરે છે.

URL હોસ્ટ IPv4 અથવા IPv6 લિટરલ હોય ત્યારે સીધું કનેક્શન કરો, DNS કવૈરી શરૂ ન કરો; અન્ય હોસ્ટ RFC 8305 ના Happy Eyeballs v2 પ્રમાણે છે: AAAA અને A ની સમાંતર કવૈરી, ફેમિલી પ્રમાણે ઇન્ટરલીવ, દર 250 મિલિસેકન્ડે આગલું કનેક્શન શરૂ કરો, પ્રથમ સફળતા જીતે છે અને બાકીના પ્રયાસ રદ કરે છે. એક ફેમિલી કવૈરી નિષ્ફળ અથવા ખાલી હોવાથી બીજી ફેમિલી રોકાતી નથી.

રિડાયરેક્ટ ડિફોલ્ટમાં વધુમાં વધુ 5 હોપ, 301, 302, 303, 307, 308 સપોર્ટ. 303 અને 301/302 ની નોન-ઇડેમ્પોન્ટ રિક્વેસ્ટ `GET` માં રૂપાંતરિત થાય છે અને રિક્વેસ્ટ બોડી નાંખી દેવાય છે, સાથેમાં તે રિક્વેસ્ટ બોડીનું વર્ણન કરતી ફીલ્ડ દૂર કરવામાં આવે છે; 307/308 મેથડ અને રિપ્લે-યોગ્ય રિક્વેસ્ટ બોડી સાચવે છે, રિપ્લે ન થાય તો રિસ્પોન્સ એકમિત્તે પરત કરે છે. રિલેટિવ `Location` RFC 3986 પ્રમાણે મર્જ થાય છે, `#fragment`-ફક્ત રિફરન્સ વર્તમાન પાથ અને કવૈરી સ્ટ્રિંગ સાચવે છે, ક્રોસ-ઓરિજિન રિડાયરેક્ટ `authorization`, `cookie`, `proxy-authorization` અને જૂના `host` ફીલ્ડ દૂર કરે છે. હોપ મર્યાદા પૂરી થાય ત્યારે `ReqError::TooManyRedirect` પરત કરે છે; `with_max_redirect` 0 નિધારીને અનુસરતું નથી, સીધું `3xx` રિસ્પોન્સ પરત કરાય છે.

## ફાઇલોનું વિન્યાસ

- `src/client/`: ક્લાયન્ટ, બિલ્ડર, રિક્વેસ્ટ અને રિસ્પોન્સ, ડિફૉલ્ટ ક્લાયન્ટ અને પ્રોટોકોલ ડિસ્પેચ. કાર્યાનુસાર `mod.rs` (ક્લાયન્ટ કોર અને પ્રોટોકોલ ડિસ્પેચ), `builder.rs` (ક્લાયન્ટ નીતિ અને TLS કન્ફિગરેશન), `h2_pool.rs` (મલ્ટિપ્લેક્સ્ડ કનેક્શન ટેબલ અને નિષ્ક્રિય સફાઈ), `request.rs` (રિક્વેસ્ટ મોડેલ અને બિલ્ડર), `response.rs` (રિસ્પોન્સ હેડર અને સ્ટ્રીમિંગ રિસ્પોન્સ બોડી), `conn.rs` (ટ્રાન્સમિશન અને કનેક્શન લીઝ), `redirect.rs` (રિડાયરેક્ટ રીપ્લે), `default.rs` (થ્રેડ-લોકલ ડિફૉલ્ટ ક્લાયન્ટ) માં વિભાજિત છે.
- `src/mid.rs`: `AsyncFn` મિડલવેર, `Next`, `pipe`, `Middleware` અને રિટ્રાય, ટાઈમઆઉટ, હેડર ઇન્જેક્શન.
- `src/auth.rs`: URL પાર્સિંગ અને 24-બાઈટ ઇનલાઈન ઓથોરિટી.
- `src/pool/`: સાઇટ અને કુલ સંખ્યાના આધારે નિયંત્રિત નિષ્ક્રિય કનેક્શન પૂલ અને રિક્લેમ હૂક, જે `mod.rs` (નીતિ), `inner.rs` (સાઇટ ટેબલ અને LRU હીપ), `lease.rs` (પૂલ હેન્ડલ અને લીઝ), `reclaim.rs` (રિક્લેમ હૂક) માં વિભાજિત છે.
- `src/h1/`: HTTP/1.1 હેડર વ્યૂ, ચંક્ડ રીડિંગ અને રિક્વેસ્ટ એન્કોડિંગ, જે `scan.rs`, `head.rs`, `conn.rs`, `encode.rs` માં વિભાજિત છે; સામાન્ય વ્યાકરણ અને રીડ વિન્ડો `hio_http1` માંથી મળે છે, `scan.rs` માં ફક્ત HTTP/1.1 વિશિષ્ટ લઘુ ઈન્કેપ્સ્યુલેશન જ રાખવામાં આવ્યું છે.
- `src/h2/`: HTTP/2 ક્લાયન્ટ મલ્ટિપ્લેક્સિંગ, ડુપ્લેક્સ ફ્લો કન્ટ્રોલ, સ્ટ્રીમ સ્ટેટ મશીન અને કનેક્શન એન્ટ્રી પોઇન્ટ, જે `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs` માં વિભાજિત છે; ફ્રેમ એન્કોડિંગ/ડિકોડિંગ અને કન્સ્ટન્ટ્સ `hio_h2::frame` માંથી મળે છે.
- `src/error.rs`: એકસ્ટ્રિત `ReqError`, આધાર ભૂલો સ્પષ્ટતાથી આગળ મોકલવામાં આવે છે.
- `tests/client.rs`: HTTP/1.1, HTTP/2, ફાઈલ અપલોડ, રિડાયરેક્ટ, JSON, મિડલવેર, ડિફોલ્ટ ક્લાયન્ટ અને TLS એન્ડ-ટુ-એન્ડ ટેસ્ટ કિસ્સા.
- `tests/read_timeout.rs`: રીડ આઇડલ ટાઇમઆઉટ, ધીમી સ્ટ્રીમ રીસેટ, મોટી બોડી ટ્રંકેશન, રિડાયરેક્ટ ઇન્હેરિટન્સ અને HTTP/2 મલ્ટિપ્લેક્સિંગ ઝોમ્બી કનેક્શન એવિક્શન ટેસ્ટ કેસ.
- `tests/h1.rs`: HTTP/1.1 મેસેજ સ્કેનિંગ અને હેડર પાર્સિંગ ટેસ્ટ કેસ.
- `tests/h2.rs`: HPACK એન્કોડિંગ/ડિકોડિંગ, ફ્રેમ સ્ટેટ મશીન, ફ્લો કંટ્રોલ, કેન્સલ અને વેક રિગ્રેશન ટેસ્ટ કિસ્સા.
- `tests/pool.rs`: કનેક્શન પૂલ લીઝ, સાઇટ મહત્તમ સીમા અને રિક્લેમ ટેસ્ટ કેસ.
- `tests/miri_mem.rs`: કેન્સલ, અર્ધ-પેકેટ રિટ્રાય, સદી-સ્ટ્રીમ કેન્સલ, રિક્લેમ-ટુ-ઝીરો અને હજાર-કનેક્શન ઘનતા ઓડિટ.

## ટેસ્ટિંગ

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` નું મોક ભાગ Miri ના Tree Borrows અને સખત પ્રોવેનન્સ ચેકિંગ હેઠળ ચાલે છે; વાસ્તવિક લૂપબેક ભાગ Linux અને macOS પર હજાર કીપ-એલિવ કનેક્શન સ્થાપિત કરે છે, `ktls_cnt`, `user_tls_size`, `rss_delta_kb` અને `kb_per_conn` પ્રિન્ટ કરે છે, અને ડિસ્ક્રિપ્ટર સંખ્યા શરૂઆતના બિંદુ પર પાછી છે તે ચકાસે છે. Linux પર `ktls` સક્રિય અને કર્નલે `tls` મોડ્યુલ લોડ કર્યું હોય ત્યારે, `ktls_cnt` 1000 હોવું જોઈએ, `user_tls_size` 0 હોવું જોઈએ; નહીંતર યૂઝર-સ્પેસ TLS પર પાછું ફેરે છે, પ્રતિ-કનેક્શન વપરાશ 2 KB નીચે હોય છે.

## પ્રદર્શન મૂલ્યાંકનની વિગતો

${ ./bench/detail.md }
