# hio_srv

hio의 HTTP 서버는 기본적으로 HTTP/1.1을 제공하며, feature를 통해 HTTP/2와 HTTP/3를 활성화할 수 있습니다.

요청 헤더는 읽기 창 내에서 제자리에서 파싱되며, 라우팅과 미들웨어는 컴파일 시점에 제네릭 타입으로 조합됩니다. 응답은 일괄 버퍼링과 스트리밍 푸시를 지원합니다. 각 연결은 자신을 수락한 코어에 유지되고, 요청 경로에는 `Arc`, 락, `dyn` 객체 또는 박싱 future가 없습니다.

## 핵심 특징

- 제로 카피 요청 헤더 파싱: 필드명과 값은 모두 읽기 창 내의 바이트 스팬이며, `String`으로 복사하지 않습니다. SIMD 스캔, RFC 9110 token 테이블 및 chunked 디코딩은 `hio_http1`에서 가져와서 클라이언트와 동일한 보안 코어를 공유합니다.
- 엄격한 요청 스미싱 방지: `Content-Length`와 `Transfer-Encoding` 동시 존재, 중복 길이, obs-fold, 제어 문자를 거부하며 요청 헤더 크기 및 필드 수를 제한합니다.
- 빈 요청 본문, `Content-Length` 및 `Transfer-Encoding: chunked` 요청 본문을 지원하며, 모두 `LocalBuf`로 통일하여 디코딩합니다.
- `H1Conn`은 요청 본문을 하나의 `LocalBuf`에 읽어들이거나 청크별로 생성할 수 있습니다. `Router` 경로는 분배 전에 요청 본문을 전체로 수집하므로 처리 함수가 받는 내용은 항상 완전한 것입니다.
- 응답은 일괄 버퍼링과 청크 단위 스트리밍 푸시를 지원하며, 스트리밍 전송 핸들은 `ChunkTx`입니다.
- 기본적으로 응답 압축(`zstd` > `br` > `gzip`)이 활성화되며, HTTP/1.1, HTTP/2, HTTP/3가 동일한 결정 로직을 공유하고, 코어당 인코더를 재사용하며, `Vary: Accept-Encoding`을 자동으로 보강하고 강한 `ETag`를 완화하며, 스트리밍 응답을 즉시 플러시합니다.
- 기본적으로 `Content-Encoding`이 지정된 요청 본문을 디코딩하며, 8 MiB 윈도우와 `SrvCfg::max_body_len`의 이중 제한을 적용합니다. 실패 시 각각 `415`, `413` 또는 `400`을 반환합니다.
- `StreamBody::deferred`와 `ChunkTx::write_head`는 응답 헤더의 지연 플러시를 지원하며, 동기식 `ChunkTx::release_head`는 `Drop` 가드에서 사용됩니다. 이 둘로 상위 계층에서 헤더 쓰기 배리어를 구현할 수 있습니다.
- 연결 쓰기 실패 시 채널을 즉시 닫고, `ChunkTx`의 send가 즉시 오류를 반환하며, `ChunkTx::closed`는 쓰기 측의 닫힘 알림을 기다리기 위해 대기 상태로 전환되어 업스트림 작업을 적시에 취소할 수 있습니다.
- `StreamBody::on_done`과 `Response::on_stream_done`으로 스트림 종료 콜백을 등록하며, 스트림이 정상 완료된 경우, 상대방이 중단한 경우, 쓰기 오류가 발생한 경우 최종 상태, 쓴 바이트 수와 `StreamOutcome`을 수신합니다. 다중 등록 시 순서대로 체이닝되어 실행됩니다.
- 서버는 `hio_srv::conn` 로그 대상에 연결 수준 핸드셰이크, 헤더 파싱 타임아웃, 프로토콜 프레임 분할 오류를 기록합니다.
- 제네릭 `Router`는 `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`를 지원합니다.
- 선택적 `tls` feature로 `hio_tls` 기반 서버 측 핸드셰이크를 완료합니다.
- 선택적 `h2` feature로 HTTP/2 서버를 제공합니다: HPACK, 다중화 스트림, 흐름 제어, `PRIORITY` 파싱, `PING`, `RST_STREAM` 및 `GOAWAY`.
- 선택적 `h3` feature로 `hio_quic` 기반 HTTP/3 서버를 제공합니다: RFC 9114 프레임, RFC 9204 QPACK, 동일 포트 TCP 및 UDP 듀얼 스택 리스닝, 그리고 `Alt-Svc` 발견. 이 feature를 비활성화하면 HTTP/3 또는 QUIC 코드가 전혀 컴파일되지 않습니다.
- TLS 연결은 ALPN에 따라 분배됩니다. 평문 연결은 먼저 h2c 연결 프레이프를 탐지하며, HTTP/1.1 요청은 프레이프를 대기하지 않고 바로 HTTP/1.1 파서로 전달할 수 있습니다.
- HTTP/2 스트리밍 응답은 `ChunkTx`와 지연 헤더 배리어를 그대로 적용하고, 흐름 제어 기반 백프레셔를 적용합니다. 상대방이 스트림을 리셋하면 비즈니스 측 처리를 즉시 중단합니다.
- `hio_signal::ShutdownFlag`와 `watch_ctrl_c`가 제공하는 Ctrl+C/SIGTERM 래치를 통해 우아하게 종료하며, 진행 중인 연결이 드레인 윈도우 내에서 종료되도록 대기합니다.

## 사용

아래 예시는 `examples/hello.rs`에 해당합니다.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

이 crate는 명시적 수신 기반의 `Server::on`과 `Server::with_listener`만 제공합니다. 암시적으로 현재 런타임을 가져오는 `bind`와 `with_ctrl_c`는 페사드 [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md)에서 제공하여 프로토콜 패키지가 페사드에 역방향으로 의존하는 것을 방지합니다.

## 인터페이스

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3`의 QUIC 엔드포인트와 QPACK 테이블 파라미터이며, 연결 상한과 타임아웃은 모두 `SrvCfg`에서 가져옵니다.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; `SrvCfg::with_compress`를 통해 설치합니다.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; 라우트 수준 압축 정책 레이어로, 특정 하위 트리의 압축 구성을 덮어쓰거나 사용자 정의 `Codec`으로 구성된 정적 `CodecStack`을 마운트할 수 있습니다.
- `StreamBody`, `ChunkTx` 및 완료 콜백: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; 지연 헤더 전송 전에도 `header`, `set_cookie`, `set_status`를 호출할 수 있으며, 스트림 종료 시 콜백에 `StreamDone`과 `StreamOutcome`을 전달합니다.
- `Layer`와 `Service`: 미들웨어 계약으로, 값을 기준으로 내층 서비스를 래핑합니다.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: 요청 헤더 및 요청 본문 상한, 지속 연결, 단일 읽기 타임아웃, 전체 헤더 총 예산, 배수 윈도우, `with_max_stream_limit` 및 `with_compress`; `with_head_timeout`은 `head_timeout` 전체 헤더 총 예산을 설정하여 TLS 핸드셰이크, 평문 HTTP/2 탐지, 핸드셰이크 후 preface, 그리고 첫 헤더 바이트부터 전체 요청 헤더까지를 각각 제한하며, HTTP/3의 단일 요청 헤더도 동일한 예산 제약을 받습니다. 이미 수립된 연결의 keep-alive 유휴 대기 시간은 여전히 `read_timeout`의 제약만 적용됩니다.
## 파일 구성

- `src/server.rs`: `Server` 바인딩, 리스닝, 우아한 종료 및 프로토콜 분배.
- `src/router.rs`, `src/layer.rs`: 제네릭 라우팅, 메서드 매칭 및 미들웨어 계층.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: 요청 컨텍스트, 요청 본문 및 HTTP 버전 등 공용 타입.
- `src/compress.rs`, `src/compress_layer.rs`: 압축 결정, 인코더 풀 및 라우트 수준 정책 레이어.
- `src/response.rs`, `src/write.rs`: 버퍼링된 응답, `StreamBody`, `ChunkTx` 및 헤더 쓰기 배리어.
- `src/h1/`: HTTP/1.1 연결 및 헤더 뷰. 프레임 구문, 필드 분할 및 청크 디코딩은 `hio_http1`에서 가져오며, `scan.rs`는 서버 측 특화 부분만 유지합니다.
- `src/h2/`: HTTP/2 연결 및 스트림 테이블. `conn/`은 분배, 프레임, 생명 주기, 펌프 및 상태로 분리됩니다.
- `src/h3/`: HTTP/3 헤더 뷰 및 쓰기 코루틴.

## 압축

`compress` 특성은 기본적으로 활성화되어 있습니다. 각 응답은 `Accept-Encoding`에 따라 서버 측 선호도(`zstd`, `br`, `gzip`) 중 하나의 인코딩을 협상합니다. `min_len` 미만의 응답, 이미 인코딩된 응답, 범위 응답, 자체가 압축 형식의 미디어 유형, `no_compress`로 표시된 응답은 평문으로 유지됩니다. 응답이 콘텐츠 협상 대상에 포함되는 한(비활성화되지 않았고, 선호도 표가 비어 있지 않으며, `min_len`에 도달했고, 상태와 미디어 유형이 인코딩 가능), 요청이 해당 인코딩을 명시했거나 서버가 지원하는 인코딩에 매칭되는지와 무관하게 `Vary: Accept-Encoding`을 포함합니다. `min_len` 미만, 인코딩 불가능한 미디어 유형, `no_compress`, `disabled()`인 경우 해당 필드를 쓰지 않습니다. 실제 압축 수행 시 강한 `ETag`는 완화됩니다.

`CompressLayer`는 특정 하위 트리의 정책만 변경합니다. `CompressCfg::disabled()`는 압축을 비활성화하고 `Vary: Accept-Encoding`을 더 이상 보내지 않으며, `min_len`, `pref_li`, 인코딩 매개변수가 서버 측 구성을 덮어씁니다. `with_stack`은 사용자 정의 `CodecStack`을 마운트하여 해당 레이어가 대응 인코딩을 협상하고 자체적으로 버퍼 및 스트리밍 응답을 인코딩하며, 동시에 강한 `ETag`를 완화하고 응답에 표시합니다. 쓰기 파이프라인에서 기존 인코딩을 발견하면 건너뛰어 2차 압축을 방지합니다. 클라이언트가 해당 인코딩을 받아들이지 않아 평문으로 유지하는 경우에도 여전히 `Vary: Accept-Encoding`을 기록합니다. 지연 헤더는 방출 전까지 상태와 헤더를 수정할 수 있으므로, 사용자 정의 인코더는 이를 그대로 통과시킵니다: `Content-Encoding`을 쓰지 않고, `Vary`를 쓰지 않으며, `ETag`를 완화하지 않습니다.

버퍼링 응답은 전체 블록으로 압축하며, 압축 후 크기가 더 작지 않으면 원문으로 되돌립니다. 스트리밍 응답은 각 블록 수신 시 채널을 배수하고 인코더를 플러시하여 즉시 쓰므로, 작은 분할 블록은 내부 블록 버퍼가 채워질 때까지 대기할 필요가 없습니다. 지연 헤더 스트림은 송신 측이 모두 닫힌 경우 전체 블록으로 병합되어 정확한 `Content-Length`를 기록합니다.

`Content-Encoding`이 지정된 요청 본문은 `Ctx::body()` 진입 전에 디코딩됩니다. 최대 2개 레이어까지 허용되며, 역순으로 디코딩합니다. 선언된 윈도우 크기는 8 MiB를 초과할 수 없고, 디코딩 출력은 `SrvCfg::max_body_len`을 초과할 수 없습니다. 알 수 없거나 중첩이 과도한 인코딩은 `415`를, 제한을 초과하여 팽창한 경우 `413`을, 손상된 프레임은 `400`을 반환합니다. HTTP/1.1에서는 오류 발생 후 연결을 닫고, HTTP/2와 HTTP/3에서는 현재 스트림만 리셋합니다.

## TLS

`tls` 기능을 활성화하면 `hio_tls::TlsAcceptor`를 `Server::with_tls`에 전달합니다. 활성화하지 않으면 TLS 종속성을 도입하지 않습니다.

## HTTP/2

`h2` 기능을 활성화합니다. 기본 빌드에는 여전히 HTTP/1.1만 포함되며, 활성화하지 않으면 종속성이 추가되지 않습니다.

TLS 연결은 ALPN에 따라 분배됩니다. `h2`로 협상하면 HTTP/2 연결로 진입하고, `http/1.1`로 협상하거나 프로토콜을 협상하지 않으면 HTTP/1.1로 진입하며, 기타 프로토콜은 즉시 닫힙니다. 서버는 내장 상수를 통해 지원되는 프로토콜 목록을 선언합니다.

```rust
// rustls 서버 구성에 이 서비스가 지원하는 ALPN 프로토콜을 나열합니다.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

평문 연결은 HTTP/2 연결 프롤로그를 탐지하여 바이트 단위로 비교하고 첫 번째 불일치 지점에서 중단합니다. 따라서 짧은 HTTP/1.1 요청은 후속 바이트를 기다리지 않고 HTTP/1.1 파서로 바로 전달됩니다. 탐지 중에 읽은 바이트는 해당 파서에 그대로 재생됩니다.

처리 함수는 HTTP/2 요청에서 `Version::Http2`를 읽으면 동일한 `Ctx`, `Router`, `Response`, `StreamBody`, `ChunkTx` 세트를 계속 사용합니다. 버퍼링된 응답은 하나의 `HEADERS` 프레임과 흐름 제약을 받는 `DATA` 프레임으로 인코딩됩니다. 스트리밍 응답은 헤더 전송 전에 지연 헤더 배리어를 준수한 후, 상대방의 프레임 크기 및 연결·스트림 두 단계의 송신 윈도우에 따라 각 데이터 블록을 분할합니다. 상대방이 `RST_STREAM`을 보내면 해당 스트림을 즉시 중단하며, 비즈니스 측의 다음 `ChunkTx::send`는 `StreamClosed`를 반환합니다. `SrvCfg::with_max_stream_limit`는 외부에 공개되는 동시 스트림 상한을 설정합니다.

종료 시 연결은 첫 번째 거부 스트림 번호를 포함한 `GOAWAY`를 보내 새 스트림을 거부하고 이미 수락된 스트림이 완료되기를 기다립니다. 스트림 테이블이 비워지거나 윈도우 배어타임이 만료된 후 연결을 닫습니다.

## HTTP/3

`h3` 기능을 활성화하면 QUIC 전송 및 HTTP/3 프로토콜 스택에 연결할 수 있습니다. 활성화하지 않으면 빌드에 HTTP/3 또는 QUIC 코드가 포함되지 않습니다.

`Server::serve_h3`는 TCP 리스너와 동일한 주소에 UDP 소켓을 바인딩하고 두 전송 방식을 동시에 구동합니다. HTTP/1.1 및 HTTP/2 연결은 TCP를 사용하고, QUIC 연결은 UDP를 사용하며 HTTP/3 요청 스트림으로 변환됩니다. 두 전송 방식은 동일한 `Router`, 동일한 종료 스위치, 그리고 동일한 `Ctx`, `Response`, `StreamBody`, `ChunkTx` 세트를 공유합니다. 처리 함수가 `Version::Http3`를 읽으면 나머지 동작은 HTTP/1.1, HTTP/2와 완전히 일치합니다. 지연 응답 헤더와 스트리밍 응답 본문은 동일한 헤더 쓰기 배리어 및 취소 시맨틱을 유지합니다.

어느 한쪽 루프가 종료되면 `serve_h3`는 나머지 전송을 중단하고 종료를 유발한 오류를 반환합니다. 정상적인 종료 및 QUIC 배어타임 완료 시 `Ok`를 반환합니다.

QUIC의 TLS 구성에는 반드시 `hio_h3::ALPN_H3`가 포함되어야 합니다. 클라이언트는 `Alt-Svc`를 통해 엔드포인트를 알게 된 후 UDP로 동일한 포트에 연결합니다.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc`와 `Response::with_alt_svc`는 HTTP/1.1, HTTP/2, HTTP/3 응답에 `Alt-Svc: h3=":PORT"; ma=86400`을 추가합니다. 응답에 이미 `alt-svc` 필드가 있는 경우 기존 값을 유지하며, 포트가 0이면 무시합니다. 리버스 프록시가 QUIC를 종료하는 경우 프록시 자신의 포트를 전달하면 됩니다.

클라이언트가 응답 스트림에 `STOP_SENDING`을 보내면 HTTP/3 쓰기 코루틴이 즉시 깨어납니다. 쓰기 코루틴은 응답 본문 수신 측을 폐기하며, 비즈니스 측의 다음 `ChunkTx::send`는 즉시 `StreamClosed`를 반환하므로 스트리밍 RPC 생성기는 영원히 완료되지 않을 요청을 기다릴 필요가 없습니다.

핫 리부트 중 QUIC 엔드포인트는 서버가 발급한 DCID에 세대와 코어 번호를 포함합니다. eBPF `SK_REUSEPORT` 프로그램은 이전 세대의 짧은 헤더 패킷을 해당 키를 보유한 소켓으로 다시 보내고, 새로운 Initial 패킷은 현재 세대를 따릅니다. 종료 스위치가 트리거되면 기존 엔드포인트는 첫 번째 거부 스트림 번호로 `GOAWAY`를 보내 새 요청을 거부하고, 이미 수락된 모든 스트림을 계속 서비스한 후 엔드포인트가 비워지면 종료됩니다.
