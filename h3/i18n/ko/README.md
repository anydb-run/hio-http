# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) 전송 계층을 기반으로 구현된 HTTP/3 및 QPACK.

crate는 RFC 9114의 프레임, 제어 흐름 및 양방향 요청 흐름을 구현하며, RFC 9204 QPACK의 정적 테이블과 동일한 연결 내에서 모든 요청이 공유하는 경계가 있는 동적 테이블도 구현합니다. 각 연결은 단 하나의 QUIC 연결만 차지하며, 모든 흐름은 소속된 코어에 머무릅니다. 요청 경로에는 `Arc`, 잠금, `dyn` 객체 또는 박싱된 future가 없습니다.

## 성능 평가

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)의 듀얼 스택 서버를 통해 종단 간 비교를 수행합니다. 로컬에서 실행하며, 터미널에 표시된 수치는 모두 실제 측정값입니다.

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## 핵심 특징

- RFC 9114의 `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` 및 `MAX_PUSH_ID` 프레임을 구현합니다.
- 제어 흐름의 첫 번째 프레임은 반드시 `SETTINGS`이어야 하며, 중복된 핵심 단일 방향 흐름을 거부하고 `GOAWAY`의 흐름 번호에 따라 새 요청을 거부합니다.
- 클라이언트는 `MAX_PUSH_ID`를 절대 선언하지 않으며, `PUSH_PROMISE` 또는 푸시 흐름을 받으면 `H3_ID_ERROR`로 연결을 닫습니다. 서버는 `PUSH_PROMISE`를 받아도 `H3_FRAME_UNEXPECTED`로 거부합니다.
- 알 수 없는 프레임 유형, GREASE 프레임 유형 및 알 수 없는 설정 항목은 안전하게 무시하며, HTTP/2에서 예약된 프레임 번호는 `H3_FRAME_UNEXPECTED`로 거부합니다.
- QPACK 정적 테이블, 접두사 정수, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)를 통해 공유되는 Huffman 문자열, 인코더 및 디코더의 단일 방향 흐름, 동적 테이블 삽입, 복사, 순환 교체, 세그먼트 확인, 흐름 취소 및 삽입 횟수 증가를 지원합니다. Huffman이 아닌 긴 필드 이름과 필드 값은 HEADERS 프레임 버퍼를 직접 참조하여 더 이상 필드별로 복사하지 않습니다.
- 필드 세그먼트에 필요한 삽입 횟수가 아직 도달하지 않았을 경우, 상대방 인코더 흐름을 기다리며 항목이 도착하면 즉시 디코딩하고 이미 선언된 차단 흐름 상한의 제약을 받습니다.
- 인코더는 세그먼트 확인에 따라 수신된 삽입 카운트를 진행하며, 해당 카운트에 동적 테이블 항목 창이 소진되면 더 이상 동적 테이블에 삽입하지 않습니다. Required Insert Count는 상대방에 의해 롤오버 값으로 읽히지 않습니다.
- 서버 및 클라이언트 연결 유형은 요청 헤더, 스트리밍 요청 본문, 트레일러, 스트리밍 응답 및 `GOAWAY`를 제공합니다.
- 서버는 각 요청 흐름에 대해 요청 헤더를 개별적으로 파싱하므로, 느린 헤더가 이후에 수락된 흐름을 차단하지 않습니다.
- 읽지 않은 요청 본문 또는 응답 본문이 폐기될 경우, 상대방에게 `STOP_SENDING`을 보내 흐름 및 연결 흐름 제어 할당량을 해제합니다.
- `read_timeout`은 단일 방향 흐름 핸드셰이크 및 요청 또는 응답 흐름의 단일 읽기만 제한합니다. 이미 설정된 제어 흐름과 QPACK 흐름은 장시간 유휴 상태일 수 있으므로, 이는 연결 유휴 시간 초과가 아닙니다.
- `head_timeout`은 전체 헤더가 처음 읽기 시작(첫 바이트 대기 포함)부터 필드 디코딩 완료까지의 총 시간을 제한하며, QPACK 차단 대기 시간도 포함합니다. 느리거나 차단된 헤더가 헤더 태스크를 장기간 점유하지 않습니다. 본문 읽기는 여전히 `read_timeout`의 제약을 받습니다.
- 응답 작성은 다음 블록을 기다리는 동안 상대방의 `STOP_SENDING`을 동시에 감시하며, 흐름이 취소되면 즉시 프로듀서를 깨워 종료시킵니다.
- 요청 헤더는 RFC 9114에 따라 검증합니다. 헤더 이름은 소문자여야 하고, 필드 값은 SP 또는 HTAB로 시작하거나 끝날 수 없으며, 의사 헤더는 일반 필드 앞에 있어야 하고, 의사 헤더는 중복될 수 없으며, 홉별 필드는 금지됩니다. 또한 `content-length`를 확인합니다.

## 사용법

전체 실행 가능 예시는 `examples/echo.rs`를 참조하십시오. 이 예시는 자체 서명된 QUIC 엔드포인트를 시작하여 하나의 요청을 처리하고 응답을 출력합니다.

서버는 QUIC 핸드셰이크가 완료된 후:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

클라이언트:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

QUIC의 TLS 구성은 `alpn_protocols`에 `hio_h3::ALPN_H3`를 반드시 포함해야 합니다.

## 인터페이스

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: 상대방의 `SETTINGS` 프레임에 있는 설정.
- `QpackEncoder` 및 `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` 및 `static_entry`: 동적 테이블 및 RFC 정적 항목.
- `HeaderField`、`RequestHead`、`ResponseHead` 및 `validate_field`: 디코딩된 헤더 유형과 필드 구문 검증.
- `response_from_field`와 `trailer_from_field`: 응답 헤더 세그먼트와 트레일러 세그먼트를 파싱하며, 각 필드는 문법 스캔을 한 번만 수행하고 `content-length`는 동일한 스캔 과정에서 파싱됩니다.
- `Error`、`Result`、`code` 및 `ALPN_H3`: 오류 유형과 프로토콜 상수.
