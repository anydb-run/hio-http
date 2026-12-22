# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) பரிமாற்ற அடுக்கு அடிப்படையில் செயல்படுத்தப்பட்ட HTTP/3 மற்றும் QPACK.

இந்த crate, RFC 9114-இன் ஃபிரேம்க

## செயல்திறன் மதிப்பீடு

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) இன் இரு-ஸ்டேக் சேவையரைக் கொண்டு முனை-முனை ஒப்பீடு செய்யப்படுகிறது. உள்ளூரில் இயக்கப்பட்டு, முனையத்தில் காட்டப்படும் எண்கள் அனைத்தும் நடைமுறை அளவீடுகளாகும்:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## அடிப்படை அம்சங்கள்

- RFC 9114-இன் `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` மற்றும் `MAX_PUSH_ID` ஃபிரேம்களைச் செயல்படுத்துகிறது.
- கட்டுப்பாட்டு ஓட்டத்தின் முதல் ஃபிரேம் கட்டாயம் `SETTINGS` ஆக இருக்க வேண்டும்; மீண்டும் வருபவைகளைத் தவிர்த்து ஒருதிசை ஓட்டங்களை நிராகரிக்கிறது, மேலும் `GOAWAY`-இல் உள்ள ஓட்ட எண்களின் அடிப்படையில் புதிய கோரிக்கைகளை நிராகரிக்கிறது.
- வாடிக்கையாளர் ஒருபோதும் `MAX_PUSH_ID`-ஐ அறிவிக்காது; `PUSH_PROMISE` அல்லது தள்ளுபடி ஓட்டம் பெறப்பட்டால் `H3_ID_ERROR` மூலம் இணைப்பு மூடப்படுகிறது; சேவையகம் `PUSH_PROMISE` பெற்றாலும் `H3_FRAME_UNEXPECTED` மூலம் நிராகரிக்கிறது.
- தெரியாத ஃபிரேம் வகைகள், GREASE ஃபிரேம் வகைகள் மற்றும் தெரியாத அமைப்புகள் பாதுகாப்பாகப் புறக்கணிக்கப்படுகின்றன; HTTP/2-க்கு ஒதுக்கப்பட்ட ஃபிரேம் எண்கள் `H3_FRAME_UNEXPECTED` மூலம் நிராகரிக்கப்படுகின்றன.
- QPACK நிலையான அட்டவணை, முன்னொட்டு முழு எண்கள், [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) மூலம் பகிரப்படும் Huffman சரங்கள், குறியாக்கி மற்றும் விலக்கியின் ஒருதிசை ஓட்டங்கள், இயங்கி அட்டவணைச் செருகல், நகலெடுத்தல், வளைய விலக்கல், துண்டு உறுதிப்படுத்தல், ஓட்ட ரத்து மற்றும் செருகல் எண்ணிக்கை அதிகரிப்பு. Huffman அல்லாத நீண்ட களப்பெயர்களும் கள மதிப்புகளும் HEADERS ஃபிரேம் பஃபரை நேரடியாகக் குறிப்பிடுகின்றன; தனித்தனி களங்களாக மீண்டும் நகலெடுக்கப்படுவதில்லை.
- களத் துண்டுகளுக்குத் தேவையான செருகல் எண்ணிக்கை இன்னும் எட்டவில்லை என்றால், எதிர்த்தரப்பு குறியாக்கி ஓட்டத்தைக் காத்திருக்கிறது; பதிவுகள் வந்தவுடன் உடனடியாக விலக்கப்படுகின்றன, மேலும் ஏற்கனவே அறிவிக்கப்பட்ட தடைசெய்யப்பட்ட ஓட்டங்களின் உச்சவரம்பால் கட்டுப்படுத்தப்படுகின்றன.
- encoder துண்டுகள் உறுதிப்படுத்தப்படுவதோடு பெறப்பட்ட செரிப்பு எண்ணிக்கையை முன்னேற்றுகிறது; அந்த எண்ணிக்கையையும் டைனமிக் அட்டவணை நுழைவு ஜன்னலையும் சேர்த்து நிரம்பியதும், டைனமிக் அட்டவணையில் மேலும் செரிப்பதில்லை. Required Insert Count மறு தரப்பால் மீள் சுழற்சி மதிப்பாகப் படிக்கப்படாது.
- சேவையக மற்றும் வாடிக்கையாளர் இணைப்பு வகைகள் கோரிக்கைத் தலைப்புகள், ஓட்டுமுறை கோரிக்கை உடல்கள், trailer, ஓட்டுமுறை பதில்கள் மற்றும் `GOAWAY` ஆகியவற்றை வழங்குகின்றன.
- சேவையகம் ஒவ்வொரு கோரிக்கை ஓட்டத்திற்கும் தனித்து கோரிக்கைத் தலைப்புகளைப் பகுப்பாய்வு செய்கிறது; மெதுவான கோரிக்கைத் தலைப்புகள் பின்னர் ஏற்றுக்கொள்ளப்படும் ஓட்டங்களைத் தடுப்பதில்லை.
- முழுமையாகப் படிக்கப்படாத கோரிக்கை உடல் அல்லது பதில் உடல் கைவிடப்படும்போது, எதிர்த்தரப்புக்கு `STOP_SENDING` அனுப்பப்பட்டு, ஓட்ட மற்றும் இணைப்பு ஓட்டக் கட்டுப்பாட்டு ஒதுக்கீடு விடுவிக்கப்படுகிறது.
- `read_timeout` ஒருதிசை ஓட்டத் தொடக்க நடைமுறை மற்றும் கோரிக்கை அல்லது பதில் ஓட்டத்தின் ஒரே படிப்பை மட்டுமே கட்டுப்படுத்துகிறது; ஏற்கனவே நிறுவப்பட்ட கட்டுப்பாட்டு ஓட்டங்களும் QPACK ஓட்டங்களும் நீண்ட நேரம் அமைதியாக இருக்கலாம், எனவே இது இணைப்பு செயலற்ற காலவரம்பு அல்ல.
- `head_timeout` ஒரு முழு தலைப்பை படிக்கத் தொடங்கியதிலிருந்து (முதல் பைட்டுக்காகக் காத்திருப்பதும் உட்பட) களங்கள் விலக்கப்படும் வரையிலான மொத்த நேரத்தைக் கட்டுப்படுத்துகிறது; இதில் QPACK தடைக்காகக் காத்திருப்பதும் அடங்கும். மெதுவாகவோ அல்லது தடைபட்டோ உள்ள தலைப்புகள் நீண்ட நேரம் தலைப்புப் பணியைப் பிடித்திருக்காது; body படிப்பு இன்னும் `read_timeout` மூலம் மட்டுமே கட்டுப்படுத்தப்படுகிறது.
- பதில் எழுத்தில் அடுத்த துண்டுக்காகக் காத்திருக்கும்போது எதிர்த்தரப்பின் `STOP_SENDING`-ஐ ஒரே நேரத்தில் கண்காணிக்கப்படுகிறது; ஓட்டம் ரத்து செய்யப்பட்டால் உற்பத்தியாளர் உடனடியாக விழிப்பூட்டப்பட்டு வெளியேறுகிறார்.
- கோரிக்கைத் தலைப்புகள் RFC 9114-க்கு இணங்கச் சரிபார்க்கப்படுகின்றன: தலைப்புப் பெயர்கள் சிறிய எழுத்துகளில் இருக்க வேண்டும்; கள மதிப்புகள் SP அல்லது HTAB-ஆல் தொடங்கவோ முடியவோ கூடாது; புனைத் தலைப்புகள் வழக்கமான களங்களுக்கு முன் இருக்க வேண்டும்; புனைத் தலைப்புகள் மீண்டும் வரக்கூடாது; துணை வழிச்செலுத்தல் களங்கள் தடைசெய்யப்படுகின்றன; மேலும் `content-length` சரிபார்க்கப்படுகிறது.

## பயன்பாடு

முழுமையான இயக்கக்கூடிய எடுத்துக்காட்டு `examples/echo.rs`-இல் உள்ளது: இது தன்னிலைச் சான்றிதழ் QUIC இணைப்புப் புள்ளியைத் தொடங்கி, ஒரு கோரிக்கையைக் கையாண்டு பதிலை அச்சிடுகிறது.

QUIC தொடக்க நடைமுறை முடிந்த பிறகு சேவையகம்:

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

வாடிக்கையாளர்:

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

QUIC-இன் TLS அமைப்பில் `alpn_protocols`-ல் `hio_h3::ALPN_H3` இடம்பெற வேண்டும்.

## இடைமுகங்கள்

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: எதிர்த்தரப்பு `SETTINGS` ஃபிரேமில் உள்ள அமைப்புகள்.
- `QpackEncoder` மற்றும் `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` மற்றும் `static_entry`: இயங்கி அட்டவணை மற்றும் RFC நிலையான பதிவுகள்.
- `HeaderField`, `RequestHead`, `ResponseHead` மற்றும் `validate_field`: குறிவிலக்கப்பட்ட தலைப்பு வகைகள் மற்றும் புல இலக்கண சரிபார்ப்பு.
- `response_from_field` மற்றும் `trailer_from_field`: பதில் தலைப்புத் துண்டையும் டிரெய்லர் துண்டையும் பகுப்பாய்வு செய்கிறது; ஒவ்வொரு புலமும் ஒரே ஒரு முறை மட்டுமே இலக்கணப் பகுப்பாய்விற்கு உடவடையும், `content-length`-உமும் அதே பகுப்பாய்வில் பகுக்கப்படுகிறது.
- `Error`, `Result`, `code` மற்றும் `ALPN_H3`: பிழை வகைகள் மற்றும் நெறிமுறை மாறிலிகள்.
