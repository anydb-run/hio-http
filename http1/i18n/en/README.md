[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Simplified Chinese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1 byte-layer framing shared by the hio client and server.

Both directions parse the same line format, so the security-sensitive parsing kernel is kept as a single shared copy: field-line splitting, pre-read window, chunked transfer decoding, and connection/framing field folding. The RFC 9110 token table and control-byte scanning are sourced from [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), shared across HTTP/2 and HTTP/3. Each protocol layer retains only its own start-line handling, direction policies, and error mappings.

## Core Features

- The shared control-byte scanning evaluates eight bytes per machine word; the token table is generated at compile time.
- Both field names and field values are byte ranges on the read window; splitting a field does not copy its content.
- The read window only advances the consumed position without moving bytes; a complete header is split directly into zero-copy views over the same block.
- The sole incremental header scanner manages the line cursor, CRLF and blank-line detection, field counting, and two upper limits; the client and server only supply the start line, direction strategy, and error construction.
- Field folding for `Connection`, `Content-Length`, and `Transfer-Encoding` is implemented once in this crate; both sides only select their policies for repeated lengths and unknown codings.
- The chunked decoder holds only the state machine; the read window, transport, and timeouts are supplied by the connection.
- A single error type distinguishes smuggling, protocol, field, limit-exceeded, EOF, timeout, and transport failures; each side maps them to its own error type.
- Depends only on `hio_buf`, `hio_exec`, and `hio_trait`; no binding to a specific transport or event loop.

## Usage

Split a line of fields:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name and field.val borrow from the input bytes.
```

Read the header over any `AsyncReadRent` transport, then read the chunked body:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Continuously fill the read window until it contains the complete headers, then slice out the headers.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Hand the bytes to the caller, then consume.
  body.consume(cnt);
}
```

## Interfaces

- Grammar: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Spans: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Framing folding: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Read window: `Recv`.
- Header scanning: `HeadScan`, `HeadLine`.
- Body text: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`, `parse_chunk_size`.
- Errors: `FrameErr`, `TXT_BARE_LF`, and the `text` copy shared between client and server.
