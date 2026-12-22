[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![중국어 간체](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv)의 범용 HTTP 미들웨어: 신뢰할 수 있는 클라이언트 IP, CORS, 요청 본문 크기 제한 및 요청 소요 시간 로그.

미들웨어는 요청 헤더, 연결 상대 주소, 요청 속성만 읽으며 RPC 프레임 분할, 장치 쿠키, 인증 코드를 인식하지 않으므로 일반 서버 애플리케이션과 RPC 커널이 동일한 계층 세트를 공유할 수 있습니다.

## 기능

- `RealIp`는 `CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For`의 마지막 항목 순서로 클라이언트 주소를 파싱하며 `ip:port` 및 `[ipv6]:port`를 지원합니다. 신뢰가 명시적으로 활성화된 경우에만 프록시 헤더를 읽습니다. 단일 값 헤더는 정확히 한 번 나타나고 전체 값으로 파싱되어야 하며, 중복되거나 쉼표가 포함된 경우 거부됩니다. 위 순서에 따라 존재하는 첫 번째 헤더가 단독으로 파싱하며, 후보 헤더가 없거나 파싱할 수 없는 경우 연결 상대 주소로 대체됩니다. 헤더를 별도로 파싱할 때는 `RealIp::parse_head`를 호출합니다.
- `set_real_ip`는 이미 파싱된 `IpAddr`를 요청 속성에 쓰고, `real_ip_of` / `real_ip_of_attr`는 이를 읽어오며 연결 상대 주소로 대체합니다. `Ip`는 주소를 요청 값으로 래핑합니다.
- `Cors`는 `Access-Control-Request-Method`가 포함된 사전 요청 `OPTIONS`에 `204`로 응답하며 허용된 메서드와 요청 헤더를 공개합니다. 일반 `OPTIONS`는 평소대로 라우팅됩니다. `Cors::new`는 기본적으로 모든 출처를 허용하고 자격 증명을 포함하지 않으므로 응답에 `*`가 포함되고 자격 증명 필드는 없습니다. 자격 증명은 `with_credential(true)`로 명시적으로 활성화하며, 이후 와일드카드 정책은 `*` 대신 요청 출처를 반영합니다. 요청 출처에 의존하는 정책은 요청에 출처가 없더라도 항상 `Vary: Origin`을 전송합니다. 중복된 `Origin`은 거부되며 사전 요청에 참여하지도 않고 반영되지도 않습니다. `CorsOrigin`은 모든 출처, 출처 반영, 고정 목록을 지원합니다. 기본 요청 헤더는 `content-type`만 허용하며 다른 헤더는 `allow_header`를 통해 명시적으로 추가합니다.
- `BodyLimit`은 선언된 길이 또는 수신된 요청 본문이 제한을 초과할 경우 `413`으로 거부합니다.
- `TraceLog`는 `log`를 통해 `hio_srv_mw::trace` 대상에 메서드, 경로, 최종 상태 코드, 파싱된 클라이언트 주소 및 소요 시간을 출력하며, 구조화된 KV로 응답 바이트 수 `byte`와 비정상 스트림 종료 사유 `outcome`를 함께 제공합니다. 비스트리밍 버퍼 응답의 경우 `byte`는 미들웨어 반환 시점에 `Response::body_len`을 가져오며, 이는 서버 내장 압축 및 `CompressLayer::new` / `with_cfg`가 쓰기 단계에서 인코딩하기 이전의 값입니다. 사용자 정의 스택 `CompressLayer::with_stack`을 사용해 버퍼 응답 인코딩 후 길이를 포함하고 싶다면 `CompressLayer::with_stack`을 `TraceLog`의 내측 계층에 배치해야 합니다. 일반 스트리밍 및 지연 헤더 쓰기 응답의 경우 로그는 스트림 종료 또는 중단 이후에 발송되며, 소요 시간·상태 코드·`byte` 모두 압축 후 실제 전송된 바이트 수 기준으로 기록됩니다. 로그 레벨은 상태 코드와 스트림 종료 사유에 따라 `Info`, `Warn`(4xx 또는 `aborted`), `Error`(5xx 또는 `io_err`)로 자동 결정되며, 대상에 `Error`가 활성화되지 않으면 소요 시간을 측정하지 않습니다.

## 사용

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // 자격 증명이 포함된 출처 및 인증 코드 헤더는 명시적으로 허용해야 합니다
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // 나중에 등록된 계층은 외측에 위치하므로, RealIp가 먼저 주소를 파싱해야 TraceLog가 실제 클라이언트 IP를 기록할 수 있습니다.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

이러한 계층은 `hio_srv`의 라우터에 직접 연결할 수도 있습니다.

`Ip`는 추출기를 통해 RPC 커널에 연결됩니다:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## 인터페이스

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`를 제공하며 `Layer`를 구현합니다.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: 타입화된 쓰기 및 읽기 함수입니다. 속성 키는 내부 상수이며 `IpAddr`만 저장할 수 있습니다.
- `Ip`: `get` 및 공개된 주소 필드; `hix::Extract`를 구현하며, 비즈니스 함수는 `Ext<Ip>`로 수신합니다.
- `Cors` 및 `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`를 제공합니다.
- `BodyLimit`: `new`를 제공합니다.
- `TraceLog`: `new`를 제공합니다.
