[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1 byte-level framing shared by the hio client and server.

Both directions parse the same wire grammar, so the security-sensitive core lives here once: field-line splitting, the pre-read window, the chunked transfer decoder and the connection/framing field fold. The RFC 9110 token table and control-byte scanner come from [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), shared with HTTP/2 and HTTP/3. Each protocol layer keeps only its own start line, direction policy and error mapping.

- [Features](#features)
- [Usage](#usage)
- [Interfaces](#interfaces)

## Features

- The shared control-byte scan classifies eight bytes per iteration with word arithmetic, and the token table is built at compile time.
- Header names and values stay as byte spans over the caller's read window; splitting a field copies nothing.
- The read window retires consumed bytes without moving them, and freezes a completed head as a zero-copy split of the same block.
- One incremental head scanner owns the line cursor, CRLF and blank-line checks, the field count and both limits; client and server supply only their start line, direction policy and error values.
- The `Connection`, `Content-Length` and `Transfer-Encoding` fold lives here once; each side selects only its repeat-length and unknown-coding policy.
- The chunked decoder keeps only the state machine; the connection supplies the window, transport and timeouts.
- One error type names smuggling, protocol, header, size, EOF, timeout and transport failures, and each side maps it onto its own error.
- Only `hio_buf`, `hio_exec` and `hio_trait` are required; no transport or event loop is bound.

## Usage

Split one header line:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name and field.val borrow the input bytes.
```

Read a head and then a chunked body over any `AsyncReadRent` transport:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fill the read window until it holds a complete head, then split the head.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Hand the bytes to the caller, then retire them.
  body.consume(cnt);
}
```

## Interfaces

- Grammar: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Spans: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Framing fold: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Read window: `Recv`.
- Head scanner: `HeadScan`, `HeadLine`.
- Body: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Errors: `FrameErr`, `TXT_BARE_LF`, and the `text` constants shared with the client and server.
