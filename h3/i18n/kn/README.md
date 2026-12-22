# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ಸಾರಣೆ ಪದರದ ಆಧಾರದ ಮೇಲೆ ಅನುಷ್ಠಾನಗೊಳಿಸಲಾದ HTTP/3 ಮತ್ತು QPACK.

crate ಅನುಷ್ಠಾನಗೊಳಿಸುತ್ತದೆ RFC 9114ರ ಫ್ರೇಮ್‌ಗಳು, ನಿಯಂತ್ರಣ ಪ್ರವಾಹಗಳು ಮತ್ತು ದ್ವಿಮುಖ ಅನುರೋಧ ಪ್ರವಾಹಗಳು, ಜೊತೆಗೆ RFC 9204 QPACKರ ಸ್ಥಿರ ಕೋಷ್ಟಕ ಮತ್ತು ಒಂದೇ ಸಂಪರ್ಕದೊಳಗಿನ ಎಲ್ಲ ಅನುರೋಧಗಳು ಹಂಚಿಕೊಳ್ಳುವ ಮಿತಿತ ಡೈನಾಮಿಕ್ ಕೋಷ್ಟಕ. ಪ್ರತಿ ಸಂಪರ್ಕವು ಒಂದೇ QUIC ಸಂಪರ್ಕವನ್ನು ಮಾತ್ರ ಆಕ್ರಮಿಸುತ್ತದೆ; ಎಲ್ಲ ಪ್ರವಾಹಗಳು ತಮ್ಮ ಸ್ವಂತ ಕೋರ್‌ನಲ್ಲೇ ಉಳಿಯುತ್ತವೆ; ಅನುರೋಧದ ಮಾರ್ಗದಲ್ಲಿ `Arc`, ಲಾಕ್‌ಗಳು, `dyn` ಆಬ್ಜೆಕ್ಟ್‌ಗಳು ಅಥವಾ ಬಾಕ್ಸ್ ಮಾಡಿದ futureಗಳಿಲ್ಲ.

## ಕಾರ್ಯಕ್ಷಮತೆ ಮೌಲ್ಯಮಾಪನ

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)ರ ಡ್ಯುಯಲ್-ಸ್ಟ್ಯಾಕ್ ಸರ್ವರದ ಮೂಲಕ ಅಂತ್ಯದಿಂದ ಅಂತ್ಯಕ್ಕೆ ಹೋಲಿಕೆ. ಸ್ಥಳೀಯ ಯಂತ್ರದಲ್ಲಿ ನಡೆಸಲಾಗಿದೆ; ಟರ್ಮಿನಲ್‌ನಲ್ಲಿರುವ ಮೌಲ್ಯಗಳೆಲ್ಲವೂ ನೈಜ ಮಾಪನ:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ಪ್ರಮುಖ ವೈಶಿಷ್ಟ್ಯಗಳು

- RFC 9114ರ `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` ಮತ್ತು `MAX_PUSH_ID` ಫ್ರೇಮ್‌ಗಳನ್ನು ಅನುಷ್ಠಾನಗೊಳಿಸುತ್ತದೆ.
- ನಿಯಂತ್ರಣ ಪ್ರವಾಹದ ಮೊದಲ ಫ್ರೇಮ್ `SETTINGS` ಆಗಿರಲೇಬೇಕು; ಪುನರಾವರ್ತಿತ ಪ್ರಮುಖ ಏಕಮುಖ ಪ್ರವಾಹಗಳನ್ನು ನಿರಾಕರಿಸಲಾಗುತ್ತದೆ ಮತ್ತು `GOAWAY`ನಲ್ಲಿರುವ ಪ್ರವಾಹ ಸಂಖ್ಯೆಯ ಆಧಾರದ ಮೇಲೆ ಹೊಸ ಅನುರೋಧಗಳನ್ನು ನಿರಾಕರಿಸಲಾಗುತ್ತದೆ.
- ಕ್ಲೈಂಟ್ ಎಂದಿಗೂ `MAX_PUSH_ID` ಅನ್ನು ಘೋಷಿಸುವುದಿಲ್ಲ; `PUSH_PROMISE` ಅಥವಾ ಪುಶ್ ಪ್ರವಾಹವನ್ನು ಪಡೆದಾಗ ಸಂಪರ್ಕವನ್ನು `H3_ID_ERROR`ನೊಂದಿಗೆ ಮುಚ್ಚಲಾಗುತ್ತದೆ; ಸರ್ವರವು `PUSH_PROMISE` ಅನ್ನು ಪಡೆದರೂ `H3_FRAME_UNEXPECTED`ನೊಂದಿಗೆ ನಿರಾಕರಿಸುತ್ತದೆ.
- ಅಜ್ಞಾತ ಫ್ರೇಮ್ ಪ್ರಕಾರಗಳು, GREASE ಫ್ರೇಮ್ ಪ್ರಕಾರಗಳು ಮತ್ತು ಅಜ್ಞಾತ ಸೆಟ್ಟಿಂಗ್‌ಗಳನ್ನು ಸುರಕ್ಷಿತವಾಗಿ ನಿರ್ಲಕ್ಷಿಸಲಾಗುತ್ತದೆ; HTTP/2ಗೆ ಮೀಸಲಿಟ್ಟ ಫ್ರೇಮ್ ಸಂಖ್ಯೆಗಳನ್ನು `H3_FRAME_UNEXPECTED`ನೊಂದಿಗೆ ನಿರಾಕರಿಸಲಾಗುತ್ತದೆ.
- QPACK ಸ್ಥಿರ ಕೋಷ್ಟಕ, ಪೂರ್ವಪ್ರತ್ಯಯ ಪೂರ್ಣಾಂಕಗಳು, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ಮೂಲಕ ಹಂಚಿಕೊಳ್ಳಲಾದ Huffman ಸ್ಟ್ರಿಂಗ್‌ಗಳು, ಎನ್‌ಕೋಡರ್ ಮತ್ತು ಡಿಕೋಡರ್‌ನ ಏಕಮುಖ ಪ್ರವಾಹಗಳು, ಡೈನಾಮಿಕ್ ಕೋಷ್ಟಕದಲ್ಲಿ ಸೇರಿಸುವಿಕೆ, ನಕಲಿಸುವಿಕೆ, ವೃತ್ತಾಕಾರದ ತೆಗೆದುಹಾಕುವಿಕೆ, ಸೆಗ್ಮೆಂಟ್ ದೃಢೀಕರಣ, ಪ್ರವಾಹ ರದ್ದತಿ ಮತ್ತು ಸೇರಿಸುವಿಕೆ ಎಣಿಕೆಯ ಹೆಚ್ಚಳ. Huffman ಅಲ್ಲದ ಉದ್ದದ ಫೀಲ್ಡ್ ಹೆಸರುಗಳು ಮತ್ತು ಫೀಲ್ಡ್ ಮೌಲ್ಯಗಳನ್ನು HEADERS ಫ್ರೇಮ್ ಬಫರ್‌ಗೆ ನೇರವಾಗಿ ಉಲ್ಲೇಖಿಸಲಾಗುತ್ತದೆ; ಪ್ರತಿ ಫೀಲ್ಡ್ ಅನ್ನು ಪ್ರತ್ಯೇಕವಾಗಿ ನಕಲಿಸುವುದಿಲ್ಲ.
- ಫೀಲ್ಡ್ ಸೆಗ್ಮೆಂಟ್‌ಗೆ ಅಗತ್ಯವಾದ ಸೇರಿಸುವಿಕೆ ಎಣಿಕೆ ಇನ್ನೂ ತಲುಪದಿದ್ದರೆ, ಎದುರಿನ ಎನ್‌ಕೋಡರ್ ಪ್ರವಾಹವನ್ನು ಕಾಯಲಾಗುತ್ತದೆ; ಎಂಟ್ರಿ ತಲುಪಿದ ತಕ್ಷಣ ಅದನ್ನು ಡಿಕೋಡ್ ಮಾಡಲಾಗುತ್ತದೆ ಮತ್ತು ಈಗಾಗಲೇ ಘೋಷಿಸಲಾದ ಬ್ಲಾಕ್ ಆದ ಪ್ರವಾಹಗಳ ಗರಿಷ್ಠ ಮಿತಿಗೆ ಒಳಪಡುತ್ತದೆ.
- ಎನ್‌ಕೋಡರ್ ಸೆಗ್‌ಮೆಂಟ್ ಏಕಮತತೆಯೊಂದಿಗೆ ಸ್ವೀಕರಿಸಿದ ಇನ್‌ಸರ್ಷನ್ ಎಣಿಕೆಯನ್ನು ಮುಂದುವರಿಸುತ್ತದೆ, ಮತ್ತು ಆ ಎಣಿಕೆಗೆ ಸೇರಿಸಿದ ಡೈನಾಮಿಕ್ ಟೇಬಲ್ ಎಂಟ್ರಿ ವಿಂಡೋ ಖಾಲಿಯಾದ ನಂತರ ಡೈನಾಮಿಕ್ ಟೇಬಲ್‌ಗೆ ಇನ್‌ಸರ್ಷನ್ ಮಾಡುವುದನ್ನು ನಿಲ್ಲಿಸುತ್ತದೆ; Required Insert Count ಅನ್ನು ಎದುರಿನ ಪಕ್ಷವು ರ್ಯಾಪ್‌ಅರ್ೌಂಡ್ ಮೌಲ್ಯವೆಂದು ಓದುವುದಿಲ್ಲ.
- ಸರ್ವರ ಮತ್ತು ಕ್ಲೈಂಟ್ ಸಂಪರ್ಕ ಪ್ರಕಾರಗಳು ಅನುರೋಧ ಹೆಡರ್‌ಗಳು, ಸ್ಟ್ರೀಮ್ ಮಾಡಿದ ಅನುರೋಧ ಮೈದ, ಟ್ರೇಲರ್, ಸ್ಟ್ರೀಮ್ ಮಾಡಿದ ಪ್ರತಿಕ್ರಿಯೆಗಳು ಮತ್ತು `GOAWAY` ಅನ್ನು ಒದಗಿಸುತ್ತವೆ.
- ಸರ್ವರವು ಪ್ರತಿ ಅನುರೋಧ ಪ್ರವಾಹದ ಹೆಡರ್‌ಗಳನ್ನು ಪ್ರತ್ಯೇಕವಾಗಿ ಪಾರ್ಸ್ ಮಾಡುತ್ತದೆ; ನಿಧಾನ ಅನುರೋಧ ಹೆಡರ್‌ಗಳು ನಂತರ ಸ್ವೀಕರಿಸಲಾಗುವ ಪ್ರವಾಹಗಳಿಗೆ ಅಡ್ಡಿಯಾಗುವುದಿಲ್ಲ.
- ಇನ್ನೂ ಓದದ ಅನುರೋಧ ಮೈದ ಅಥವಾ ಪ್ರತಿಕ್ರಿಯೆ ಮೈದವನ್ನು ತ್ಯಜಿಸಿದಾಗ, ಎದುರಿನ ಕಡೆಗೆ `STOP_SENDING` ಕಳುಹಿಸಲಾಗುತ್ತದೆ ಮತ್ತು ಪ್ರವಾಹ ಸಹಿತ ಸಂಪರ್ಕದ ಪ್ರವಾಹ ನಿಯಂತ್ರಣ ಮಿತಿಯನ್ನು ಬಿಡುಗಡೆ ಮಾಡಲಾಗುತ್ತದೆ.
- `read_timeout` ಏಕಮುಖ ಪ್ರವಾಹದ ಹ್ಯಾಂಡ್‌ಶೇಕ್ ಮತ್ತು ಅನುರೋಧ ಅಥವಾ ಪ್ರತಿಕ್ರಿಯೆ ಪ್ರವಾಹದ ಒಂದು ಓದುವಿಕೆಗೆ ಮಾತ್ರ ಮಿತಿ ವಿಧಿಸುತ್ತದೆ; ಈಗಾಗಲೇ ಸ್ಥಾಪಿತವಾದ ನಿಯಂತ್ರಣ ಪ್ರವಾಹಗಳು ಮತ್ತು QPACK ಪ್ರವಾಹಗಳು ದೀರ್ಘಕಾಲ ನಿಷ್ಕ್ರಿಯವಾಗಿರಬಹುದು, ಆದ್ದರಿಂದ ಇದು ಸಂಪರ್ಕದ ನಿಷ್ಕ್ರಿಯತಾ ಟೈಮ್‌ಔಟ್ ಅಲ್ಲ.
- `head_timeout` ಒಂದು ಸಂಪೂರ್ಣ ಹೆಡರ್ ಅನ್ನು ಓದಲು ಆರಂಭಿಸಿದ ಕ್ಷಣದಿಂದ (ಮೊದಲ ಬೈಟ್‌ಗಾಗಿ ಕಾಯುವಿಕೆ ಸೇರಿದಂತೆ) ಫೀಲ್ಡ್ ಡಿಕೋಡಿಂಗ್ ಪೂರ್ಣಗೊಳ್ಳುವವರೆಗಿನ ಒಟ್ಟು ಅವಧಿಗೆ ಮಿತಿ ವಿಧಿಸುತ್ತದೆ; QPACK ಬ್ಲಾಕಿಂಗ್ ಕಾಯುವಿಕೆಯೂ ಸೇರಿದೆ; ನಿಧಾನ ಅಥವಾ ಬ್ಲಾಕ್ ಆಗಿರುವ ಹೆಡರ್‌ಗಳು ದೀರ್ಘಕಾಲ ಹೆಡರ್ ಕಾರ್ಯವನ್ನು ಆಕ್ರಮಿಸಿಕೊಳ್ಳುವುದಿಲ್ಲ; body ಓದುವಿಕೆಗೆ ಇನ್ನೂ `read_timeout` ಮಾತ್ರ ಅನ್ವಯಿಸುತ್ತದೆ.
- ಪ್ರತಿಕ್ರಿಯೆಯನ್ನು ಬರೆಯುವಾಗ, ಮುಂದಿನ ಚಂಕ್‌ಗಾಗಿ ಕಾಯುವ ಸಮಯದಲ್ಲಿ ಎದುರಿನ ಕಡೆಯ `STOP_SENDING` ಅನ್ನೂ ಏಕಕಾಲದಲ್ಲಿ ನಿರೀಕ್ಷಿಸಲಾಗುತ್ತದೆ; ಪ್ರವಾಹವನ್ನು ರದ್ದುಪಡಿಸಿದ ತಕ್ಷಣ ಪ್ರೊಡ್ಯೂಸರ್ ಅನ್ನು ಎಚ್ಚರಿಸಿ ಹೊರಡಿಸಲಾಗುತ್ತದೆ.
- ಅನುರೋಧ ಹೆಡರ್‌ಗಳನ್ನು RFC 9114 ಪ್ರಕಾರ ಪರಿಶೀಲಿಸಲಾಗುತ್ತದೆ: ಹೆಡರ್ ಹೆಸರುಗಳು ಅಕ್ಷರಶಃ ಚಿಕ್ಕ ಅಕ್ಷರಗಳಾಗಿರಬೇಕು, ಫೀಲ್ಡ್ ಮೌಲ್ಯಗಳು SP ಅಥವಾ HTABನಿಂದ ಆರಂಭವಾಗಬಾರದು ಅಥವಾ ಅದರೊಂದಿಗೆ ಮುಗಿಯಬಾರದು, ಪ್ಸ್ಯೂಡೋ-ಹೆಡರ್‌ಗಳು ಸಾಮಾನ್ಯ ಫೀಲ್ಡ್‌ಗಳಿಗಿಂತ ಮೊದಲು ಬರಬೇಕು, ಪ್ಸ್ಯೂಡೋ-ಹೆಡರ್‌ಗಳು ಪುನರಾವರ್ತಿತವಾಗಬಾರದು, ಹೋಪ್-ಬೈ-ಹೋಪ್ ಫೀಲ್ಡ್‌ಗಳು ನಿಷಿದ್ಧವಾಗಿವೆ ಮತ್ತು `content-length` ಅನ್ನು ಪರಿಶೀಲಿಸಲಾಗುತ್ತದೆ.

## ಬಳಕೆ

ಸಂಪೂರ್ಣವಾಗಿ ನಡೆಸಬಹುದಾದ ಉದಾಹರಣೆಗೆ `examples/echo.rs` ನೋಡಿ: ಇದು ಸ್ವಯಂ-ಹಸ್ತಾಕ್ಷರಿಸಿದ QUIC ಎಂಡ್‌ಪಾಯಿಂಟ್ ಅನ್ನು ಪ್ರಾರಂಭಿಸಿ, ಒಂದು ಅನುರೋಧವನ್ನು ಸಂಸ್ಕರಿಸಿ ಪ್ರತಿಕ್ರಿಯೆಯನ್ನು ಮುದ್ರಿಸುತ್ತದೆ.

QUIC ಹ್ಯಾಂಡ್‌ಶೇಕ್ ಪೂರ್ಣಗೊಂಡ ನಂತರ ಸರ್ವರವು:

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

ಕ್ಲೈಂಟ್:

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

QUICರ TLS ಕಾನ್ಫಿಗರೇಶನ್‌ನಲ್ಲಿ `alpn_protocols`ನಲ್ಲಿ `hio_h3::ALPN_H3` ಅನ್ನು ಪಟ್ಟಿಪಡಿಸಿರಬೇಕು.

## ಇಂಟರ್‌ಫೇಸ್‌ಗಳು

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: ಎದುರಿನ `SETTINGS` ಫ್ರೇಮ್‌ನಲ್ಲಿರುವ ಸೆಟ್ಟಿಂಗ್‌ಗಳು.
- `QpackEncoder` ಮತ್ತು `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ಮತ್ತು `static_entry`: ಡೈನಾಮಿಕ್ ಕೋಷ್ಟಕ ಮತ್ತು RFC ಸ್ಥಿರ ಎಂಟ್ರಿಗಳು.
- `HeaderField`、`RequestHead`、`ResponseHead` ಒಂದೂ `validate_field`: ಡಿಕೋಡ್ ಮಾಡಿದ ಹೆಡರ್ ಪ್ರಕಾರಗಳು ಮತ್ತು ಫೀಲ್ಡ್ ಸಿಂಟ್ಯಾಕ್ಸ್ ಪರಿಶೀಲನೆ.
- `response_from_field` ಮತ್ತು `trailer_from_field`: ಪ್ರತಿಕ್ರಿಯಾ ಹೆಡರ್ ಸೆಗ್‌ಮೆಂಟ್ ಮತ್ತು ಟ್ರೇಲರ್ ಸೆಗ್‌ಮೆಂಟ್‌ಗಳನ್ನು ಪಾರ್ಸ್ ಮಾಡುತ್ತವೆ; ಪ್ರತಿಯೊಂದು ಫೀಲ್ಡ್‌ಗೆ ಒಮ್ಮೆ ಮಾತ್ರ ವ್ಯಾಕರಣ ಸ್ಕ್ಯಾನ್ ಮಾಡಲಾಗುತ್ತದೆ, `content-length` ಅನ್ನು ಅದೇ ಸ್ಕ್ಯಾನ್‌ನಲ್ಲಿ ಪಾರ್ಸ್ ಮಾಡಲಾಗುತ್ತದೆ.
- `Error`、`Result`、`code` ಒಂದೂ `ALPN_H3`: ದೋಷ ಪ್ರಕಾರಗಳು ಮತ್ತು ಪ್ರೋಟೋಕಾಲ್ ಸ್ಥಿರಾಂಕಗಳು.
