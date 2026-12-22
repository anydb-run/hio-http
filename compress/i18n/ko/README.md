[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![중국어 간체](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio 클라이언트와 서버가 공유하는 HTTP 콘텐츠 인코딩 계약입니다.

이 패키지는 모든 HTTP 엔드포인트에 필요하지만 순수 라인 프로토콜 패키지에서 다루기 어려운 세 가지 역할만 담당합니다. RFC 9110 인코딩 토큰, `Accept-Encoding` 협상기, 그리고 `dyn`을 전혀 사용하지 않는 인코딩/디코딩 Trait와 Zstandard·Brotli·gzip 구현입니다. 순수 문법 패키지 위, `hio_srv`와 `hio_req` 아래에 위치하므로 필드 슬라이스만 파싱해도 프레임 인코딩/디코딩이나 런타임을 강제로 도입할 필요가 없습니다.

## 핵심 특징

- `Encoding`은 `identity`, `zstd`, `br`, `gzip` 및 임의의 `Custom(&'static str)` 토큰을 나타냅니다. 사용자 정의 토큰의 동등성 비교는 HTTP 토큰의 대소문자 비감응 방식으로 수행되지만, 내장 변체와는 동등하지 않습니다.
- `parse_content_encoding_buf`는 단일 패스로 `Content-Encoding` 목록을 호출자 자신의 버퍼(스택으로도 충분, 할당 0회)에 파싱하며, 토큰이 아닌 값·알 수 없는 인코딩·남은 용량을 초과하는 계층을 거부합니다. `parse_content_encoding_li`는 `Vec`에 추가하는 동일 기능의 진입점입니다.
- `negotiate_accept_encoding`은 RFC 9110 §12.5.3을 구현하며 모든 상태를 스택에 유지합니다. 정확한 인코딩이 `*`를 덮어쓰고, `q=0`은 명시적 거부, 잘못된 `q` 항목은 건너뜁니다. 동일한 가중치일 경우 서버의 `pref_li` 순서대로 승자가 결정됩니다. `*`는 가중치만 부여할 뿐, 결과는 항상 선호 목록의 요소입니다.
- `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`는 모두 정적 분산입니다. `CodecChain`은 `NoCodec`을 종단 단위로 하여 임의의 계층을 조합하며, `Box<dyn ...>`이 불필요합니다.
- `DecodeLimit`은 신뢰할 수 없는 바이트가 인코더/디코더에 들어가기 전에 슬라이딩 윈도우·누적 출력량·중첩 계층 수를 제한합니다.
- Zstandard는 `mzstd`를 사용하며 `window_log <= 23`을 명시적으로 설정합니다(RFC 9659의 8 MiB 상한으로 Chrome 123+ 및 Firefox 126+에서 강제 적용). `ZSTD_e_flush`로 동기 플러시를 제어합니다.
- Brotli는 `brotli`를 사용하며 quality 범위 `0..=11`, `lgwin <= 22`입니다. gzip와 RFC 1950 zlib(`deflate`)은 `flate2`의 순수 Rust `zlib-rs` 백엔드를 공유하며, 인코딩/디코딩 시 목표 용량에 직접 쓰여 불필요한 복사가 생기지 않습니다. gzip은 다중 멤버를 지원하고 모든 멤버가 동일한 출력 예산을 공유합니다.
- `default-features = false`에서는 어떤 압축 백엔드도 연결하지 않습니다. `zstd`와 `br`은 `std` 없이 빌드할 수 있으며, `gzip`과 `deflate`는 `std`를 함의합니다. `flate2`에 `no_std` 모드가 없기 때문입니다.

## 사용

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## 인터페이스

- 인코딩 토큰: `Encoding`(`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li`(반복적으로 나타나는 각 헤더 값을 동일한 버퍼에 순차적으로 병합).
- 협상: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- 인코딩/디코딩 Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- 정적 조합: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- 제한: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- 내장 알고리즘(특성 스위치별): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}`(`deflate` 특성 활성화 필요, 기본 협상 목록에 포함되지 않음).
- 오류: `CompressError`.
