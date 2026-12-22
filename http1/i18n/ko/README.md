[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![중국어(간체)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio 클라이언트와 서버가 공유하는 HTTP/1.1 바이트 계층 프레임 분할.

두 방향이 동일한 라인 형식을 파싱하므로 보안에 민감한 파싱 코어는 한 부만 유지합니다: 필드 라인 분할, 프리리드 윈도우, chunked 전송 디코딩, 연결/프레임 필드 폴딩. RFC 9110 토큰 테이블과 제어 바이트 스캔은 [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)에서 가져왔으며, HTTP/2, HTTP/3와 공유합니다. 각 프로토콜 계층은 자체 시작 라인, 방향 정책, 오류 매핑만 유지합니다.

## 핵심 특징

- 공유 제어 바이트 스캔은 머신 워드 단위로 한 번에 8바이트를 판정하며, 토큰 테이블은 컴파일 시에 생성됩니다.
- 필드명과 필드값 모두 읽기 윈도우 위의 바이트 구간 참조이며, 필드를 분할할 때 내용을 복사하지 않습니다.
- 읽기 윈도우는 이미 소비된 위치만 밀고 바이트를 이동시키지 않으므로, 전체 헤더는 동일한 블록의 제로-카피 뷰로 직접 분할됩니다.
- 유일한 증분 헤더 스캐너는 라인 커서, CRLF 및 빈 라인 판정, 필드 카운트, 두 상한을 보유하며, 클라이언트와 서버는 시작 라인, 방향 정책, 오류 구성만 제공합니다.
- `Connection`, `Content-Length`, `Transfer-Encoding`의 필드 폴딩은 이 crate에서 한 번만 구현하며, 양쪽은 중복 길이와 알 수 없는 코딩에 대한 정책만 선택합니다.
- chunked 디코더는 상태 머신만 저장하며, 읽기 윈도우, 전송, 타임아웃은 연결에서 제공합니다.
- 단일 오류 유형으로 스미싱(smuggling), 프로토콜, 필드, 초과, EOF, 타임아웃, 전송 실패를 구분하며, 양쪽은 각자의 오류로 매핑합니다.
- `hio_buf`, `hio_exec`, `hio_trait`에만 의존하며, 특정 전송이나 이벤트 루프에 바인딩하지 않습니다.

## 사용

한 라인의 필드 분할:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name과 field.val은 입력 바이트를 빌립니다.
```

임의의 `AsyncReadRent` 전송에서 헤더를 읽고, 그 다음 chunked 본문 읽기:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// 읽기 윈도우를 전체 헤더가 포함될 때까지 계속 채운 후, 헤더를 잘라냅니다.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // 바이트를 호출자에게 넘긴 후, 소비합니다.
  body.consume(cnt);
}
```

## 인터페이스

- 문법: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- 구간: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- 프레임 폴딩: `Framing`, `FramingErr`, `ContentLenPolicy`.
- 읽기 윈도우: `Recv`.
- 헤더 스캔: `HeadScan`, `HeadLine`.
- 본문: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- 오류: `FrameErr`, `TXT_BARE_LF` 및 클라이언트와 서버가 공유하는 `text` 문구.
