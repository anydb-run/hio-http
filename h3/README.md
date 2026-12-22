[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h3/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h3/i18n/zh/README.md)

# hio_h3

HTTP/3 and QPACK for hio, built on the [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transport.

The crate implements RFC 9114 framing, control streams and bidirectional request streams, and RFC 9204 QPACK with the static table and a bounded dynamic table shared by every request of one connection. One connection owns one QUIC connection and every stream stays on its core: no `Arc`, lock, `dyn` object or boxed future sits on the request path.

- [Benchmark](#benchmark)
- [Features](#features)
- [Usage](#usage)
- [Interfaces](#interfaces)

## Benchmark

The stack is benchmarked end to end through the dual-stack server in [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Run the comparison on your host; every printed number is measured locally:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Features

- RFC 9114 `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` and `MAX_PUSH_ID` frames.
- Control stream handling with the mandatory first `SETTINGS`, duplicate critical-stream rejection and `GOAWAY` enforcement.
- A client never advertises `MAX_PUSH_ID`, so a `PUSH_PROMISE` or push stream closes the connection with `H3_ID_ERROR`; a server rejects a `PUSH_PROMISE` with `H3_FRAME_UNEXPECTED`.
- Unknown and GREASE frame types and setting identifiers are ignored; the HTTP/2 reserved identifiers are rejected with `H3_FRAME_UNEXPECTED`.
- QPACK static table, prefixed integers, Huffman strings shared through [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), the encoder and decoder unidirectional streams, dynamic table insert, duplicate, ring eviction, section acknowledgement, stream cancellation and insert count increment.
- A field section blocked on an insert count waits for the peer encoder stream and decodes once the entries arrive, bounded by the advertised blocked-stream budget.
- The encoder advances its known received count from section acknowledgements and refuses a dynamic insert once the peer's known received count plus the table entry window is reached, so a Required Insert Count can never be read as a wrapped count.
- Server and client connection types with request heads, streaming bodies, trailers, response streaming and `GOAWAY`.
- A server that parses each request head in its own task, so one slow head never stalls the streams accepted after it.
- An abandoned request or response body sends `STOP_SENDING` on drop, releasing the stream and connection flow-control credit.
- `read_timeout` bounds the unidirectional-stream handshake and one request or response read; an established control or QPACK stream may stay silent indefinitely, so it is not a connection idle timeout.
- `head_timeout` bounds one complete head from the start of its read to the decoded field list, including the wait for a blocked QPACK section, so a slow or blocked head cannot hold a head task; body reads stay under `read_timeout`.
- A response writer that selects the peer `STOP_SENDING` against the next chunk, so a cancelled stream wakes the producer at once.
- Header validation shared with the RFC 9114 rules: lowercase names, pseudo-headers before regular fields, no duplicate pseudo-header, no connection-specific field and a checked `content-length`.

## Usage

The full runnable demo lives in `examples/echo.rs`; it starts a self-signed QUIC endpoint, serves one request and prints the response.

Server side, after a QUIC connection completed its handshake:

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

Client side:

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

The QUIC TLS configuration must list `hio_h3::ALPN_H3` in `alpn_protocols`.

## Interfaces

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: the peer settings read from its `SETTINGS` frame.
- `QpackEncoder` and `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` and `static_entry`: the dynamic table and the RFC static entries.
- `HeaderField`, `RequestHead`, `ResponseHead` and `validate_field`: the decoded head types and the field grammar.
- `Error`, `Result`, `code` and `ALPN_H3`: failure vocabulary and protocol constants.
