# hio_h3

HTTP/3 and QPACK built on the [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transport layer.

The crate implements the frames, control flow, and bidirectional request streams defined in RFC 9114, as well as the static table and the bounded dynamic table shared across all requests on the same connection, as specified in RFC 9204 QPACK. Each connection occupies a single QUIC connection, all streams stay pinned to their owning core, and the request path contains no `Arc`, locks, `dyn` objects, or boxed futures.

## Performance Benchmarks

End-to-end comparison via the dual-stack server in [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Run on this machine; all values in the terminal are measured:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Key Features

- Implements the `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY`, and `MAX_PUSH_ID` frames from RFC 9114.
- The first frame on the control stream must be `SETTINGS`; duplicate critical unidirectional streams are rejected, and new requests are rejected per the stream ID in `GOAWAY`. `H3ServerConn::goaway_with` accepts the client's bidirectional stream ID of the first rejected request, which must be a multiple of 4 and not exceed 2⁶² − 1. An invalid ID returns `H3_ID_ERROR`; retry with a valid ID.
- The client never declares `MAX_PUSH_ID`; upon receiving a `PUSH_PROMISE` or a push stream it closes the connection with `H3_ID_ERROR`. The server rejects a `PUSH_PROMISE` with `H3_FRAME_UNEXPECTED`.
- Unknown frame types, GREASE frame types, and unrecognized settings are safely ignored; frame numbers reserved by HTTP/2 are rejected with `H3_FRAME_UNEXPECTED`.
- QPACK static table, prefixed integers, Huffman strings shared via [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), encoder and decoder unidirectional streams, dynamic-table insertion, duplication, ring eviction, section acknowledgment, stream cancellation, and insertion-count increment. Non-Huffman long field names and values reference the HEADERS frame buffer directly instead of being copied per field.
- When the insertion count required by a field segment has not yet been reached, the decoder waits on the remote encoder stream; once the entry arrives, it is decoded immediately, subject to the declared blocked-stream limit.
- The encoder advances the received insertion count as segments are acknowledged, and stops inserting into the dynamic table once the count plus the dynamic table entry window is exhausted. The Required Insert Count will not be read by the peer as a wrapped-around value.
- Both the server-side and client-side connection types expose request headers, streamed request bodies, trailers, streamed responses, and `GOAWAY`.
- The server parses request headers independently for each request stream, so a slow header does not block subsequently accepted streams.
- When an unread request or response body is discarded, `STOP_SENDING` is sent to the peer and the stream and connection flow-control credits are released.
- `read_timeout` constrains only a single read on the unidirectional stream handshake or on a request/response stream; established control and QPACK streams may stay silent for a long time, so this is not a connection idle timeout.
- `head_timeout` bounds the total duration of reading a complete header set — from the start of the read (including waiting for the first byte) to the completion of field decoding — including QPACK blocking waits. A slow or blocked header set will not hold the header task indefinitely; body reads remain constrained only by `read_timeout`.
- While waiting for the next chunk, response writing also listens for the remote `STOP_SENDING`; when the stream is canceled, the producer is woken immediately to exit.
- Validate request headers according to RFC 9114: header names must be lowercase, field values must not begin or end with SP or HTAB, pseudo-headers must precede regular fields, pseudo-headers must not be duplicated, hop-by-hop headers are prohibited, and `content-length` must be checked.

## Usage

A complete, runnable example lives in `examples/echo.rs`: it starts a self-signed QUIC endpoint, handles one request, and prints the response.

After the QUIC handshake completes, the server:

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

Client:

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

## API

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`：`write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`。
- `H3ResponseReader`：`recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`。
- `H3Response`：`status`、`header_li`、`body`、`trailer_li`。
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`：Settings in the peer's `SETTINGS` frame。
- `QpackEncoder` and `QpackDecoder`：`new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`。
- `DynTable`、`STATIC_TABLE` and `static_entry`：Dynamic table and RFC static entries。
- `HeaderField`、`RequestHead`、`ResponseHead` and `validate_field`：Decoded header types and field syntax validation。
- `response_from_field` and `trailer_from_field`: parse the response header section and the trailer section. Each field undergoes only a single grammar scan, and `content-length` is parsed within that same scan.
- `Error`、`Result`、`code` and `ALPN_H3`：Error types and protocol constants。
