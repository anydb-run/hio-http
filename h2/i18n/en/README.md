[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Simplified Chinese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio's shared HTTP/2 wire-format primitives for clients and servers.

It groups together the parts that both sides must keep consistent: RFC 7541 HPACK, RFC 9113 frame encoding/decoding, and generation-based broadcast gates on a single core. Buffers uniformly use `hio_buf::LocalBuf`; decoded fields and frame payloads point directly into the transport read window with no extra copying. Modules are independent, and callers import only what they need.

## Core Features

- HPACK's static table is generated at compile time. Encoding common fields requires a single lookup match, with no scanning or allocation.
- The Huffman table comes from `hio_http_base`; decoding uses a 12-bit fast table to resolve one or two symbols at a time, with long codes falling back to canonical bit-by-bit decoding; padding bits, embedded EOS, and expansion limits are all validated.
- The dynamic table stores entry bytes in a single `LocalBufMut`, maintaining a ring index for descriptors only. Name hash chains ensure both exact matches and name-only matches require a single traversal.
- Even when the caller's limit is exceeded, the decoder consumes the entire header block to keep the shared dynamic table in sync with the peer; exceeding the limit only causes the corresponding stream to fail.
- The frame reader reuses the same read window. Complete frames are sliced directly into window views, so small frames do not increase the number of reads or require separate allocations.
- The generation-based broadcast gate uses `Cell<u64>` to track generations. Waiters first replace the generation value and then register; any state changes that occur between the check and the registration will not miss a wakeup.
- Each wait holds an independent node, so multiple waits sharing the same task wakeup notifier do not wake or cancel one another.
- Depends only on `hio_buf`, `hio_sync`, and `hio_trait`, with no binding to a specific transport or event loop.

## Usage

The three modules can be imported independently. To read a frame:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx is any AsyncReadRent transport.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id, and frame.payload
}
```

To decode a request header block:

```rust
use hio_h2::hpack::HpackDecoder;

// raw is a complete header-block LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size is the header list size in RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name and field.val are LocalBuf views.
  }
}
```

To encode a field:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

To wait for a shared-state change:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaces

- `frame`: `Frame` and `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, as well as frame types, flags, error codes, setting identifiers, and size constants.
- `head`: `PendingHead`, `HeadFragErr`, and `MAX_EMPTY_FRAG` — incremental assembly of cross-`CONTINUATION` header blocks by byte limit and empty-frame budget.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` and `ENTRY_OVERHEAD`, trailer validation `trailer_ok`, Huffman encoding/decoding is re-exported from `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump`, and `wait`.
- `mux`: the connection multiplexing state machine shared by client and server (`conn::{Conn, Slot, Role, Fail}`), receive window and credit accounting (`flow::{ConnFlow, StreamFlow}`), stream identifier space (`id::StreamId`), outbound frame queue (`out::{Out, MAX_PENDING_CTRL}`), batch write tasks (`pump::{Writer, write_pump, COALESCE_MAX_BYTES}`, direct single-buffer writes, contiguous scratch coalescing for small multi-chunk batches, and `write_vec_all` for larger zero-copy payloads), and flow-controlled body sending (`send::{Env, SendSlot, SendEnd, send_body}`).
