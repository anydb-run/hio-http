[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ಇಂಗ್ಲಿಷ್](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ಚೀನೀ ಸರಳೀಕೃತ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio ಕ್ಲೈಂಟ್ ಮತ್ತು ಸರ್ವರ್‌ಗಳು ಹಂಚಿಕೊಳ್ಳುವ HTTP/2 ಲೈನ್-ಫಾರ್ಮ್ಯಾಟ್ ಪ್ರಿಮಿಟಿವ್‌ಗಳು.

ಇದು ಎರಡೂ ಪಕ್ಷಗಳು ಒಂದೇ ರೀತಿಯಲ್ಲಿ ಇರಬೇಕಾದ ಭಾಗಗಳನ್ನು ಒಟ್ಟಿಗೆ ಇಡುತ್ತದೆ: RFC 7541 HPACK, RFC 9113 ಫ್ರೇಮ್ ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್ ಮತ್ತು ಸಿಂಗಲ್-ಕೋರ್‌ನ ಜನರೇಷನ್ ಬ್ರಾಡ್‌ಕಾಸ್ಟ್ ಗೇಟ್. ಬಫರ್‌ಗಳಿಗೆ ಏಕೀಕೃತವಾಗಿ `hio_buf::LocalBuf` ಅನ್ನು ಬಳಸಲಾಗುತ್ತದೆ; ಡಿಕೋಡ್ ಮಾಡಿದ ಫೀಲ್ಡ್‌ಗಳು ಮತ್ತು ಫ್ರೇಮ್ ಪೇಲೋಡ್‌ಗಳು ಟ್ರಾನ್ಸ್‌ಮಿಷನ್ ರೀಡ್ ವಿಂಡೋವನ್ನು ಸೂಚಿಸುತ್ತವೆ, ಇನ್ನು ಮುಂದೆ ಪ್ರತಿಲಿಪಿ ಮಾಡುವುದಿಲ್ಲ. ಮಾಡ್ಯೂಲ್‌ಗಳು ಪರಸ್ಪರ ಸ್ವತಂತ್ರವಾಗಿದ್ದು, ಕರೆ ಮಾಡುವವರು ಅಗತ್ಯವಿರುವ ಭಾಗಗಳನ್ನು ಮಾತ್ರ ಸೇರಿಸುತ್ತಾರೆ.

## ಮುಖ್ಯ ವೈಶಿಷ್ಟ್ಯಗಳು

- HPACK ಸ್ಥಿರ ಸಾರಣಿಯನ್ನು ಕಂಪೈಲ್ ಸಮಯದಲ್ಲಿ ರಚಿಸಲಾಗುತ್ತದೆ; ಆಗಾಗ ಬಳಸುವ ಫೀಲ್ಡ್‌ಗಳ ಎನ್‌ಕೋಡಿಂಗ್‌ಗೆ ಒಮ್ಮೆ ಮಾತ್ರ ಟೇಬಲ್ ಹುಡುಕಾಟ ಮತ್ತು ಹೊಂದಾಣಿಕೆ ಅಗತ್ಯವಿದೆ—ಸ್ಕ್ಯಾನಿಂಗ್ ಅಥವಾ ಅಲೋಕೇಷನ್ ಇರುವುದಿಲ್ಲ.
- Huffman ಸಾರಣಿಯು `hio_http_base` ನಿಂದ ಬರುತ್ತದೆ; ಡಿಕೋಡಿಂಗ್‌ನಲ್ಲಿ 12-ಬಿಟ್ ವೇಗದ ಸಾರಣಿಯಿಂದ ಒಮ್ಮೆಯಲ್ಲೇ ಒಂದು ಅಥವಾ ಎರಡು ಸಂಕೇತಗಳನ್ನು ಬಿಡಿಸಲಾಗುತ್ತದೆ, ಉದ್ದನೆಯ ಕೋಡ್‌ಗಳಿಗೆ ನಿಯಮಾನುಸಾರ ಅಕ್ಷರ-ಅಕ್ಷರ ಡಿಕೋಡಿಂಗ್‌ಗೆ ಹಿಂದಿರುಗಲಾಗುತ್ತದೆ; ಪ್ಯಾಡಿಂಗ್ ಬಿಟ್‌ಗಳು, ಒಳಗೊಂಡಿರುವ EOS ಮತ್ತು ವಿಸ್ತರಣೆಯ ಮಿತಿಗಳನ್ನು ಪರಿಶೀಲಿಸಲಾಗುತ್ತದೆ.
- ಡೈನಾಮಿಕ್ ಸಾರಣಿಯು ಎಂಟ್ರಿ ಬೈಟ್‌ಗಳನ್ನು ಒಂದೇ `LocalBufMut` ನಲ್ಲಿ ಕೇಂದ್ರೀಕರಿಸುತ್ತದೆ; ಡಿಸ್ಕ್ರಿಪ್ಟರ್‌ಗಳಿಗಾಗಿ ಮಾತ್ರ ವೃತ್ತಾಕಾರದ ಸೂಚ್ಯಂಕವನ್ನು ನಿರ್ವಹಿಸುತ್ತದೆ; ಹೆಸರಿನ ಹ್ಯಾಶ್ ಚೈನ್‌ನಿಂದ ನಿಖರ ಹೊಂದಾಣಿಕೆ ಮತ್ತು ಹೆಸರು-ಮಾತ್ರ ಹೊಂದಾಣಿಕೆ ಎರಡಕ್ಕೂ ಒಮ್ಮೆ ಮಾತ್ರ ಪರಿಭ್ರಮಣೆ ಅಗತ್ಯವಾಗುತ್ತದೆ.
- ಡಿಕೋಡರ್‌ನು ಕರೆ ಮಾಡುವವರ ಮಿತಿಯನ್ನು ದಾಟಿದರೂ ಸಂಪೂರ್ಣ ಹೆಡರ್ ಬ್ಲಾಕ್‌ನ್ನು ಸೇವಿಸುತ್ತದೆ, ಇದರಿಂದ ಹಂಚಿಕೊಂಡ ಡೈನಾಮಿಕ್ ಸಾರಣಿ ಎದುರಿನ ಪಕ್ಷದೊಂದಿಗೆ ಸಮಕಾಲೀನವಾಗಿರುತ್ತದೆ; ಮಿತಿ ದಾಟಿದರೆ ಸಂಬಂಧಿತ ಸ್ಟ್ರೀಮ್ ಮಾತ್ರ ವಿಫಲವಾಗುತ್ತದೆ.
- ಫ್ರೇಮ್ ರೀಡರ್‌ನು ಅದೇ ರೀಡ್ ವಿಂಡೋವನ್ನು ಮರುಬಳಕೆ ಮಾಡುತ್ತದೆ; ಪೂರ್ಣ ಫ್ರೇಮ್‌ಗಳನ್ನು ನೇರವಾಗಿ ವಿಂಡೋ ವ್ಯೂಗಳಾಗಿ ವಿಭಜಿಸಲಾಗುತ್ತದೆ, ಚಿಕ್ಕ ಫ್ರೇಮ್‌ಗಳು ರೀಡ್ ಸಂಖ್ಯೆಯನ್ನು ಹೆಚ್ಚಿಸುವುದಿಲ್ಲ ಅಥವಾ ಪ್ರತ್ಯೇಕ ಅಲೋಕೇಷನ್ ಮಾಡುವುದಿಲ್ಲ.
- ಜನರೇಷನ್ ಬ್ರಾಡ್‌ಕಾಸ್ಟ್ ಗೇಟ್ `Cell<u64>` ಬಳಸಿ ಜನರೇಷನ್ ಅನ್ನು ದಾಖಲಿಸುತ್ತದೆ; ಕಾಯುವವರು ಮೊದಲು ಜನರೇಷನ್ ಅನ್ನು ಬದಲಾಯಿಸಿ ನಂತರ ನೋಂದಾಯಿಸುತ್ತಾರೆ, ಪರಿಶೀಲನೆ ಮತ್ತು ನೋಂದಣಿಯ ನಡುವೆ ಸಂಭವಿಸುವ ಸ್ಥಿತಿ ಬದಲಾವಣೆಗಳು ವೇಕ್‌ಅಪ್‌ಗಳನ್ನು ಕಳೆದುಕೊಳ್ಳುವುದಿಲ್ಲ.
- ಪ್ರತಿ ಬಾರಿ ಕಾಯುವಾಗ ಪ್ರತ್ಯೇಕ ನೋಡ್ ಅನ್ನು ಹೊಂದಿರುತ್ತದೆ; ಒಂದೇ ಟಾಸ್ಕ್ ವೇಕ್‌ಅಪರ್ ಅನ್ನು ಹಂಚಿಕೊಳ್ಳುವ ಹಲವು ಕಾಯುವಿಕೆಗಳು ಪರಸ್ಪರ ವೇಕ್‌ಅಪ್ ಅಥವಾ ರದ್ದುಪಡಿಸುವುದಿಲ್ಲ.
- `hio_buf`, `hio_sync` ಮತ್ತು `hio_trait` ಮಾತ್ರ ಅವಲಂಬಿಸುತ್ತದೆ; ನಿರ್ದಿಷ್ಟ ಟ್ರಾನ್ಸ್‌ಮಿಷನ್ ಅಥವಾ ಇವೆಂಟ್ ಲೂಪ್‌ಗೆ ಬಂಧಿತವಾಗಿರುವುದಿಲ್ಲ.

## ಬಳಕೆ

ಮೂರು ಮಾಡ್ಯೂಲ್‌ಗಳನ್ನು ಪ್ರತ್ಯೇಕವಾಗಿ ಸೇರಿಸಬಹುದು. ಒಂದು ಫ್ರೇಮ್ ಅನ್ನು ಓದುವುದು:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ಎಂಬುದು ಯಾವುದೇ AsyncReadRent ಟ್ರಾನ್ಸ್‌ಮಿಷನ್ ಆಗಿದೆ.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ಮತ್ತು frame.payload
}
```

ಅನುರೋಧ ಹೆಡರ್ ಬ್ಲಾಕ್ ಅನ್ನು ಡಿಕೋಡ್ ಮಾಡುವುದು:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ಎಂಬುದು ಸಂಪೂರ್ಣ ಹೆಡರ್ ಬ್ಲಾಕ್ LocalBuf ಆಗಿದೆ.
let mut dec = HpackDecoder::new();
// max_list_size ಎಂಬುದು RFC 9113 6.5.2 ರ header list size ಆಗಿದೆ.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ಮತ್ತು field.val ಗಳು LocalBuf ವ್ಯೂಗಳಾಗಿವೆ.
  }
}
```

ಒಂದು ಫೀಲ್ಡ್ ಅನ್ನು ಎನ್‌ಕೋಡ್ ಮಾಡುವುದು:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

ಹಂಚಿಕೊಂಡ ಸ್ಥಿತಿ ಬದಲಾವಣೆಗಾಗಿ ಕಾಯುವುದು:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ಇಂಟರ್‌ಫೇಸ್‌ಗಳು

- `frame`: `Frame` ಮತ್ತು `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ಹಾಗೆಯೇ ಫ್ರೇಮ್ ವಿಧಗಳು, ಫ್ಲ್ಯಾಗ್‌ಗಳು, ದೋಷ ಕೋಡ್‌ಗಳು, ಸೆಟ್ಟಿಂಗ್ ಗುರುತುಗಳು ಮತ್ತು ಗಾತ್ರದ ಸ್ಥಿರಾಂಕಗಳು.
- `head`：`PendingHead`、`HeadFragErr` ಮತ್ತು `MAX_EMPTY_FRAG` — ಬೈಟ್ ಮಿತಿ ಮತ್ತು ಖಾಲಿ ಫ್ರೇಮ್ ಬಜೆಟ್ ಪ್ರಕಾರ, `CONTINUATION` ರಾಂಧ್ರವಾಗಿ ಹಬ್ಬಿರುವ ಹೆಡರ್ ಬ್ಲಾಕ್‌ಗಳನ್ನು ಹೆಚ್ಚಳವಾಗಿ ಸಂಯೋಜಿಸುತ್ತದೆ.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ಮತ್ತು `ENTRY_OVERHEAD`, ಟ್ರೇಲರ್ ಪರಿಶೀಲನೆ `trailer_ok`, Huffman ಎನ್‌ಕೋಡಿಂಗ್/ಡಿಕೋಡಿಂಗ್‌ಗಳನ್ನು `hio_http_base` ನಿಂದ ಮರುರಫಾರ್ಡ್ ಮಾಡಲಾಗಿದೆ: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ಮತ್ತು `wait`.
- `mux`：ಕ್ಲೈಂಟ್ ಮತ್ತು ಸರ್ವರ್‌ರ ನಡುವೆ ಹಂಚಿಕೊಳ್ಳುವ ಕನೆಕ್ಷನ್ ಮಲ್ಟಿಪ್ಲೆಕ್ಸಿಂಗ್ ಸ್ಟೇಟ್ ಮೆಷಿನ್（`conn::{Conn, Slot, Role, Fail}`）、ಸ್ವೀಕಾರ ವಿಂಡೋ ಮತ್ತು ಕ್ರೆಡಿಟ್ ಮಾಪನ（`flow::{ConnFlow, StreamFlow}`）、ಸ್ಟ್ರೀಮ್ ಗುರುತು ಸ್ಥಳ（`id::StreamId`）、ಹೊರಹರಿವಿನ ಫ್ರೇಮ್ ಕ್ಯೂ（`out::{Out, MAX_PENDING_CTRL}`）、ಸಮೂಹ ಬರಹ ಕಾರ್ಯಗಳು（`pump::{Writer, write_pump}`，`Unsupported` ಗೆ ಸ್ವಯಂಚಾಲಿತ ಕ್ರಮಬದ್ಧ ಹಿಂದಿರಿಸುವಿಕೆ ಬೆಂಬಲಿತ）ಮತ್ತು ಸ್ಟ್ರೀಮ್ ನಿಯಂತ್ರಣದ ಮುಖ್ಯ ಭಾಗ ಕಳುಹಿಕೆ（`send::{Env, SendSlot, SendEnd, send_body}`).
