# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ਟ੍ਰਾਂਸਪੋਰਟ ਲੈਅ 'ਤੇ ਆਧਾਰਿਤ HTTP/3 ਅਤੇ QPACK।

crate ਐ RFC 9114 ਦੇ ਫ੍ਰੇਮ, ਕੰਟਰੋਲ ਸਟ੍ਰੀਮ ਅਤੇ ਦੋ-ਦਿਸ਼ਾਵੀਂ ਰਿਕੁੈਸਟ ਸਟ੍ਰੀਮ, ਤੋਂ ਇਲਾਵਾ RFC 9204 QPACK ਦੇ ਸਟੈਟਿਕ ਟੇਬਲ ਅਤੇ ਇੱਕੋ ਕਨੈਕਸ਼ਨ 'ਚ ਸਾਰੇ ਰਿਕੁੈਸਟਾਂ ਵੱਲੋਂ ਸਾਂਝਾ ਕੀਤਾ ਬਾਊਂਡਡ ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਅੰਦਾਜ਼ਾ ਕਰਦਾ ਹੈ। ਹਰ ਕਨੈਕਸ਼ਨ ਸਿਰਫ਼ ਇੱਕ QUIC ਕਨੈਕਸ਼ਨ ਲੈਂਦਾ ਹੈ, ਸਾਰੀਆਂ ਸਟ੍ਰੀਮਾਂ ਆਪਣੇ ਕੋਰ 'ਤੇ ਰਹਿੰਦੀਆਂ ਹਨ, ਅਤੇ ਰਿਕੁੈਸਟ ਪਾਥ 'ਚ `Arc`, ਲੌਕ, `dyn` ਆਬਜੈਕਟ ਜਾਂ ਬਾਕਸਡ future ਨਹੀਂ ਹੈ।

## ਪ੍ਰਦਰਸ਼ਨ ਮੁਲਾਂਕਣ

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ਦੇ ਡੁਐਲ-ਸਟੈਕ ਸਰਵਰ ਨਾਲ ਈਂਡ-ਟੂ-ਈਂਡ ਤੁਲਨਾ ਕੀਤੀ ਗਈ ਹੈ। ਲੋਕਲ ਮਸ਼ੀਨ 'ਤੇ ਚਲਾਇਆ ਗਿਆ, ਟਰਮਿਨਲ 'ਚਲੇ ਸਾਰੇ ਮੁੱਲ ਅਸਲ ਮਾਪ 'ਚੋਂ ਹਨ:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- RFC 9114 ਦੇ `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ਅਤੇ `MAX_PUSH_ID` ਫ੍ਰੇਮ ਅੰਦਾਜ਼ਾ ਕੀਤੇ ਗਏ ਹਨ।
- ਕੰਟਰੋਲ ਸਟ੍ਰੀਮ ਦਾ ਪਹਿਲਾ ਫ੍ਰੇਮ `SETTINGS` ਹੋਣਾ ਜ਼ਰੂਰੀ ਹੈ, ਮੁਹਾਰਤ ਵਾਲੀਆਂ ਇੱਕ-ਦਿਸ਼ਾਵੀਂ ਸਟ੍ਰੀਮਾਂ ਦਾ ਦੁਹਰਾਅ ਰੱਦ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਅਤੇ `GOAWAY` 'ਚਲੇ ਸਟ੍ਰੀਮ ਨੰਬਰ ਅਨੁਸਾਰ ਨਵੇਂ ਰਿਕੁੈਸਟ ਰੱਦ ਕੀਤੇ ਜਾਂਦੇ ਹਨ।
- ਕਲਾਇੰਟ ਕਦੇ ਵੀ `MAX_PUSH_ID` ਦਾ ਐਲਾਨ ਨਹੀਂ ਕਰਦਾ, `PUSH_PROMISE` ਜਾਂ ਪੁਸ਼ ਸਟ੍ਰੀਮ ਮਿਲਣ 'ਤੇ ਕਨੈਕਸ਼ਨ `H3_ID_ERROR` ਨਾਲ ਬੰਦ ਕੀਤਾ ਜਾਂਦਾ ਹੈ; ਸਰਵਰ `PUSH_PROMISE` ਮਿਲਣ 'ਤੇ ਵੀ `H3_FRAME_UNEXPECTED` ਨਾਲ ਰੱਦ ਕਰਦਾ ਹੈ।
- ਅਣਜਾਣ ਫ੍ਰੇਮ ਪ੍ਰਕਾਰ, GREASE ਫ੍ਰੇਮ ਪ੍ਰਕਾਰ ਅਤੇ ਅਣਜਾਣ ਸੈਟਿੰਗ ਆਈਟਮ ਨਿਰਵਿਕਾਰ ਨਿਰਲੇਖਿਤ ਕੀਤੇ ਜਾਂਦੇ ਹਨ; HTTP/2 ਦਾ ਰਿਜ਼ਰਵ ਕੀਤਾ ਫ੍ਰੇਮ ਨੰਬਰ `H3_FRAME_UNEXPECTED` ਨਾਲ ਰੱਦ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।
- QPACK ਸਟੈਟਿਕ ਟੇਬਲ, ਪ੍ਰਿਫਿਕਸ ਇੰਟੀਜਰ, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ਰਾਹੀਂ ਸਾਂਝਾ ਕੀਤਾ ਹਾਫ਼ਮੈਨ ਸਟ੍ਰਿੰਗ, ਐਨਕੋਡਰ ਅਤੇ ਡੀਕੋਡਰ ਇੱਕ-ਦਿਸ਼ਾਵੀਂ ਸਟ੍ਰੀਮ, ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਇੰਸਰਸ਼ਨ, ਕਾਪੀ, ਰਿੰਗ ਐਵਿਕਸ਼ਨ, ਸੈਗਮੈਂਟ ਐਕਨਾਵਲੇਡਜ਼ਮੈਂਟ, ਸਟ੍ਰੀਮ ਕੈਂਸਲੇਸ਼ਨ ਅਤੇ ਇੰਸਰਸ਼ਨ ਕਾਊਂਟ ਵਰ੍ਹਾਊਂਡ। ਗੈਰ-Huffman ਦੇ ਲੰਬੇ ਫੀਲਡ ਨਾਮ ਅਤੇ ਫੀਲਡ ਮੁੱਲ ਸਿੱਧੇ HEADERS ਫ੍ਰੇਮ ਬਫ਼ਰ ਦਾ ਹਵਾਲਾ ਲੈਂਦੇ ਹਨ, ਹੁਣ ਫੀਲਡ-ਦਰ-ਫੀਲਡ ਕਾਪੀ ਨਹੀਂ ਕੀਤੀ ਜਾਂਦੀ।
- ਜਦੋਂ ਫੀਲਡ ਸੈਗਮੈਂਟ ਲਈ ਲੋੜੀਂਦਾ ਇੰਸਰਸ਼ਨ ਕਾਊਂਟ ਹਾਲੇ ਪਹੁੰਚਾ ਨਹੀਂ, ਤਾਂ ਮੁਕਾਬਲੇਬਾਜ਼ ਦੇ ਐਨਕੋਡਰ ਸਟ੍ਰੀਮ ਦੀ ਇੰਤਜ਼ਾਰ ਰੱਖਿਆ ਜਾਂਦਾ ਹੈ, ਆਈਟਮ ਪਹੁੰਚਦੇ ਹੀ ਤੁਰੰਤ ਡੀਕੋਡ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਅਤੇ ਐਲਾਨ ਕੀਤੇ ਬਲੌਕਡ ਸਟ੍ਰੀਮ ਲਿਮਿਟ ਦਾ ਪਾਲਣ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।
- ਐਨਕੋਡਰ ਹਰ ਸੈਗਮੈਂਟ ਦੀ ਪੁਸ਼ਟੀ ’ਤੇ ਪ੍ਰਾਪਤ ਇਨਸਰਟ ਗਿਣਤੀ ਨੂੰ ਅੱਗੇ ਵਧਾਉਂਦਾ ਹੈ, ਅਤੇ ਜਦੋਂ ਉਸ ਗਿਣਤੀ ਦੇ ਅਧਾਰ ’ਤੇ ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਐਂਟਰੀ ਵਿੰਡੋ ਭਰ ਜਾਂਦੀ ਹੈ, ਤਾਂ ਉਹ ਹੋਰ ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਇਨਸਰਟ ਨਹੀਂ ਕਰਦਾ; Required Insert Count ਨੂੰ ਸਾਹਮਣੇ ਵਾਲਾ ਪੱਖ ਰੈਪ-ਅਰਾਊਂਡ ਮੁੱਲ ਵਜੋਂ ਨਹੀਂ ਪੜ੍ਹੇਗਾ।
- ਸਰਵਰ ਅਤੇ ਕਲਾਇੰਟ ਕਨੈਕਸ਼ਨ ਟਾਈਪ ਰਿਕੁੈਸਟ ਹੈੱਡਰ, ਸਟ੍ਰੀਮਿੰਗ ਰਿਕੁੈਸਟ ਬੋਡੀ, ਟ੍ਰੇਲਰ, ਸਟ੍ਰੀਮਿੰਗ ਰਿਸਪੋਂਸ ਅਤੇ `GOAWAY` ਪ੍ਰਦਾਨ ਕਰਦੇ ਹਨ।
- ਸਰਵਰ ਹਰ ਰਿਕੁੈਸਟ ਸਟ੍ਰੀਮ ਲਈ ਆਪਣੇ-ਆਪ ਰਿਕੁੈਸਟ ਹੈੱਡਰ ਪਾਰਸ ਕਰਦਾ ਹੈ, ਧੀਮੇ ਰਿਕੁੈਸਟ ਹੈੱਡਰ ਬਾਅਦ 'ਚ ਅੱਡੇ ਕੀਤੇ ਸਟ੍ਰੀਮਾਂ ਨੂੰ ਬਲੌਕ ਨਹੀਂ ਕਰਦੇ।
- ਜਦੋਂ ਪੂਰੀ ਨਹੀਂ ਪੜ੍ਹੀ ਰਿਕੁੈਸਟ ਬੋਡੀ ਜਾਂ ਰਿਸਪੋਂਸ ਬੋਡੀ ਫਿਰ ਕੀਤੀ ਜਾਂਦੀ ਹੈ, ਤਾਂ ਮੁਕਾਬਲੇਬਾਜ਼ ਨੂੰ `STOP_SENDING` ਭੇਜਿਆ ਜਾਂਦਾ ਹੈ, ਸਟ੍ਰੀਮ ਅਤੇ ਕਨੈਕਸ਼ਨ ਫਲੂ ਕੰਟਰੋਲ ਕੁਆਟਾ ਛੁਟਕਾਰਾ ਦਿੱਤਾ ਜਾਂਦਾ ਹੈ।
- `read_timeout` ਸਿਰਫ਼ ਇੱਕ-ਦਿਸ਼ਾਵੀਂ ਸਟ੍ਰੀਮ ਹੈਂਡਸ਼ੇਕ ਅਤੇ ਰਿਕੁੈਸਟ ਜਾਂ ਰਿਸਪੋਂਸ ਸਟ੍ਰੀਮ ਦੀ ਇੱਕ ਵਾਰੀ ਪੜ੍ਹਾਈ ਨੂੰ ਸੀਮਿਤ ਕਰਦਾ ਹੈ; ਬਣਾਈਆਂ ਗਈਆਂ ਕੰਟਰੋਲ ਸਟ੍ਰੀਮਾਂ ਅਤੇ QPACK ਸਟ੍ਰੀਮਾਂ ਲੰਬੇ ਸਮੇਂ ਚੁੱਪ ਰਹਿ ਸਕਦੀਆਂ ਹਨ, ਇਸ ਕਰਕੇ ਇਹ ਕਨੈਕਸ਼ਨ ਇਡਲ ਟਾਈਮਆਊਟ ਨਹੀਂ ਹੈ।
- `head_timeout` ਇੱਕ ਪੂਰੇ ਹੈੱਡਰ ਦੀ ਪਹਿਲੇ ਬਾਈਟ ਦੀ ਇੰਤਜ਼ਾਰ ਸਮੇਤ ਪੜ੍ਹਾਈ ਸ਼ੁਰੂ ਹੋਣ ਤੋਂ ਫੀਲਡ ਡੀਕੋਡਿੰਗ ਮੁਕੰਮਲ ਹੋਣ ਤੱਕ ਦੇ ਕੁੱਲ ਸਮੇਂ ਨੂੰ ਸੀਮਿਤ ਕਰਦਾ ਹੈ, QPACK ਬਲੌਕਿੰਗ ਇੰਤਜ਼ਾਰ ਸਮੇਤ; ਧੀਮੇ ਜਾਂ ਬਲੌਕਡ ਹੈੱਡਰ ਹੈੱਡਰ ਟਾਸਕ ਨੂੰ ਲੰਬੇ ਸਮੇਂ ਤੱਕ ਧਾਮਾ ਨਹੀਂ ਰੱਖਦੇ; body ਪੜ੍ਹਾਈ ਅਜੇ ਵੀ ਸਿਰਫ਼ `read_timeout` ਦਾ ਬੰਦੀ ਹੈ।
- ਰਿਸਪੋਂਸ ਲੇਖ ਅਗਲੇ ਚੁਣਕ ਦੀ ਇੰਤਜ਼ਾਰ ਕਰਦੇ ਹੋਏ ਮੁਕਾਬਲੇਬਾਜ਼ ਦੇ `STOP_SENDING` ਦੀ ਵੀ ਨਿਗਰਾਨੀ ਕਰਦਾ ਹੈ, ਸਟ੍ਰੀਮ ਕੈਂਸਲ ਹੋਣ 'ਤੇ ਤੁਰੰਤ ਪ੍ਰੋਡਿਊਸਰ ਨੂੰ ਜਾਗ੍ਹਾ ਕਰਕੇ ਬਾਹਰ ਕੱਢਦਾ ਹੈ।
- ਰਿਕੁੈਸਟ ਹੈੱਡਰ RFC 9114 ਅਨੁਸਾਰ ਜਾਂਚੇ ਜਾਂਦੇ ਹਨ: ਹੈੱਡਰ ਨਾਮ ਛੋਟੇ ਅੱਖਰ 'ਚ ਹੋਣੇ ਚਾਹੀਦੇ ਹਨ, ਫੀਲਡ ਮੁੱਲ SP ਜਾਂ HTAB ਨਾਲ ਸ਼ੁਰੂ ਜਾਂ ਖ਼ਤਮ ਨਹੀਂ ਹੋ ਸਕਦੇ, ਡਿਸ਼ੋਡਰ ਸਾਧਾਰਣ ਫੀਲਡਾਂ ਤੋਂ ਪਹਿਲਾਂ ਹੋਣੇ ਚਾਹੀਦੇ ਹਨ, ਡਿਸ਼ੋਡਰ ਦੁਹਰਾਏ ਨਹੀਂ ਜਾ ਸਕਦੇ, ਹੈਡ-ਟੂ-ਹੈਡ ਫੀਲਡ ਪ੍ਰੋਹਿਤ ਹਨ, ਅਤੇ `content-length` ਦੀ ਜਾਂਚ ਕੀਤੀ ਜਾਂਦੀ ਹੈ।

## ਵਰਤੋਂ

ਪੂਰਾ ਚੱਲਣ-ਯੋਗ ਉਦਾਹਰਣ `examples/echo.rs` 'ਚ ਹੈ: ਇਹ ਸੈਲਫ਼-ਸਾਈਨਡ QUIC ਐਂਡਪਾਈਂਟ ਸ਼ੁਰੂ ਕਰਦਾ ਹੈ, ਇੱਕ ਰਿਕੁੈਸਟ ਦਾ ਹੱਲ ਕਰਦਾ ਹੈ ਅਤੇ ਰਿਸਪੋਂਸ ਛਾਪਦਾ ਹੈ।

ਸਰਵਰ QUIC ਹੈਂਡਸ਼ੇਕ ਮੁਕੰਮਲ ਹੋਣ ਤੋਂ ਬਾਅਦ:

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

ਕਲਾਇੰਟ:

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

QUIC ਦੇ TLS ਕਨਫਿਗਰੇਸ਼ਨ 'ਚ `alpn_protocols` 'ਚ `hio_h3::ALPN_H3` ਜ਼ਰੂਰ ਸ਼ਾਮਲ ਹੋਣਾ ਚਾਹੀਦਾ ਹੈ।

## ਇੰਟਰਫੇਸ

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`।
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`।
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`।
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`।
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`।
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`।
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`।
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`।
- `H3Setting`: ਮੁਕਾਬਲੇਬਾਜ਼ ਦੇ `SETTINGS` ਫ੍ਰੇਮ 'ਚਲੇ ਸੈਟਿੰਗਾਂ।
- `QpackEncoder` ਅਤੇ `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`।
- `DynTable`, `STATIC_TABLE` ਅਤੇ `static_entry`: ਡਾਇਨਾਮਿਕ ਟੇਬਲ ਅਤੇ RFC ਸਟੈਟਿਕ ਐਂਟਰੀ।
- `HeaderField`、`RequestHead`、`ResponseHead` ਅਤੇ `validate_field`：ਡੀਕੋਡ ਕੀਤੇ ਹੈੱਡਰ ਪ੍ਰਕਾਰਾਂ ਅਤੇ ਫੀਲਡ ਸਿੰਟੈਕਸ ਦੀ ਜਾਂਚ।
- `response_from_field` ਅਤੇ `trailer_from_field`: ਰਿਸਪਾਂਸ ਹੈਡਰ ਸੈਗਮੈਂਟ ਅਤੇ ਟ੍ਰੇਲਰ ਸੈਗਮੈਂਟ ਨੂੰ ਪਾਰਸ ਕਰਦੇ ਹਨ; ਹਰ ਫੀਲਡ ’ਤੇ ਵਿਆਕਰਣਿਕ ਸਕੈਨ ਸਿਰਫ਼ ਇੱਕ ਵਾਰ ਕੀਤਾ ਜਾਂਦਾ ਹੈ, ਅਤੇ `content-length` ਨੂੰ ਵੀ ਉਸੇ ਸਕੈਨ ਦੌਰਾਨ ਪਾਰਸ ਕੀਤਾ ਜਾਂਦਾ ਹੈ।
- `Error`、`Result`、`code` ਅਤੇ `ALPN_H3`：ਤਰੁੱਟੀ ਪ੍ਰਕਾਰ ਅਤੇ ਪ੍ਰੋਟੋਕੋਲ ਸਥਿਰਾਂਕ।
