# hio_req

ໂຄລາຍແອນ HTTP ສະເພາະເທຣດຂອງ hio.

ໂມງນຳ URL, connection pool, HTTP/1.1 message, HTTP/2 multiplexing, HPACK, DNS, TLS ແລະ JSON ໃສ່ໂຄງສ້າງດຽວກັນ, ແຕ່ແຕ່ລະສ່ວນເປັນເອກະລາກກັນ: ແຕ່ລະ connection ມີສ່ວນຊັບຂອງ core ເດັດດ່າວ, ສະຖານະການດູແລໂດຍ `Rc`, `RefCell`, `Cell`, ຖ່າງເຮັດວຽກໂຮງບໍ່ມີ lock ແລະ atomic operation.

ແຜ່ນເທິງສາມາດຂຽນ `get`, `post` ແລະ `.await` ດຽວກັບ client ປົກກະຕິ, ຖ່າງລຸ່ມຍັງຄຸນຈຸ້ນ single-core connection pool ແລະ multiplexing connection; middleware ນຳ Rust 2024 ເຂົ້າໃຊ້ `AsyncFn` ອັດຕາມຮ່ວມກັນ, ວົງເທັບທັງໝົດມີ monomorphization ໃນ compile time, ບໍ່ສ້າງ `Box<dyn ...>`.

## ການປະເມີນປະສິດທິພາບ

${ ./bench.md }

## ຄຸນສົມບັດຫຼັກ

- ລະດັບ core ເດັດດ່າວ ແລະ ບໍ່ມີ lock: connection pool, stream table, flow window ມີໂຄງສ້າງຕາມ thread ownership, ບໍ່ໂພກສ່ວນຊັບຂ້າມ core.
- ການຄຸນຈຸ້ນ connection: HTTP/1.1 idle connection ຮັບຊົມຕາມ site, ນຳ `keep-alive` response drain ຄົບແລ້ວສະແດງກັບ pool ຢ່າງອັດຕະໂນມັດ; HTTP/2 connection ພັກຊົນຕາມ site ແລະ ຄຸນຈຸ້ນ.
- ການຕົກລົງ protocol ຢ່າງອັດຕະໂນມັດ: TLS ສະໜາງ `h2` ແລະ `http/1.1` ຕາມ `AlpnPolicy`, ນຳ handshake ແລ້ວ ວັນໄວ້ຕາມ `alpn_protocol` ອັດຕາ multiplexing ຫຼື message connection; plaintext ສາມາດໃຊ້ HTTP/2 prior knowledge ໂດຍກົງ.
- ການ upload zero-copy: `.body_file(file, offset, len)` ໃຊ້ `send_file` ໃນ plaintext ຫຼື kernel offload connection; ໃນ user-space TLS ອັດຕາ encrypt read/write ຢ່າງອັດຕະໂນມັດ, ບໍ່ເລີກ record protection.
- ການ receive zero-copy: HTTP/2 `chunk_managed` ສະແດງກັບ pooled frame block ໂດຍກົງ; HTTP/1.1 ຈາກ connection read window ສຳເນັດ copy ແລ້ວ ສະແດງກັບ window ໂດຍໄວ.
- Monomorphized middleware: `AsyncFn`, `Next`, `pipe` ແລະ `Middleware` ສ້າງ zero-boxing pipeline, retry, timeout ແລະ authentication header ທັງໝົດມີ inline ໃນ compile time.
- ການປ້ອງກັນ message ທີ່ໜຶ່້ນ: conflict `Content-Length`, `Transfer-Encoding` ແລະ `Content-Length` ອັດຕາມຢູ່ຮ່ວມກັນ, obs-fold ແລະ ຄວາມສ່ຽງຂອງ request smuggling ທັງໝົດຈະຖືກປະຕິເສດ.
- JSON ທີ່ສາມາດເລືອກ: ຕັ້ງ `sonic-rs` ອາດໃຊ້ໄດ້ເມື່ອ active `json` feature, default build ບໍ່ມີ JSON dependency.
- ການຕົກລົງເນື້ອຫາໂດຍອັດຕະໂນມັດ ແລະ ການແກ້ໄຂການບີບອັດແບບສະຕຣີມ: ເມື່ອຝ່າຍສັ່ງຮ້ອງບໍ່ໄດ້ລະບຸ `accept-encoding` ຢ່າງຊັດເຈນ ແລະ ບໍ່ໄດ້ໃຊ້ `Range`/`HEAD`, ຈະສົ່ງ `zstd, br, gzip` ໂດຍອັດຕະໂນມັດ, ເນື້ອໃນຂອງການຕອບກັບຈະຖືກແກ້ໄຂແບບເພີ່ມຂຶ້ນໃນ `chunk_managed`, `into_buf` ແລະ `json`; `auto_decompress(false)` ຈະຮັກສາບາຍທຽວທີ່ຖືກບີບອັດຕົ້ນສະບັບ, ການແກ້ໄຂບໍ່ສຳເລັດຈະເຮັດໃຫ້ການເຊື່ອມຕໍ່ຮົ່ວ ແລະ ບໍ່ຖືກສົ່ງກັບຄືນສູ່ກອງ. ຕົວເລືອກ `compress` ເປີດໄວ້ໂດຍຄ່າເລີ່ມຕົ້ນ.

## ການໃຊ້ງານ ແລະ ເອກະສານອິນເຕີເຟດ

ຕົວຢ່າງລຸ່ມນີ້ມີສ່ວນຢ່າງກັບ `examples/req_basic.rs`, ຕັ້ງ keep-alive server ໃນ deterministic mock backend, ຮັບຜົນສະແດງ retry middleware, authentication header middleware, thread-local `get`/`post` ແລະ `into_buf` ຕາມລຳດັບ.

```rust
//! ເຮັດວຽກ HTTP/1.1 demo ໃນ deterministic mock backend.
//!
//! ພາບບັດຈະ start keep-alive server ໃນ process ກ່ອນ, ຕັ້ງໃຈ truncate response ທຳອິດ ເພື່ອໃຫ້ retry middleware ມີວຽກ,
//! ຈາກນັ້ນ ແຍກເສີ່ງ request ຜ່ານ typed client ແລະ thread-local convenience function.
//! ທັງໝົດບໍ່ແຕະ real socket, ດ້ວຍເຫດນີ້ສາມາດ run ຄົບໃນ platform ທຸກຢ່າງ.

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

/// ເທດບຸນສູງສຸດຂອງ server demo ເຮັດວຽກ read ໃນຮູບດາວໜຶ່ງ.
const READ_CHUNK: usize = 4096;

/// Response body ທີ່ server ສະແດງກັບຫຼັງຈາກ connection ສຳເລັດ.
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

    // Request ທຳອິດ ກໍ່ຕົກໃສ່ response ທີ່ truncated, retry middleware ເປີດ connection ອີກທາງ ແລ້ວສຳເລັດ.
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

    // Header middleware ເພີ່ມ field ໃສ່ request ປົກກະຕິ.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // Convenience path ໃຊ້ thread-local default client.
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

    // Middleware constructor ຄື value ປົກກະຕິ; ເຫຼັງນີ້ພຽງ demo build header helper value ໂດຍບໍ່ hold client.
    let _mid = header_mid("x-example", "value");
  });
}

/// ສືບຕໍ່ read ເພີ່ມໄປຂຽນໃສ່ `buf`, ສິ້ນສຸດ input ສະແດງກັບ `false`.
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

/// Read request header ແລະ ສະແດງກັບ length.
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

/// Serve keep-alive request; truncate response ທຳອິດໂດຍໃຈຕັ້ງ.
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

## ການຄວບຄຸມຄຸນສົມບັດ

ບໍ່ active optional dependency ດ້ວຍ default.

- `json`: active `sonic-rs` encode/decode, ເພີ່ມ `.json_body()`, `Response::json()` ແລະ `DefaultResponse::json()`.
- `tls`: ເປີດໃຊ້ `hio_tls`, `rustls` ແລະ `webpki-roots`, ເພີ່ມການສະໜັບສະໜູນ HTTPS, ເຊີດໂຖໂຊດ Mozilla ໃນຕົວ, ການເຈລະຈາ ALPN, `ClientBuilder::with_tls_cfg` ແລະ `with_root_cert`.

kTLS ບໍ່ມີຄຸນສົມບັດ `hio_req` ທີ່ແຍກຕ່າງຫາກ: ມັນຖືກກຳນົດໂດຍ `hio_tls/ktls` ໃນແຜນທີ່ການຂຶ້ນກັບ. `Client::ktls_conn_cnt()` ແລະ `user_tls_size()` ລາຍງານສະຖານະການປົດໂຫຼດຂອງການເຊື່ອມຕໍ່ທີ່ບໍ່ໄດ້ໃຊ້ງານ.

ໃນ `Cargo.toml` dependencies ສາມາດ active ຕາມຄວາມຕ້ອງການ, ຕົວຢ່າງ active JSON ແລະ TLS ຮ່ວມກັນ: `features = ["json", "tls"]`.

## Client

`ClientBuilder::new(driver)` ຮັບ driver ເກົ່າ, ສ້າງແລ້ວຖືໄດ້ `Client` ທີ່ສາມາດ clone. Clone ມີ reference count ເພີ່ມ 1 ຄັ້ງ, ທັງໝົດ handle ພ້ອມ connection pool, parser ແລະ TLS ຕັ້ງຄວາມ.

ໂມງຂອງ `Client<D, C = SystemClock>` ແລະ `ClientBuilder<D, C = SystemClock>` ເປັນພາລາມິເຕີເຢນເວີກ, ໂດຍປົກກະຕິຈະໃຊ້ໂມງຂອງລະບົບ.

ຕັ້ງຄວາມໃຊ້ຈຳນວນຫຼາຍ:

- `with_timeout(Duration)`: deadline ສຳລັບ request ທັງໝົດ, `.timeout()` ສາມາດ override ຕາມ request.
- `with_read_timeout(Duration)`: ເວລາໝົດໄວ້ເມື່ອບໍ່ມີການອ່ານໃນແຕ່ລະຄັ້ງ, ຄ່າເລີ່ມຕົ້ນແມ່ນ `None`; ທັບຊ້ອນການຈັບມື TLS, ຫົວຂໍ້ການຕອບ ແລະ ການຮັບຊ່ອງຂໍ້ມູນຂອງບໍດີ, ຈະຣີເຊັດຄ່າໂດຍອັດຕະໂນມັດທຸກຄັ້ງທີ່ໄດ້ຮັບຂໍ້ມູນ, ການເຊື່ອມຕໍ່ HTTP/2 ທີ່ງຽບສະຫງົບ ຈະຖືກປິດ ແລະ ກຳຈັດອອກໂດຍອັດຕະໂນມັດ, `.read_timeout()` ສາມາດທັບຊ້ອນໄດ້ຕາມແຕ່ລະຄຳຮ້ອງຂໍ.
- `with_pool_cfg(PoolCfg)`: idle connection limit ຕາມ site ແລະ global, idle lifetime.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto` ຫຼື `H2PriorKnowledge`.
- `with_max_redirect(u32)`: default 5; ໃນຄ່າ 0 ບໍ່ follow redirect.
- `with_resolver(Resolver)`: ແທນທີ່ຕົວແກ້ DNS ເລີ່ມຕົ້ນ (ໂດຍປົກກະຕິຈະໂຫຼດການຕັ້ງຄ່າ DNS ຂອງລະບົບຜ່ານ `load_system_cfg`).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: ແທນທີ່ໂມງທີ່ໃຊ້ສຳລັບແທັມສະໄຕມ์ຄວາມງຽບ, ແລະ ປ່ຽນພາລາມິເຕີໂມງຂອງຕົວສ້າງເປັນ `C2`; ໃນການທົດສອບທີ່ກຳນົດໄວ້ ຈະສົ່ງໂມງຈຳລອງເຂົ້າໄປ.
- `with_tls_cfg(ClientConfig)`: ໃຊ້ການຕັ້ງຄ່າ rustls ເຕັມຮູບແບບທີ່ຜູ້ເອີ້ນສ້າງຂຶ້ນ (ແທນທີ່ເຊີດໂຖໂຊດໃນຕົວ); ໃນຂະນະສ້າງ ຍັງຈະທັບຊ້ອນ `alpn_protocols` ແລະ ເປີດໃຊ້ການສະກັດກุญแจຂໍ້ມູນ.
- `with_root_cert(der)`: ເພີ່ມຈຸດເລີ່ມຕົ້ນທີ່ໄວ້ວາງໃຈແບບ DER ໜຶ່ງຈຸດເຂົ້າເທິງເຊີດໂຖໂຊດ Mozilla ໃນຕົວ (`webpki-roots`).

ໂດຍປົກກະຕິຈະເປີດໃຊ້ເຊີດໂຖໂຊດ Mozilla ໃນຕົວ (`webpki-roots`), ສາມາດຂໍສະຖານທີ່ HTTPS ທົ່ວໄປໄດ້ໂດຍບໍ່ຈຳເປັນຕ້ອງຕັ້ງຄ່າເພີ່ມເຕີມ; ຖ້າຕ້ອງການໃຊ້ເຊີດທີ່ເຊັນເອງ ຫຼື CA ສ່ວນຕົວ, ສາມາດເອີ້ນ `.with_root_cert(der)` ເພື່ອເພີ່ມຈຸດເລີ່ມຕົ້ນທີ່ໄວ້ວາງໃຈ, ຫຼື ໃຊ້ `.with_tls_cfg(cfg)` ເພື່ອກຳນົດຄ່າດ້ວຍຕົນເອງທັງໝົດ.

```rust
// ໃຊ້ເຊີດໂຖໂຊດໃນຕົວໂດຍກົງເພື່ອເຂົ້າເຖິງ HTTPS ຂອງອິນເຕີເນັດ; ສຳລັບ CA ສ່ວນຕົວ ສາມາດເອີ້ນ .with_root_cert(der) ເພື່ອເພີ່ມຈຸດເລີ່ມຕົ້ນທີ່ໄວ້ວາງໃຈ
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

`Client` ເຮັດໃຫ້ມີ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ແລະ `request(method, url)`. ເມທອດທັງໝົດຂອງ `RequestBuilder<'a, D, C>` ເປັນແບບຕໍ່ເນື່ອງກັນ, URL ແລະ ໄຟລດຈະໃຊ້ `Cow` ເພື່ອຢືມຂໍ້ມູນຈາກຜູ້ເອີ້ນ:

- `header(name, value)`: ເພີ່ມໄຟລດເຂົ້າໄປ, ຊື່ຈະຖືກປ່ຽນເປັນໂຕພິມນ້ອຍທັງໝົດ; ຊື່ ແລະ ຄ່າສາມາດຢືມຈາກ `&str` ໄດ້, ແລະ ຖ້າມີໄຟລດບໍ່ເກີນ 8 ແຖວ ຈະຖືກເກັບໄວ້ແບບ inline.
- `body_buf(impl IoBuf)`: copy visible prefix ເປັນ in-memory body.
- `body_local(LocalBuf)`: ໂພກສ່ວນ in-memory body ໂດຍກົງ, ບໍ່ copy ອີກ.
- `body_file(file, offset, len)`: ໃຊ້ file range ເປັນ request body.
- `timeout(Duration)`: override ນີ້ request deadline.
- `read_timeout(Duration)`: ທັບຊ້ອນເວລາໝົດໄວ້ເມື່ອບໍ່ມີການອ່ານສຳລັບຄຳຮ້ອງຂໍນີ້.
- `json_body(&T)`: serialize ເປັນ JSON body ແລະ ຕັ້ງ content type.
- `send()`: ເສີ່ງໃນ default pipeline.
- `send_with(mid)`: ໂຫລ່ມ middleware ອີກຊັ້ນໆນອກ `Client::execute`.
- `into_request()`: ຫຍໍ້ວ່າ parse URL ແລະ ສະແດງກັບ `Request`, ເພື່ອ custom service combination.

`Response` ສະໜາງ:

- `status()`: `StatusCode`, ສາມາດອ່ານ `as_u16()` ແລະ `reason()` ໄດ້, ແລະ ໃຊ້ `is_success()` / `is_bodyless()` ເພື່ອກວດສອບປະເພດ.
- `header(name)`: search first field ຕາມ name, case-insensitive.
- `header_li()`: ສົ່ງຄືນຕົວເຊື່ອມຕໍ່ທີ່ບໍ່ມີການຈັດສັນໜ່ວຍຄວາມຈຳ ເຊິ່ງໄລ່ລາຍໄຟລດທັງໝົດຕາມລຳດັບເສັ້ນ.
- `chunk_managed()`: ສະແດງກັບ next `LocalBuf` chunk, end ສະແດງກັບ `None`.
- `into_buf()`: ລວບລວມບໍດີການຕອບທີ່ຍັງເຫຼືອໄວ້ໃນ `LocalBuf` ໜຶ່ງ. ໂດຍປົກກະຕິ ບໍດີການຕອບຂອງໂຄລາຍແອນຈະຖືກຖືໄວ້ເຕັມຮູບແບບແລ້ວ, ດັ່ງນັ້ນ `into_buf()` ຈະສົ່ງຄືນບັບເຟີໂດຍກົງ ໂດຍບໍ່ຫໍ່ຫຸ້ມ `Result`.
- `json::<T>()`: decode ບ່ອນບ້ານ response body ເປັນ JSON.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: ອ່ານ ຫຼື ປັບປ່ຽນເວລາໝົດໄວ້ເມື່ອບໍ່ມີການອ່ານສຳລັບການຮັບບໍດີການຕອບໃນຂັ້ນຕອນຕໍ່ໄປ.

ປະເພດຂອງບໍດີຄຳຮ້ອງຂໍ, ເມທອດ, ລະຫັດສະຖານະ ແລະ ຄູ່ຫົວຂໍ້ແມ່ນ `Body`, `Method`, `StatusCode` ແລະ `HeaderPair` ຕາມລຳດັບ; `Method` ແລະ `StatusCode` ມາຈາກ `hio_http_base::vocab` ແລະ ໃຊ້ຮ່ວມກັນກັບຝັ່ງເຊີບເວີ. ສຳລັບເມທອດຂະຫຍາຍ ໃຊ້ `custom_method(name)` ເພື່ອກວດສອບຕາມກົດເກນ syntax ຂອງ token ຕາມ RFC 9110, ແລະ ຈະສົ່ງຄືນຮູບແບບເມທອດ ແລະ token ດັ້ງເດີມ; `method(name)` ຂອງຕົວສ້າງຈະແທນທີ່ເມທອດໂດຍກົງ.

## Middleware

Middleware ເຊື່ອມຢູ່ເທິງ `AsyncFn`: service ຄື arbitrary `AsyncFn(Request) -> Result<Response>`, middleware ຄື `AsyncFn(Request, Next<&S>) -> Result<Response>`. `pipe` ອັດຕາສອງສ່ວນ, `Middleware` ວຽມກອງຜົນລັບສ້າງເພີ່ມ, ວົງເທັບທັງໝົດບໍ່ມີ dynamic dispatch.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

Middleware ທີ່ຕ້ອງ save config ໃຊ້ `Mid` implement: `run` method ຂອງມັນ ນຳ internal service ເປັນ generic parameter, ດ້ວຍເຫດນີ້ helper function ບໍ່ຕ້ອງ name concrete service type, ຍັງ monomorphized ທັງໝົດ.

- `retry_mid(RetryCfg)`: ລອງສົ່ງຄືນໃໝ່ສະເພາະເມທອດທີ່ປອດໄພຕໍ່ການສົ່ງຊ້ຳ; ໂດຍປົກກະຕິຈະລອງສົ່ງຄືນໃໝ່ສອງຄັ້ງ. `RetryCfg` ສະໜັບສະໜູນ `with_max_retry`, `with_delay` ແລະ `with_backoff`, ແລະ ມີກົດເກນໃນຕົວສຳລັບ `UnexpectedEof`, ການຣີເຊັດການເຊື່ອມຕໍ່, ເສັ້ນທາງທີ່ຂາດ ແລະ ໝົດເວລາ. ຄຳຮ້ອງຂໍທີ່ບໍດີບໍ່ສາມາດສົ່ງຄືນໃໝ່ໄດ້ (ເຊັ່ນ ໄຟລ໌ທີ່ເປີດຄ້າງໄວ້) ຈະບໍ່ຖືກລອງສົ່ງຄືນໃໝ່.
- `timeout_mid(Duration)`: deadline ສຳລັບ single attempt, timeout ສະແດງກັບ `ReqError::Timeout`.
- `header_mid(name, value)`: inject ເມື່ອ field ນີ້ບໍ່ມີ.
- `bearer_auth_mid(token)`: inject `authorization: Bearer <token>`.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with` ນຳ raw `AsyncFn` middleware, `Middleware::with_mid` ນຳ `Mid` constructor, ສອງສ່ວນສາມາດ chain alternate.

## ໂຄລາຍແອນເລີ່ມຕົ້ນສະເພາະເທຣດ

`install_default_client(client)` ໃສ່ concrete client ໃສ່ current thread, `clear_default_client()` ລ້າງ. ຫຼັງຈາກນີ້ສາມາດ call free function ໂດຍກົງ, ບໍ່ຕ້ອງ hold client:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

ຟັງຊັນອິດສະຫຼະລວມເອົາ `get`, `post`, `put`, `delete`, `head`, `patch`, `options` ແລະ `request(method, url)`, ສົ່ງຄືນ `DefaultRequestBuilder`, ແລະ ຫຼັງຈາກສົ່ງແລ້ວຈະໄດ້ `DefaultResponse`. ຊ່ອງເກັບຂໍ້ມູນເລີ່ມຕົ້ນໃຊ້ `thread_local! { LazyCell<RefCell<Option<...>>> }` ເພື່ອເກັບໄວ້, ແລະ ຈະບໍ່ມີການຈັດສັນໜ່ວຍຄວາມຈຳເມື່ອບໍ່ໄດ້ໃຊ້ງານ.

ທາງເພີດເພີ່ມນີ້ຕ້ອງ erase concrete driver type, ດ້ວຍເຫດນີ້ call ທຸກຄັ້ງ box local future; concrete `Client` ແລະ middleware pipeline ທັງໝົດຍັງ zero-boxing. ເມື່ອບໍ່ install client, send ສະແດງກັບ `ReqError::NoDefaultClient`.

## Connection reuse ແລະ protocol negotiation

ການເຊື່ອມຕໍ່ HTTP/1.1 ຈະຖືກເກັບໄວ້ໃນ `ConnPool` ຕາມແຕ່ລະໄຊຕ໌. ເມື່ອບໍດີການຕອບຖືກອ່ານອອກຈົນໝົດ ແລະ `keep-alive` ຍັງໃຊ້ງານໄດ້, ການເຊົາໃຊ້ຈະຖືກສົ່ງຄືນສູ່ພູລດ້ວຍ `mark_reusable`; ຖ້າຫົວຂໍ້ຄຳຮ້ອງຂໍມີ `Connection: close`, ເຖິງແມ່ນວ່າການຕອບຈະລະບຸວ່າເຊື່ອມຕໍ່ຄົງຄົງໄວ້ ກໍຈະບໍ່ຖືກສົ່ງຄືນສູ່ພູລ, ແລະ ການເຊື່ອມຕໍ່ທີ່ຖືກທຳລາຍກ່ອນກຳນົດ, ມີຂໍ້ຜິດພາດດ້ານໂປຣໂຕຄອນ ຫຼື ໝົດເວລາ ຈະຖືກປິດໂດຍກົງ. ໂກກກຳຈັດທີ່ເຮັດວຽກທຸກໆ 1 Hz ເທິງຕົວປະມວນຜົນຈະລ້າງການເຊື່ອມຕໍ່ທີ່ງຽບສະຫງົບ ແລະ ໝົດໄວ້ອອກ, `Client::idle_conn_cnt()`, `idle_site_cnt()` ສາມາດໃຊ້ເບິ່ງສະຖານະຂອງພູລໄດ້; `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` ແລະ `driver` ເປັນຈຸດເຂົ້າເບິ່ງຂໍ້ມູນອື່ນໆ.

ການເຊື່ອມຕໍ່ HTTP/2 ຖືກບັນທຶກໄວ້ຕາມໄຊຕ໌ໃນແມັບດ້ວຍຮີວ໌ດຽວ, ຄຳຮ້ອງຂໍຫຼາຍອັນເທິງການເຊື່ອມຕໍ່ດຽວກັນແຕ່ຄວມຈະຖື `H2Stream` ເອກະລາດ. ຫຼັງຈາກການເຊື່ອມຕໍ່ຮັບ `GOAWAY`, ການສົ່ງຂໍ້ມູນລົ້ມເຫຼວ ຫຼື ຖືກປິດ, ການຊອກຫາຄັ້ງຕໍ່ໄປຈະລຶບມັນອອກ ແລະ ສ້າງໃໝ່ຕາມຈຳເປັນ; ແມັບມີຂີດຈຳກັດສູງສຸດຕາມໄຊຕ໌, ເມື່ອເກີນຈະຄັດການເຊື່ອມຕໍ່ທີ່ບໍ່ສາມາດໃຊ້ງານໄດ້ອອກກ່ອນ. ຈຳນວນສະຕຣີມພ້ອມກັນຖືກນັບຕາມ RFC 9113 §5.1.2 ສຳລັບສະຕຣີມທີ່ທະບຽນຢູ່: ສະຕຣີມທີ່ຝ່າຍທ້ອງຖິ່ນໄດ້ສົ່ງ `END_STREAM` ແລ້ວຍັງຖືກນັບວ່າ half-closed, ກິນແຖບຂອງຝ່າຍກົງກັນຂ້າມຈົນກວ່າທິດທາງການຕອບກັບຈະສິ້ນສຸດ. ການຕອບກັບລະຫວ່າງກາງ `1xx` ຖືກປັດປ່ອນ ແລະ ບໍ່ຖືກນັບເຂົ້າໃນຂີດຈຳກັດພ້ອມກັນ, `1xx` ທີ່ມີ `END_STREAM` ແລະ `1xx` ທີ່ມີຫຼາຍກວ່າ 8 ອັນ ທັງສອງຖືກຣີເຊັດເປັນຂໍ້ຜິດພາດຂອງສະຕຣີມ; `te` ຈະຖືກສົ່ງຕໍ່ກໍຕໍ່ເມື່ອມີຄ່າເປັນ `trailers` ເທົ່ານັ້ນ, ຟີລ້ດອື່ນໆທີ່ກ່ຽວຂ້ອງກັບການເຊື່ອມຕໍ່ບໍ່ຖືກສົ່ງອອກ. `DATA` ທີ່ມາຊ້າເທິງສະຕຣີມທີ່ຖືກປິດແລ້ວຍັງຖືກນັບເຂົ້າໃນໜ້າຕ່າງຂອງການເຊື່ອມຕໍ່, ຂອບເຂດຂອງມັນຖືກຄືນຄືນເປັນກຸ່ມຕາມໜ້າຕ່າງເຄິ່ງໜຶ່ງ ຄືກັບເສັ້ນທາງການຮັບປົກກະຕິ, ບໍ່ເຮັດໃຫ້ `WINDOW_UPDATE` ເພີ່ມຂຶ້ນເທື່ອລະເຟຣມ.

ວັນໄວ້ protocol:

- Plaintext + `H2PriorKnowledge`: direct split `TcpStream`, ເສີ່ງ HTTP/2 prior knowledge.
- Plaintext + ອື່ນໆ policy: ໃຊ້ HTTP/1.1.
- TLS: ຫຼັງຈາກການຈັບມືແລ້ວຈະອ່ານ ALPN; ຫາກຕົກລົງໄດ້ `h2` ຈະແຍກສະຕຣີມ TLS ອອກເພື່ອເຂົ້າສູ່ HTTP/2, `H2PriorKnowledge` ທີ່ບໍ່ໄດ້ຕົກລົງ `h2` ຈະສົ່ງຄືນຂໍ້ຜິດພາດຂອງໂປໂຕຄອນໂດຍກົງ, ຄວາມຄິດອື່ນໆຈະຫຼຸດລົງເປັນ HTTP/1.1.

URL host ຄື IPv4 ຫຼື IPv6 literal ຈາກນັ້ນ direct connect, ບໍ່ issue DNS query; host ອື່ນໆ ຕາມ RFC 8305 Happy Eyeballs v2: parallel query AAAA ແລະ A, sort ຕາມ family interleave, ທຸກ 250 ms ເລີ່ມ connection ຕໍ່ໄປ, ທີ່ສຳເລັດທຳອິດ ຊະນະ ແລະ cancel ອື່ນໆ. ເມື່ອ family ດ້ວຍ fail ຫຼື empty ບໍ່ delay ອື່ນ.

Redirect default ທາງສູງສຸດ 5 hops, ສະໜາງ 301, 302, 303, 307, 308. 303 ແລະ 301/302 non-idempotent requests ຈະ convert ເປັນ `GET` ແລະ discard request body, ຫໍ່ຖອຍ field ທີ່ describe request body; 307/308 ຫ້າງ method ແລະ replayable request body, ບໍ່ replay ໄດ້ ຈາກນັ້ນ return response ດ້ວຍມຸມ. ຖິ່ງ relative `Location` ຕາມ RFC 3986 combine, `#fragment` ດຽວ fragment reference ຫ້າງ current path ແລະ query string, cross-origin redirect ຈະ remove `authorization`, `cookie`, `proxy-authorization` ແລະ ໂຮງ `host` field. ເມື່ອ hops ສຳເລັດ return `ReqError::TooManyRedirect`; ໃນ `with_max_redirect` ໃສ່ 0 ບໍ່ follow, direct return `3xx` response.

## ໂຄງສ້າງໄຟລ໌

- `src/client/`: ລູກຄ້າ, ເຄື່ອງສ້າງ, ຄໍາຮ້ອງຂໍ ແລະ ການຕອບກັບ, ລູກຄ້າເກນ ແລະ ການແບ່ງໂປໂຕຄໍລ. ແບ່ງຕາມໜ້າທີ່ເປັນ `mod.rs` (ສ່ວນຫຼັກລູກຄ້າ ແລະ ການແບ່ງໂປໂຕຄໍລ), `builder.rs` (ນະໂຍບາຍລູກຄ້າ ແລະ ກຳນົດຄ່າ TLS), `h2_pool.rs` (ຕາຕະລາງການເຊື່ອມຕໍ່ multiplex ແລະ ການລ້າງເກມ), `request.rs` (ແບບຈຳລອງຄໍາຮ້ອງຂໍ ແລະ ເຄື່ອງສ້າງ), `response.rs` (ຫົວຂໍ້ການຕອບກັບ ແລະ ສ່ວນເນື້ອຫາແບບສະໄຕຣມ), `conn.rs` (ການສົ່ງ ແລະ ການເຊົ່າການເຊື່ອມຕໍ່), `redirect.rs` (ການສົ່ງຄືນເມື່ອປ່ຽນທາງ), `default.rs` (ລູກຄ້າເກນ thread-local).
- `src/mid.rs`: `AsyncFn` middleware, `Next`, `pipe`, `Middleware` ແລະ retry, timeout, header injection.
- `src/auth.rs`: URL parsing ແລະ 24-byte inline authority.
- `src/pool/`: ຊຸດການເຊື່ອມຕໍ່ເກມ ແລະ ຈຸດຮັບການກັບຄືນ ໂດຍຄວບຄຸມຕາມເວັບໄຊ ແລະ ຈຳນວນທັງໝົດ, ແບ່ງເປັນ `mod.rs` (ນະໂຍບາຍ), `inner.rs` (ຕາຕະລາງເວັບໄຊ ແລະ LRU heap), `lease.rs` (handle ຂອງ pool ແລະ ການເຊົ່າ), `reclaim.rs` (ຈຸດຮັບການກັບຄືນ).
- `src/h1/`: ມຸມມອງຫົວຂໍ້ HTTP/1.1, ການອ່ານແບບ chunked ແລະ ການເຂົ້າລະຫັດຄໍາຮ້ອງຂໍ, ແບ່ງເປັນ `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`; ສາຖານວິເຄາະທົ່ວໄປ ແລະ ໜ້າຕ່າງອ່ານມາຈາກ `hio_http1`, `scan.rs` ສະໜາມພຽງເອກະສານບາງໆທີ່ເຊີດວິເຄາະ HTTP/1.1.
- `src/h2/`: ການ multiplex ລູກຄ້າ HTTP/2, ການຄວບຄຸມສະໄຕຣມສອງທິດ, ເຄື່ອງຈັກສະຖານະສະໄຕຣມ ແລະ ຈຸດເຂົ້າການເຊື່ອມຕໍ່, ແບ່ງເປັນ `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`; ການເຂົ້າ/ອອກລະຫັດເຟຣມ ແລະ ຄ່າຄົງທີ່ມາຈາກ `hio_h2::frame`.
- `src/error.rs`: ຕາບ `ReqError`, dependency error transparent forwarding.
- `tests/client.rs`: HTTP/1.1, HTTP/2, file upload, redirect, JSON, middleware, default client ແລະ TLS end-to-end cases.
- `tests/read_timeout.rs`: ກໍລະນີທົດສອບ: ໝົດເວລາເກມອ່ານ, ລີເຊັດສະໄຕຣມຊ້າ, ຕັດຮູບເທົ່າໃຫຍ່, ສືບທອດ redirect ແລະ ຂັບໄລ່ການເຊື່ອມຕໍ່ zombie ຂອງ HTTP/2 multiplex.
- `tests/h1.rs`: ກໍລະນີທົດສອບການສະແກນຂໍ້ຄວາມ HTTP/1.1 ແລະ ການວິເຄາະຫົວຂໍ້.
- `tests/h2.rs`: HPACK encode/decode, frame state machine, flow control, cancel ແລະ wakeup regression cases.
- `tests/pool.rs`: ກໍລະນີທົດສອບການເຊົ່າ pool, ຂອບເຂດເວັບໄຊ ແລະ ການກັບຄືນ.
- `tests/miri_mem.rs`: cancel, half-packet retry, hundred-stream cancel, recycle zero ແລະ thousand-connection density audit.

## Test

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs` ເຮັດວຽກ simulated part ໃນ Miri Tree Borrows ແລະ strict provenance check; real loopback part ໃນ Linux ແລະ macOS ສ້າງ 1000 keep-alive connections, print `ktls_cnt`, `user_tls_size`, `rss_delta_kb` ແລະ `kb_per_conn`, ແລະ validate descriptor count ກັບ start point. Linux active `ktls` ແລະ kernel ໄດ້ load `tls` module, `ktls_cnt` ຄວນເປັນ 1000, `user_tls_size` ຄວນເປັນ 0; ສ້ອນ ອັດຕາ user-space TLS, per-connection occupancy ໃຫຍ່ກວ່າ 2 KB.

## ລາຍລະອຽດການປະເມີນປະສິດທິພາບ

${ ./bench/detail.md }
