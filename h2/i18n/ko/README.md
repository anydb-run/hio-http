[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![영어](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![간체중국어](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio 클라이언트와 서버가 공유하는 HTTP/2 라인 포맷 프리미티브입니다.

양측이 반드시 일치시켜야 하는 부분을 함께 모아 놓았습니다: RFC 7541 HPACK, RFC 9113 프레임 인코딩/디코딩, 그리고 단일 코어에서의 세대 브로드캐트 게이트입니다. 버퍼는 `hio_buf::LocalBuf`를 통일하여 사용하며, 디코딩된 필드와 프레임 페이로드는 전송 읽기 창을 가리키도록 하여 더 이상 복제하지 않습니다. 모듈은 서로 독립적이며, 호출 측에서 필요한 부분만 가져옵니다.

## 핵심 특징

- HPACK 정적 테이블은 컴파일 시에 생성되므로, 자주 사용되는 필드 인코딩은 테이블 조회 매칭 한 번만으로 처리되며 스캔이나 할당이 필요 없습니다.
- Huffman 테이블은 `hio_http_base`에서 가져옵니다; 디코딩 시 12비트 빠른 테이블로 한 번에 한두 개의 심볼을 해독하고, 긴 코드는 규격에 따라 비트 단위 디코딩으로 회귀합니다; 패딩 비트, 내장 EOS 및 확장 상한 모두 검증됩니다.
- 동적 테이블은 항목 바이트를 하나의 `LocalBufMut`에 집중시키고, 디스크립터에 대해서만 원형 인덱스를 유지합니다; 이름 해시 체인을 통해 정확한 매칭과 이름만 일치하는 매칭 모두 단 한 번의 순회로 처리됩니다.
- 디코더는 호출 측 상한을 초과하더라도 전체 헤더 블록을 소비하여 공유 동적 테이블이 상대방과 동기화되도록 보장합니다; 상한 초과 시 해당 스트림만 실패 처리됩니다.
- 프레임 리더는 동일한 읽기 창을 재사용하며, 전체 프레임은 직접 창 뷰로 분할됩니다; 작은 프레임은 읽기 횟수를 늘리지 않으며 별도로 할당되지도 않습니다.
- 세대 브로드캐트 게이트는 `Cell<u64>`로 세대를 기록합니다; 대기자는 먼저 세대를 대체한 후 등록하며, 확인과 등록 사이에 발생한 상태 변화로 인한 깨우침이 누락되지 않습니다.
- 대기할 때마다 독립적인 노드를 보유하므로, 동일한 태스크 웨이터를 공유하는 여러 대기자가 서로를 깨우거나 취소하지 않습니다.
- `hio_buf`, `hio_sync`, `hio_trait`에만 의존하며 특정 전송이나 이벤트 루프에 종속되지 않습니다.

## 사용

세 가지 모듈은 각각 별도로 가져올 수 있습니다. 프레임 하나 읽기:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx는 임의의 AsyncReadRent 전송입니다.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id 및 frame.payload
}
```

요청 헤더 블록 디코딩:

```rust
use hio_h2::hpack::HpackDecoder;

// raw는 전체 헤더 블록 LocalBuf입니다.
let mut dec = HpackDecoder::new();
// max_list_size는 RFC 9113 6.5.2의 header list size입니다.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name과 field.val은 LocalBuf 뷰입니다.
  }
}
```

필드 하나 인코딩:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

공유 상태 변화 대기:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## 인터페이스

- `frame`: `Frame`과 `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` 및 프레임 유형, 플래그, 오류 코드, 설정 식별자, 크기 상수입니다.
- `head`: `PendingHead`, `HeadFragErr` 및 `MAX_EMPTY_FRAG`를 사용하여 바이트 상한과 빈 프레임 할당량에 따라 `CONTINUATION`을 가로지르는 헤더 블록을 점진적으로 연결합니다.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` 및 `ENTRY_OVERHEAD`, 트레일러 검증 `trailer_ok`, Huffman 인코딩/디코딩은 `hio_http_base`에서 재내보냄: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` 및 `wait`.
- `mux`: 클라이언트와 서버가 공유하는 연결 다중화 상태 머신(`conn::{Conn, Slot, Role, Fail}`), 수신 창 및 크레딧 계량(`flow::{ConnFlow, StreamFlow}`), 스트림 식별자 공간(`id::StreamId`), 아웃바운드 프레임 큐(`out::{Out, MAX_PENDING_CTRL}`), 일괄 쓰기 작업(`pump::{Writer, write_pump}`, `Unsupported` 시 자동 순차 폴백 지원) 및 흐름 제어 본문 전송(`send::{Env, SendSlot, SendEnd, send_body}`).
