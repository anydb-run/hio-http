# hio_req

hio의 스레드 로컬 HTTP 클라이언트.

URL과 연결 풀, HTTP/1.1 메시지, HTTP/2 멀티플렉싱, HPACK, DNS, TLS, JSON을 같은 계층에 배치하지만 각 구성 요소는 독립적입니다: 각 연결은 하나의 코어에만 속하며, 상태는 `Rc`, `RefCell`, `Cell`로 관리되고, 핫패스에 락과 원자 연산이 없습니다.

상위 계층에서는 일반 클라이언트처럼 `get`, `post`, `.await`를 작성할 수 있고, 하위 계층은 여전히 단일 코어 연결 풀과 멀티플렉싱 연결을 재사용합니다. 미들웨어는 Rust 2024의 `AsyncFn`으로 조합되며, 전체 체인은 컴파일 타임에 단일화되어 `Box<dyn ...>`을 생성하지 않습니다.

## 성능 평가

${ ./bench.md }

## 핵심 특징

- 단일 코어 락 프리: 연결 풀, 스트림 테이블, 트래픽 윈도우 모두 스레드 소유권으로 모델링되어 코어 간에 공유되지 않습니다.
- 연결 재사용: HTTP/1.1 유휴 연결은 사이트별로 회수되며, `keep-alive` 응답이 완전히 배수된 후 자동으로 풀에 반환됩니다. HTTP/2 연결은 사이트별로 상주하며 재사용됩니다.
- 프로토콜 자동 협상: TLS는 `AlpnPolicy`에 따라 `h2`와 `http/1.1`을 제공하며, 핸드셰이크 후 `alpn_protocol`에 따라 멀티플렉싱 또는 메시지 기반 연결을 선택합니다. 평문에서는 HTTP/2 사전 지식을 직접 사용할 수 있습니다.
- 제로 카피 업로드: `.body_file(file, offset, len)`은 평문 또는 커널 오프로딩 연결에서 `send_file`을 사용하며, 사용자 공간 TLS에서는 자동으로 암호화 읽기/쓰기로 되돌아갑니다. 레코드 보호를 결코 우회하지 않습니다.
- 제로 카피 수신: HTTP/2의 `chunk_managed`는 풀링된 프레임 블록을 직접 반환하고, HTTP/1.1은 연결의 읽기 창에서 복사본을 생성한 뒤 즉시 창을 반납합니다.
- 단일화 미들웨어: `AsyncFn`, `Next`, `pipe`, `Middleware`가 제로 박싱 파이프라인을 구성하며, 재시도, 타임아웃, 인증 헤더 모두 컴파일 타임에 인라인됩니다.
- 엄격한 메시지 보호: 충돌하는 `Content-Length`, `Transfer-Encoding`과 `Content-Length` 동시 존재, obs-fold 등 요청 스미싱 위험은 모두 거부됩니다.
- 선택적 JSON: `json` 기능이 활성화되었을 때만 `sonic-rs`를 도입하며, 기본 빌드에는 JSON 의존성이 없습니다.
- 기본 콘텐츠 협상 및 스트리밍 압축 해제: 호출 측에서 `accept-encoding`을 명시적으로 선언하지 않고 `Range`/`HEAD`를 사용하지 않을 경우 자동으로 `zstd, br, gzip`을 전송하며, 응답 본문은 `chunk_managed`, `into_buf` 및 `json`에서 점진적으로 디코딩됩니다. `auto_decompress(false)`는 원시 압축 바이트를 보존하며, 압축 해제 실패 시 연결을 오염시켜 풀로 반환하지 않습니다. `compress` 기능은 기본적으로 활성화되어 있습니다.

## 사용 및 인터페이스

다음 예시는 `examples/req_basic.rs`에 해당하며, 결정론적 시뮬레이션 백엔드에서 키어프리 서버를 시작하고, 재시도 미들웨어, 인증 헤더 미들웨어, 스레드 로컬 `get`/`post`, `into_buf`를 순차적으로 데모합니다.

```rust
//! 결정론적 시뮬레이션 백엔드에서 실행되는 HTTP/1.1 데모입니다.
//!
//! 프로그램은 먼저 프로세스 내에서 키어프리 서버를 시작하고, 재시도 미들웨어가 작동하도록 첫 번째 응답을 의도적으로 잘라냅니다.
//! 이후 타입화된 클라이언트와 스레드 로컬 편의 함수를 각각 통해 요청을 전송합니다.
//! 실제 소켓에 접근하지 않으므로 모든 플랫폼에서 즉시 실행됩니다.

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

/// 데모 서버가 한 번에 읽을 수 있는 최대 바이트 수입니다.
const READ_CHUNK: usize = 4096;

/// 연결이 정상 상태일 때 서버가 반환하는 응답 본문입니다.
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

    // 첫 번째 요청은 잘린 응답을 만나고, 재시도 미들웨어가 새 연결을 열어 성공합니다.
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

    // 헤더 미들웨어가 일반 요청에 필드 하나를 주입합니다.
    let resp = client
      .get(url.clone())
      .send_with(bearer_auth_mid("demo-token"))
      .await
      .expect("header middleware");
    let body = resp.into_buf().await.expect("header body");
    println!("header body: {}", String::from_utf8_lossy(body.as_slice()));

    // 편의 경로에서는 스레드 로컬 기본 클라이언트를 사용합니다.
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

    // 미들웨어 생성자는 단순한 값입니다. 이 줄은 클라이언트를 보유하지 않고도 헤더 보조 값을 구성할 수 있음을 데모합니다.
    let _mid = header_mid("x-example", "value");
  });
}

/// 더 많은 바이트를 읽어서 `buf`에 쓰며, 입력이 끝나면 `false`를 반환합니다.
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

/// 요청 헤더를 하나 읽고 그 길이를 반환합니다.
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

/// 키어프리 요청을 처리합니다. 첫 번째 응답은 의도적으로 잘립니다.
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

## 기능 게이트

기본값으로 선택적 의존성은 활성화되지 않습니다.

- `json`: `sonic-rs` 인코딩/디코딩을 활성화하고, `.json_body()`, `Response::json()`, `DefaultResponse::json()`을 추가합니다.
- `tls`: `hio_tls`, `rustls`, `webpki-roots`를 활성화하여 HTTPS, 내장 Mozilla 루트 인증서, ALPN 협상, `ClientBuilder::with_tls_cfg` 및 `with_root_cert`를 추가합니다.

kTLS에는 독립적인 `hio_req` 기능이 없습니다. 이는 의존성 그래프의 `hio_tls/ktls`에 의해 결정됩니다. `Client::ktls_conn_cnt()`와 `user_tls_size()`는 유휴 연결의 오프로딩 상태를 보고합니다.

`Cargo.toml`의 의존성에서 필요에 따라 활성화합니다. 예: JSON과 TLS를 동시에 활성화: `features = ["json", "tls"]`.

## 클라이언트

`ClientBuilder::new(driver)`는 드라이버를 인수로 받아 빌드 후 클론 가능한 `Client`를 반환합니다. 클론은 참조 계수를 한 번 증가시킬 뿐이며, 모든 핸들은 연결 풀, 파서, TLS 설정을 공유합니다.

`Client<D, C = SystemClock>`와 `ClientBuilder<D, C = SystemClock>`의 클럭은 제네릭 매개변수이며, 기본값은 시스템 클럭을 사용합니다.

자주 사용하는 설정:

- `with_timeout(Duration)`: 전체 요청의 기본 기한이며, `.timeout()`은 요청별로 오버라이드할 수 있습니다.
- `with_read_timeout(Duration)`: 단일 읽기 유휴 시간 초과로 기본값은 `None`입니다. TLS 핸드셰이크, 응답 헤더, 응답 본문 청크 수신에 적용되며, 데이터를 받을 때마다 자동으로 초기화됩니다. HTTP/2 침묵 상태의 죽은 연결은 자동으로 닫히고 제거됩니다. `.read_timeout()`은 요청별로 덮어쓸 수 있습니다.
- `with_pool_cfg(PoolCfg)`: 사이트별 및 전역의 유휴 연결 상한, 유휴 수명입니다.
- `with_alpn(AlpnPolicy)`: `Http1Only`, `Auto`, 또는 `H2PriorKnowledge`입니다.
- `with_max_redirect(u32)`: 기본값 5. 0으로 설정하면 리다이렉트를 따르지 않습니다.
- `with_resolver(Resolver)`: 기본 DNS 리졸버를 교체합니다(기본값은 `load_system_cfg`를 통해 시스템 DNS 구성을 로드합니다).
- `with_clock<C2: Clock + 'static>(Rc<C2>)`: 유휴 시간 스탬프에 사용되는 클럭을 교체하고 빌더의 클럭 매개변수를 `C2`로 변경합니다. 확정 테스트 시 모의 드라이버를 전달합니다.
- `with_tls_cfg(ClientConfig)`: 호출자가 구축한 전체 rustls 구성을 사용하며(내장 루트 인증서를 대체합니다). 빌드 시에는 여전히 `alpn_protocols`를 덮어쓰고 트래픽 키 추출을 활성화합니다.
- `with_root_cert(der)`: 내장 Mozilla 루트 인증서(`webpki-roots`) 위에 DER 신뢰 앵커를 하나 추가합니다.

기본적으로 내장된 Mozilla 루트 인증서(`webpki-roots`)가 활성화되어 있어 일반적인 HTTPS 사이트에 추가 구성 없이 직접 요청할 수 있습니다. 자체 서명 또는 사설 CA가 필요한 경우 `.with_root_cert(der)`를 호출하여 신뢰 앵커를 추가하거나, `.with_tls_cfg(cfg)`를 통해 구성을 완전히 사용자 지정할 수 있습니다.

```rust
// 내장 루트 인증서를 사용하여 공용 HTTPS에 직접 액세스합니다. 사설 CA의 경우 .with_root_cert(der)를 호출하여 신뢰 앵커를 추가할 수 있습니다.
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

`Client`는 `get`, `post`, `put`, `delete`, `head`, `patch`, `options` 및 `request(method, url)`을 제공합니다. `RequestBuilder<'a, D, C>`의 메서드는 모두 체이닝 방식이며, URL과 필드는 `Cow`를 사용하여 호출자의 입력을 참조합니다.

- `header(name, value)`: 필드를 추가하며, 이름은 일괄 소문자로 변환됩니다. 이름과 값은 `&str`을 참조할 수 있고, 필드가 8개 이하일 경우 인라인으로 저장됩니다.
- `body_buf(impl IoBuf)`: 가시적 접두사를 메모리 본문으로 복사합니다.
- `body_local(LocalBuf)`: 메모리 본문을 직접 전달하며 복사를 하지 않습니다.
- `body_file(file, offset, len)`: 파일 구역을 요청 본문으로 사용합니다.
- `timeout(Duration)`: 이번 요청의 기한을 오버라이드합니다.
- `read_timeout(Duration)`: 이번 요청의 읽기 유휴 시간 초과를 덮어씁니다.
- `json_body(&T)`: JSON 본문으로 직렬화하고 콘텐츠 타입을 설정합니다.
- `send()`: 기본 파이프라인으로 전송합니다.
- `send_with(mid)`: `Client::execute` 바깥에 미들웨어를 한 층 더 감쌉니다.
- `into_request()`: URL만 파싱하여 `Request`를 반환하며, 사용자 정의 서비스 구성에 유리합니다.

`Response`에서 노출되는 API:

- `status()`: `StatusCode`이며, `as_u16()`과 `reason()`을 읽을 수 있고, `is_success()` / `is_bodyless()`로 범주를 판단합니다.
- `header(name)`: 이름으로 첫 번째 필드를 찾으며, 대소문자 구분 없이 검색합니다.
- `header_li()`: 라인 순서로 모든 필드를 순회하는 제로 할당 반복자를 반환합니다.
- `chunk_managed()`: 다음 `LocalBuf` 분할을 반환하며, 종료 시 `None`을 반환합니다.
- `into_buf()`: 남은 응답 본문을 하나의 `LocalBuf`로 모읍니다. 기본 클라이언트 응답은 이미 전체 응답 본문을 보유하므로, `into_buf()`는 `Result`로 감싸지 않고 버퍼를 동기적으로 반환합니다.
- `json::<T>()`: 남은 응답 본문을 JSON으로 디코딩합니다.
- `read_timeout()` / `set_read_timeout(Option<Duration>)`: 읽거나 이후 응답 본문 수신 시의 유휴 시간 초동을 동적으로 조정합니다.

요청 본문, 메서드, 상태 코드, 헤더 쌍 유형은 각각 `Body`, `Method`, `StatusCode`, `HeaderPair`입니다. `Method`와 `StatusCode`는 `hio_http_base::vocab`에서 가져오며 서버와 동일한 인스턴스를 공유합니다. 확장 메서드는 `custom_method(name)`을 사용하여 RFC 9110 토큰 구문에 따라 검증하며, 메서드 변형과 원본 토큰을 반환합니다. 빌더의 `method(name)`은 메서드를 직접 대체합니다.

## 미들웨어

미들웨어는 `AsyncFn` 기반입니다: 서비스는 임의의 `AsyncFn(Request) -> Result<Response>`이고, 미들웨어는 `AsyncFn(Request, Next<&S>) -> Result<Response>`입니다. `pipe`가 둘을 조합하고, `Middleware`가 조합 결과를 계속 래핑하여, 전체 체인에 동적 디스패치가 없습니다.

```rust
use hio_req::mid::{Next, pipe};

let service = async |req| client.execute(req).await;
let stack = pipe(service, async |req, next: Next<_>| {
  let resp = next.run(req).await?;
  Ok(resp)
});
let resp = stack(request).await?;
```

설정을 저장해야 하는 미들웨어는 `Mid`로 구현합니다: `run` 메서드는 내부 서비스를 제네릭 인수로 받아, 헬퍼 함수가 구체적인 서비스 타입을 명시할 필요가 없으며, 여전히 완전히 단일화됩니다.

- `retry_mid(RetryCfg)`: 멱등성 메서드만 재시도하며, 기본값은 2회 재시도입니다. `RetryCfg`는 `with_max_retry`, `with_delay`, `with_backoff`를 지원하며, 내장 판단은 `UnexpectedEof`, 연결 재설정, 파이프 끊김, 시간 초과를 커버합니다. 재시도할 수 없는 요청 본문(예: 열린 파일)은 재시도되지 않습니다.
- `timeout_mid(Duration)`: 한 번의 시도 기한이며, 초과 시 `ReqError::Timeout`을 반환합니다.
- `header_mid(name, value)`: 해당 필드가 없으면 주입합니다.
- `bearer_auth_mid(token)`: `authorization: Bearer <token>`을 주입합니다.

```rust
let resp = client
  .get("http://example.com/data")
  .send_with(retry_mid(RetryCfg::new().with_delay(Duration::from_millis(20))))
  .await?;
```

`Middleware::with`는 원시 `AsyncFn` 미들웨어를 연결하고, `Middleware::with_mid`는 `Mid` 생성자를 연결하며, 둘은 상호 체이닝 조합할 수 있습니다.

## 스레드 로컬 기본 클라이언트

`install_default_client(client)`는 구체적인 클라이언트를 현재 스레드에 설치하고, `clear_default_client()`로 제거합니다. 이후에는 클라이언트를 명시적으로 보유하지 않고 자유 함수를 직접 호출할 수 있습니다:

```rust
use hio_req::{get, post, install_default_client};

install_default_client(client);
let body = get("http://127.0.0.1:8080/").send().await?.into_buf();
let resp = post("http://127.0.0.1:8080/echo")
  .body_buf(b"hello".as_slice())
  .send()
  .await?;
```

자유 함수에는 `get`, `post`, `put`, `delete`, `head`, `patch`, `options` 및 `request(method, url)`이 포함되며, `DefaultRequestBuilder`를 반환하고 전송 후 `DefaultResponse`를 얻습니다. 기본 슬롯은 `thread_local! { LazyCell<RefCell<Option<...>>> }`로 저장되며, 사용하지 않을 때는 할당되지 않습니다.

이 편의 경로는 구체적인 드라이버 타입을 제거해야 하므로, 각 호출 시 로컬 퓨처를 박싱합니다. 타입화된 `Client`와 전체 미들웨어 파이프라인은 제로 박싱을 유지합니다. 클라이언트가 설치되지 않은 상태에서 전송하면 `ReqError::NoDefaultClient`를 반환합니다.

## 연결 재사용 및 프로토콜 협상

HTTP/1.1 연결은 사이트별로 `ConnPool`에 저장됩니다. 응답 본문이 완전히 비워지고 `keep-alive`가 유효한 경우, 리스는 `mark_reusable`로 풀에 반환됩니다. 요청 헤더에 `Connection: close`가 포함된 경우, 응답이 지속 연결을 선언하더라도 풀에 반환되지 않으며, 사전 폐기, 프로토콜 오류 또는 타임아웃이 발생한 연결은 즉시 닫힙니다. 실행기에서 1 Hz 회수 훅이 만료된 유휴 연결을 정리하고, `Client::idle_conn_cnt()` 및 `idle_site_cnt()`로 풀 상태를 관찰할 수 있습니다. `h2_conn_cnt`, `buf_live_block_cnt`, `buf_pool` 및 `driver`는 나머지 관측 엔트리입니다.

HTTP/2 연결은 사이트별로 단일 코어 매핑에 저장되며, 동일한 연결상의 여러 요청은 각각 독립적인 `H2Stream`을 보유합니다. 연결이 `GOAWAY`를 받거나 전송에 실패하거나 닫히면 다음 조회 시 해당 연결이 제거되고 필요에 따라 새로 생성됩니다. 매핑에는 사이트 상한이 있으며, 이를 초과할 경우 사용 불가능한 연결부터 먼저 제거합니다. 동시 스트림 수는 RFC 9113 §5.1.2에 따라 등록된 스트림으로 집계합니다. 로컬에서 `END_STREAM`을 보낸 스트림은 여전히 half-closed 상태로 간주되어 응답 측에서도 종료될 때까지 상대방의 할당량을 점유합니다. `1xx` 중간 응답은 버려지며 동시 상한에 포함되지 않고, `END_STREAM`이 포함된 `1xx` 및 8개를 초과하는 `1xx`는 모두 스트림 오류로 재설정됩니다. `te`는 값이 `trailers`일 경우에만 전달되며, 그 외 연결 관련 필드는 온라인으로 올라가지 않습니다. 이미 닫힌 스트림에 늦게 도착한 `DATA`는 여전히 연결 창에 포함되며, 그 할당량은 정상 수신 경로와 동일하게 반쪽 창 단위로 일괄 반환되어 프레임별로 `WINDOW_UPDATE`를 증폭시키지 않습니다.

프로토콜 선택 시:

- 평문 + `H2PriorKnowledge`: `TcpStream`을 직접 분리하고 HTTP/2 사전 지식을 전송합니다.
- 평문 + 기타 정책: HTTP/1.1을 사용합니다.
- TLS: 핸드셰이크 후 ALPN을 읽습니다. `h2`로 협상되면 TLS 스트림을 분할하여 HTTP/2로 진입하며, `H2PriorKnowledge`가 `h2`로 협상되지 않으면 즉시 프로토콜 오류를 반환하고, 기타 정책은 HTTP/1.1로 회귀합니다.

URL 호스트가 IPv4 또는 IPv6 리터럴이면 DNS 조회 없이 직접 연결하고, 기타 호스트는 RFC 8305의 Happy Eyeballs v2에 따라 처리합니다: AAAA와 A를 병렬로 조회하고, 패밀리별로 교차 정렬하며, 250ms 간격으로 다음 연결을 시도합니다. 첫 번째 성공자가 승리하고 나머지 시도를 취소합니다. 한 패밀리의 조회 실패 또는 빈 결과는 다른 패밀리에는 영향을 주지 않습니다.

리다이렉트는 기본 최대 5회까지 지원하며, 301, 302, 303, 307, 308을 지원합니다. 303과 301/302의 비멱등 요청은 `GET`으로 전환되고 요청 본문이 폐기되며, 해당 본문을 설명하는 필드도 삭제됩니다. 307/308은 메서드와 재전송 가능한 요청 본문을 유지하며, 재전송이 불가능하면 응답을 원본으로 반환합니다. 상대 `Location`은 RFC 3986에 따라 병합되며, `#fragment`와 같은 순수 조각 참조는 현재 경로와 쿼리 문자열을 유지합니다. 크로스 오리진 점프 시 `authorization`, `cookie`, `proxy-authorization`, 구 `host` 필드가 삭제됩니다. 점프 횟수를 초과하면 `ReqError::TooManyRedirect`를 반환하고, `with_max_redirect`를 0으로 설정하면 리다이렉트를 따르지 않고 `3xx` 응답을 직접 반환합니다.

## 파일 레이아웃

- `src/client/`: 클라이언트, 빌더, 요청 및 응답, 기본 클라이언트 및 프로토콜 분배. 책임별로 `mod.rs`(클라이언트 코어 및 프로토콜 분배), `builder.rs`(클라이언트 정책 및 TLS 구성), `h2_pool.rs`(다중화 연결 테이블 및 유휴 정리), `request.rs`(요청 모델 및 빌더), `response.rs`(응답 헤더 및 스트리밍 응답 본문), `conn.rs`(전송 및 연결 리스), `redirect.rs`(리다이렉트 재전송), `default.rs`(스레드 로컬 기본 클라이언트)로 분리됩니다.
- `src/mid.rs`: `AsyncFn` 미들웨어, `Next`, `pipe`, `Middleware` 및 재시도, 타임아웃, 헤더 주입.
- `src/auth.rs`: URL 파싱 및 24바이트 인라인 authority.
- `src/pool/`: 사이트별 및 총량으로 제어되는 유휴 연결 풀 및 회수 훅. `mod.rs`(정책), `inner.rs`(사이트 테이블 및 LRU 힙), `lease.rs`(풀 핸들 및 리스), `reclaim.rs`(회수 훅)로 분리됩니다.
- `src/h1/`: HTTP/1.1 헤더 뷰, 청크 읽기 및 요청 인코딩. `scan.rs`, `head.rs`, `conn.rs`, `encode.rs`로 분리됩니다. 공통 문법 및 읽기 창은 `hio_http1`에서 가져오며, `scan.rs`는 HTTP/1.1에 특화된 얇은 래핑만 유지합니다.
- `src/h2/`: HTTP/2 클라이언트 다중화, 양방향 플로우 컨트롤, 스트림 상태 머신 및 연결 엔트리. `head.rs`, `state.rs`, `proto.rs`, `pump.rs`, `conn.rs`, `stream.rs`로 분리됩니다. 프레임 인코딩/디코딩 및 상수는 `hio_h2::frame`에서 가져옵니다.
- `src/error.rs`: 통합 `ReqError`, 의존성 오류 투명 전달.
- `tests/client.rs`: HTTP/1.1, HTTP/2, 파일 업로드, 리다이렉트, JSON, 미들웨어, 기본 클라이언트 및 TLS 엔드투엔드 테스트 케이스.
- `tests/read_timeout.rs`: 읽기 유휴 타임아웃, 느린 스트림 리셋, 대용량 본문 절단, 리다이렉트 상속 및 HTTP/2 다중화 좀비 연결 제거 테스트 케이스.
- `tests/h1.rs`: HTTP/1.1 메시지 스캔 및 헤더 파싱 테스트 케이스.
- `tests/h2.rs`: HPACK 인코딩/디코딩, 프레임 상태 머신, 트래픽 제어, 취소 및 웨이크업 회귀 테스트 케이스.
- `tests/pool.rs`: 연결 풀 리스, 사이트 상한 및 회수 테스트 케이스.
- `tests/miri_mem.rs`: 취소, 반패킷 재시도, 100스트림 취소, 회수 제로화 및 1000 연결 밀도 감사.

## 테스트

```sh
./test.sh
cargo nextest run -p hio_req --all-features
./tool/miriTest.js -p hio_req
```

`tests/miri_mem.rs`의 시뮬레이션 부분은 Miri의 트리 번로와 엄격한 소스 체크 아래 실행됩니다. 실제 루프백 부분은 Linux와 macOS에서 1,000개의 키어프리 연결을 설정하고 `ktls_cnt`, `user_tls_size`, `rss_delta_kb`, `kb_per_conn`을 출력한 후, 디스크립터 수량이 시작점으로 복귀했는지 검증합니다. Linux에서 `ktls`가 활성화되고 커널에 `tls` 모듈이 로드된 경우, `ktls_cnt`는 1000, `user_tls_size`는 0이어야 하며, 그렇지 않으면 사용자 영역 TLS로 회귀하여 연결당 사용량이 2 KB 미만이어야 합니다.

## 성능 평가 상세

${ ./bench/detail.md }
