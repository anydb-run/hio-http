[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![简体中文](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

HTTP/2 wire primitives shared by the hio client and server.

It holds the pieces both sides must agree on: RFC 7541 HPACK, RFC 9113 frame framing, and a generation-based broadcast gate for single-core waiters. Buffers are `hio_buf::LocalBuf` handles, so decoded fields and frame payloads point into the transport read window instead of a fresh allocation. The modules are independent; a caller imports only what it needs.

- [Features](#features)
- [Usage](#usage)
- [Interfaces](#interfaces)

## Features

- The HPACK static table is generated at compile time, so encoding a common field is one table match with no scan and no allocation.
- The Huffman tables come from `hio_http_base`; decoding uses a 12-bit fast table that resolves one or two symbols per lookup; longer codes fall back to a canonical bit walk, and padding bits, an embedded EOS symbol and the expansion ceiling are all validated.
- The dynamic table keeps entry bytes in one `LocalBufMut` and maintains only a ring of descriptors; a name hash chain turns both exact and name-only lookups into one walk.
- The decoder consumes every header block even after the caller ceiling trips, because a shared dynamic table must stay in step with the peer; only the affected stream fails.
- The frame reader reuses one read window, and a complete frame becomes a view of that window, so small frames add neither a read nor an allocation.
- The generation gate records its version in a `Cell<u64>`; a waiter snapshots the version before it registers, so a state change between the check and the registration cannot lose the wake.
- Every wait owns an intrusive node, so waits sharing one task waker never wake or cancel each other.
- Only `hio_buf`, `hio_sync` and `hio_trait` are required; no transport or event loop is bound.

## Usage

The three modules are imported on demand. Read one frame:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx is any AsyncReadRent transport.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id and frame.payload
}
```

Decode a request header block:

```rust
use hio_h2::hpack::HpackDecoder;

// raw is the complete header block as a LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size is the RFC 9113 section 6.5.2 header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name and field.val are LocalBuf views.
  }
}
```

Encode one field:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Wait for a shared state change:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaces

- `frame`: `Frame` and `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, plus the frame type, flag, error code, setting identifier and size constants.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` and `ENTRY_OVERHEAD`; trailer validation `trailer_ok`; Huffman codecs re-exported from `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len` and `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` and `wait`.
