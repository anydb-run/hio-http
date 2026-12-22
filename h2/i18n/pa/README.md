[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ਅੰਗਰੇਜ਼ੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ਸਰਲੀਕ੍ਰਿਤ ਚੀਨੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਦੋਵਾਂ ਵੱਲੋਂ ਸਾਂਝੇ ਕੀਤੇ ਗਏ HTTP/2 ਲਾਈਨ-ਫਾਰਮੈਟ ਪ੍ਰਿਮਿਟਿਵ।

ਇਹ ਉਹਨਾਂ ਹਿੱਸਿਆਂ ਨੂੰ ਇਕੱਠੇ ਰੱਖਦਾ ਹੈ ਜਿਨ੍ਹਾਂ ਦਾ ਦੋਵੇਂ ਪੱਖਾਂ ਲਈ ਇਕਸਾਰ ਰਹਿਣਾ ਲਾਜ਼ਮੀ ਹੈ: RFC 7541 HPACK, RFC 9113 ਫ੍ਰੇਮ ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ, ਅਤੇ ਸਿੰਗਲ-ਕੋਰ ਉੱਤੇ ਪੀੜ੍ਹੀ-ਬ੍ਰੌਡਕਾਸਟ ਗੇਟ। ਬਫ਼ਰਾਂ ਲਈ ਸਭ ਜਗ੍ਹਾ `hio_buf::LocalBuf` ਦੀ ਵਰਤੋਂ ਹੁੰਦੀ ਹੈ; ਡੀਕੋਡ ਕੀਤੇ ਫੀਲਡ ਅਤੇ ਫ੍ਰੇਮ ਪੇਲੋਡ ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਰੀਡ ਵਿੰਡੋ ਵੱਲ ਇਸ਼ਾਰਾ ਕਰਦੇ ਹਨ, ਕੋਈ ਕਾਪੀ ਨਹੀਂ ਹੁੰਦੀ। ਮੋਡੀਊਲ ਇੱਕ-ਦੂਜੇ ਤੋਂ ਸੁਤੰਤਰ ਹਨ, ਕਾਲ ਕਰਨ ਵਾਲਾ ਸਿਰਫ਼ ਲੋੜੀਂਦੇ ਹਿੱਸੇ ਹੀ ਇੰਪੋਰਟ ਕਰਦਾ ਹੈ।

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- HPACK ਸਟੈਟਿਕ ਟੇਬਲ ਕੰਪਾਈਲ ਸਮੇਂ ਤਿਆਰ ਹੁੰਦੀ ਹੈ; ਆਮ ਫੀਲਡਾਂ ਦੀ ਐਨਕੋਡਿੰਗ ਲਈ ਸਿਰਫ਼ ਇੱਕ ਟੇਬਲ-ਲੁੱਕਅੱਪ ਅਤੇ ਮੈਚਿੰਗ ਚਾਹੀਦੀ ਹੈ—ਕੋਈ ਸਕੈਨਿੰਗ ਜਾਂ ਐਲੋਕੇਸ਼ਨ ਨਹੀਂ।
- Huffman ਟੇਬਲ `hio_http_base` ਤੋਂ ਆਉਂਦੀ ਹੈ; ਡੀਕੋਡਿੰਗ ਵਿੱਚ 12-ਬਿੱਟ ਫਾਸਟ ਟੇਬਲ ਨਾਲ ਇੱਕ ਪਾਸੇ ਇੱਕ ਜਾਂ ਦੋ ਸਿੰਬਲ ਡੀਕੋਡ ਹੁੰਦੇ ਹਨ, ਲੰਬੇ ਕੋਡਾਂ ਲਈ ਮਿਆਰੀ ਬਿੱਟ-ਵਾਰ ਡੀਕੋਡਿੰਗ ਵੱਲ ਵਾਪਸੀ ਹੁੰਦੀ ਹੈ; ਪੈਡਿੰਗ ਬਿੱਟ, ਅੰਦਰੂਨੀ EOS ਅਤੇ ਡੀਕੰਪ੍ਰੈਸ਼ਨ ਸੀਮਾ ਸਭ ਦੀ ਜਾਂਚ ਕੀਤੀ ਜਾਂਦੀ ਹੈ।
- ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਆਪਣੇ ਐਂਟਰੀ ਬਾਈਟਾਂ ਨੂੰ ਇੱਕੋ `LocalBufMut` ਵਿੱਚ ਇਕੱਠਾ ਰੱਖਦੀ ਹੈ ਅਤੇ ਸਿਰਫ਼ ਡਿਸਕ੍ਰਿਪਟਰਾਂ ਲਈ ਰਿੰਗ-ਇੰਡੈਕਸ ਰੱਖਦੀ ਹੈ; ਨਾਮਾਂ ਦੀ ਹੈਸ਼-ਚੇਨ ਕਾਰਨ ਸਟੀਕ ਮੈਚਿੰਗ ਅਤੇ ਸਿਰਫ਼ ਨਾਮ-ਆਧਾਰਿਤ ਮੈਚਿੰਗ ਦੋਵਾਂ ਲਈ ਸਿਰਫ਼ ਇੱਕ ਟ੍ਰੈਵਰਸਲ ਚਾਹੀਦਾ ਹੈ।
- ਡੀਕੋਡਰ ਕਾਲ ਕਰਨ ਵਾਲੇ ਦੀ ਉੱਪਰੀ ਸੀਮਾ ਪਾਰ ਹੋਣ ਦੇ ਬਾਵਜੂਦ ਪੂਰਾ ਹੈਡਰ ਬਲਾਕ ਖਪਤ ਕਰਦਾ ਹੈ, ਤਾਂ ਜੋ ਸਾਂਝੀ ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਸਾਹਮਣੇ ਵਾਲੇ ਪੱਖ ਨਾਲ ਸਿੰਕ ਰਹੇ; ਸੀਮਾ ਪਾਰ ਹੋਣ ਨਾਲ ਸਿਰਫ਼ ਸੰਬੰਧਿਤ ਸਟ੍ਰੀਮ ਹੀ ਅਸਫਲ ਹੁੰਦੀ ਹੈ।
- ਫ੍ਰੇਮ ਰੀਡਰ ਉਹੀ ਰੀਡ ਵਿੰਡੋ ਮੁੜ ਵਰਤਦਾ ਹੈ; ਪੂਰੀ ਫ੍ਰੇਮ ਨੂੰ ਸਿੱਧਾ ਵਿੰਡੋ-ਵਿਊ ਵਿੱਚ ਵੰਡਿਆ ਜਾਂਦਾ ਹੈ, ਛੋਟੀਆਂ ਫ੍ਰੇਮਾਂ ਕਾਰਨ ਰੀਡਾਂ ਦੀ ਗਿਣਤੀ ਨਹੀਂ ਵਧਦੀ ਅਤੇ ਨਾ ਹੀ ਵੱਖਰੀ ਐਲੋਕੇਸ਼ਨ ਹੁੰਦੀ ਹੈ।
- ਪੀੜ੍ਹੀ-ਬ੍ਰੌਡਕਾਸਟ ਗੇਟ `Cell<u64>` ਨਾਲ ਪੀੜ੍ਹੀ ਰਿਕਾਰਡ ਕਰਦਾ ਹੈ; ਉਡੀਕ ਕਰਨ ਵਾਲੇ ਪਹਿਲਾਂ ਪੀੜ੍ਹੀ ਲੈਂਦੇ ਹਨ ਅਤੇ ਫਿਰ ਰਜਿਸਟਰ ਹੁੰਦੇ ਹਨ, ਇਸ ਲਈ ਜਾਂਚ ਅਤੇ ਰਜਿਸਟ੍ਰੇਸ਼ਨ ਵਿਚਕਾਰ ਆਈ ਸਥਿਤੀ-ਬਦਲਾਅ ਨਾਲ ਵੇਕਅੱਪ ਗੁਆਚਦਾ ਨਹੀਂ।
- ਹਰ ਉਡੀਕ ਆਪਣਾ ਵੱਖਰਾ ਨੋਡ ਰੱਖਦੀ ਹੈ; ਇੱਕੋ ਟਾਸਕ ਵੇਕਅੱਪਰ ਨੂੰ ਸਾਂਝਾ ਕਰਨ ਵਾਲੇ ਕਈ ਉਡੀਕ ਕਰਨ ਵਾਲੇ ਇੱਕ-ਦੂਜੇ ਨੂੰ ਵੇਕਅੱਪ ਜਾਂ ਕੈਂਸਲ ਨਹੀਂ ਕਰਦੇ।
- ਇਹ ਸਿਰਫ਼ `hio_buf`, `hio_sync` ਅਤੇ `hio_trait` ਉੱਤੇ ਨਿਰਭਰ ਕਰਦਾ ਹੈ ਅਤੇ ਕਿਸੇ ਖਾਸ ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਜਾਂ ਇਵੈਂਟ-ਲੂਪ ਨਾਲ ਬੰਧਿਆ ਨਹੀਂ ਹੈ।

## ਵਰਤੋਂ

ਤਿੰਨੇ ਮੋਡੀਊਲਾਂ ਨੂੰ ਵੱਖਰੇ-ਵੱਖਰੇ ਇੰਪੋਰਟ ਕੀਤਾ ਜਾ ਸਕਦਾ ਹੈ। ਇੱਕ ਫ੍ਰੇਮ ਪੜ੍ਹਨਾ:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ਕੋਈ ਵੀ AsyncReadRent ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਹੈ।
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ਅਤੇ frame.payload
}
```

ਰਿਕਵੈਸਟ ਹੈਡਰ ਬਲਾਕ ਨੂੰ ਡੀਕੋਡ ਕਰਨਾ:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ਪੂਰਾ ਹੈਡਰ ਬਲਾਕ LocalBuf ਹੈ।
let mut dec = HpackDecoder::new();
// max_list_size, RFC 9113 ਦੇ 6.5.2 ਵਾਲਾ header list size ਹੈ।
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ਅਤੇ field.val, LocalBuf ਵਿਊ ਹਨ।
  }
}
```

ਇੱਕ ਫੀਲਡ ਨੂੰ ਐਨਕੋਡ ਕਰਨਾ:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

ਸਾਂਝੀ ਸਥਿਤੀ-ਬਦਲਾਅ ਦੀ ਉਡੀਕ ਕਰਨਾ:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ਇੰਟਰਫੇਸ

- `frame`:`Frame` ਅਤੇ `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ਅਤੇ ਫ੍ਰੇਮ ਕਿਸਮਾਂ, ਫਲੈਗ, ਤਰੁੱਟੀ ਕੋਡ, ਸੈਟਿੰਗ ਆਈਡੈਂਟੀਫਾਇਰ ਅਤੇ ਆਕਾਰ ਸਥਿਰਾਂਕ।
- `head`：`PendingHead`، `HeadFragErr` ਅਤੇ `MAX_EMPTY_FRAG` — ਬਾਈਟ ਸੀਮਾ ਅਤੇ ਖਾਲੀ ਫਰੇਮ ਬਜਟ ਦੇ ਅਨੁਸਾਰ ਕ੍ਰਮਵਾਰ ਵਧਾਉਂਦੇ ਹੋਏ `CONTINUATION` ਹੈੱਡਰ ਬਲਾਕਾਂ ਨੂੰ ਜੋੜਨਾ।
- `hpack`:`HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ਅਤੇ `ENTRY_OVERHEAD`, ਟ੍ਰੇਲਰ ਜਾਂਚ `trailer_ok`, ਅਤੇ Huffman ਐਨਕੋਡਿੰਗ/ਡੀਕੋਡਿੰਗ ਜੋ `hio_http_base` ਰਾਹੀਂ ਰੀ-ਇੰਪੋਰਟ ਹੁੰਦੀਆਂ ਹਨ: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`।
- `gate`:`Gate::new`, `ver`, `bump` ਅਤੇ `wait`।
- `mux`：ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਦੋਵਾਂ ਵੱਲੋਂ ਸਾਂਝਾ ਕੀਤਾ ਕਨੈਕਸ਼ਨ ਮਲਟੀਪਲੈਕਸਿੰਗ ਸਟੇਟ ਮਸ਼ੀਨ (`conn::{Conn, Slot, Role, Fail}`), ਰਿਸੀਵ ਵਿੰਡੋ ਅਤੇ ਕ੍ਰੈਡਿਟ ਮਾਪ (`flow::{ConnFlow, StreamFlow}`), ਸਟ੍ਰੀਮ ਆਈਡੈਂਟੀਫਾਇਰ ਸਪੇਸ (`id::StreamId`), ਆਉਟਗੋਇੰਗ ਫਰੇਮ ਕਤਾਰ (`out::{Out, MAX_PENDING_CTRL}`), ਬੈਚ ਰਾਈਟ ਕਾਰਜ (`pump::{Writer, write_pump}`, `Unsupported` ਲਈ ਸਵੈਚਾਲਿਤ ਕ੍ਰਮਿਕ ਰੋਲਬੈਕ ਸਮਰਥਿਤ), ਅਤੇ ਫਲੋ-ਕੰਟਰੋਲ ਬਾਡੀ ਭੇਜਣਾ (`send::{Env, SendSlot, SendEnd, send_body}`)।
