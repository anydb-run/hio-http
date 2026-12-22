# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ප්‍රවාහන ස්තරය මත පදනම් වූ HTTP/3 සහ QPACK ක්‍රියාත්මක කිරීම.

මෙම crate මඟින් RFC 9114 හි ෆ්‍රේම්, පාලන ප්‍රවාහ සහ ද්විමාර්ගී ඉල්ලීම් ප්‍රවාහ, එමෙන්ම RFC 9204 QPACK හි ස්ථාවර වගුව සහ එකම සම්බන්ධතාවයක් තුළ සියලු ඉල්ලීම් එකට බෙදාගන්නා සීමිත ගතික වගුව ක්‍රියාත්මක කරයි. සෑම සම්බන්ධතාවයක්ම එක් QUIC සම්බන්ධතාවයක් පමණක් භාවිත කරන අතර, සියලු ප්‍රවාහ තම තමන් අයත් කෝර් මතම රඳවාගනී. ඉල්ලීම් මාර්ගය තුළ `Arc`, ලොකු, `dyn` ඔබ්ජෙක්ට් හෝ පැකේජ් කළ future කිසිවක් නොමැත.

## කාර්යසාධන ඇගයීම

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) හි ද්වි-ස්තර සර්වරය භාවිතයෙන් අන්තයෙන් අන්තයට සංසන්දනයක් සිදු කරනු ලැබේ. මෙය දේශීය යන්ත්‍රයේ ක්‍රියාත්මක කර ඇති අතර, ටර්මිනලයේ දැක්වෙන අගයන් සියල්ල ප්‍රායෝගිකව මැන බවට පත් කර ඇත:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ප්‍රධාන ලක්ෂණ

- RFC 9114 හි `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` සහ `MAX_PUSH_ID` ෆ්‍රේම් ක්‍රියාත්මක කරයි.
- පාලන ප්‍රවාහයේ පළමු ෆ්‍රේම් එක අනිවාර්යයෙන්ම `SETTINGS` විය යුතු අතර, ප්‍රතිවිරුද්ධ දිශාවකින් එන සමාන එක්දිශා ප්‍රවාහ ප්‍රතික්ෂේප කරයි. එමෙන්ම `GOAWAY` තුළ ඇති ප්‍රවාහ අංක අනුව නව ඉල්ලීම් ප්‍රතික්ෂේප කරයි.
- පාරිභෝගිකයා කිසිදා `MAX_PUSH_ID` ප්‍රකාශ නොකරයි; `PUSH_PROMISE` එකක් හෝ පුෂ් ප්‍රවාහයක් ලැබුණහොත් `H3_ID_ERROR` මඟින් සම්බන්ධතාවය වසා දමයි; සර්වරය `PUSH_PROMISE` එකක් ලැබුණද `H3_FRAME_UNEXPECTED` මඟින් එය ප්‍රතික්ෂේප කරයි.
- නොදන්නා ෆ්‍රේම් වර්ග, GREASE ෆ්‍රේම් වර්ග සහ නොදන්නා සැකසුම් ආරක්ෂිතව නොසලකා හරියි; HTTP/2 සඳහා වෙන් කර ඇති ෆ්‍රේම් අංක `H3_FRAME_UNEXPECTED` මඟින් ප්‍රතික්ෂේප කරයි.
- QPACK හි ස්ථාවර වගුව, පූර්වපද පූර්ණාංක, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) හරහා පොදුවේ භාවිත කරන Huffman පෙළ, කේතකය සහ විකේතකය සඳහා එක්දිශා ප්‍රවාහ, ගතික වගුවට ඇතුළත් කිරීම, පිටපත් කිරීම, වළලුකර ඉවත් කිරීම, කොටස් තහවුරු කිරීම, ප්‍රවාහ අවලංගු කිරීම සහ ඇතුළත් කිරීම් ගණන වැඩි කිරීම සිදු කරයි. Huffman නොවන දිගු ක්ෂේත්‍ර නාම සහ ක්ෂේත්‍ර අගයන් සෘජුවම HEADERS ෆ්‍රේම් බෆරයට යොමු කරන බැවින්, ක්ෂේත්‍රයෙන් ක්ෂේත්‍රයට පිටපත් කිරීම තවදුරටත් සිදු නොකෙරේ.
- ක්ෂේත්‍ර කොටසකට අවශ්‍ය ඇතුළත් කිරීම් ගණන තවමත් ලැබී නැති විට, අනෙක් පාර්ශ්වයේ කේතක ප්‍රවාහය බලා සිටිය හැක; ඇතුළත් කිරීම් ලැබුණු සැණින් ඒවා විකේතනය කරන අතර, දැනටමත් ප්‍රකාශ කර ඇති අවහිර ප්‍රවාහ සීමාවට යටත් වේ.
- එන්කෝඩරය කොටස් තහවුරුව අනුව ලබාගත් ඇතුළත් කිරීම් ගණන ඉදිරියට ගෙන යයි; එම ගණනට ගතික ටේබල් ඇතුළත් කිරීම් වින්ඩෝ එකතු කළ විට සම්පූර්ණ වුවහොත් ගතික ටේබලයට තවදුරටත් ඇතුළත් නොකරයි. Required Insert Count අනෙක් පාර්ශ්වය විසින් රැප්-ආරවුණු අගයක් ලෙස කියවනු නොලැබේ.
- සර්වර සහ පාරිභෝගික සම්බන්ධතා වර්ග මඟින් ඉල්ලීම් හෙඩර්, ප්‍රවාහගත ඉල්ලීම් ශරීර, trailer, ප්‍රවාහගත ප්‍රතිචාර සහ `GOAWAY` සපයයි.
- සර්වරය සෑම ඉල්ලීම් ප්‍රවාහයක් සඳහාම ඉල්ලීම් හෙඩර් වෙන් වෙන්ව විශ්ලේෂණය කරන බැවින්, මන්දගාමී හෙඩර් එකක් පසුව පිළිගන්නා ප්‍රවාහ අවහිර නොකරයි.
- සම්පූර්ණයෙන් කියවා නොගත් ඉල්ලීම් ශරීර හෝ ප්‍රතිචාර ශරීර ඉවත් කරන විට, අනෙක් පාර්ශ්වයට `STOP_SENDING` එකක් යවා ප්‍රවාහය සහ සම්බන්ධතාවයේ ප්‍රවාහ පාලන වෙන්කර දී ඇති ප්‍රමාණය නිදහස් කරයි.
- `read_timeout` යනු එක්දිශා ප්‍රවාහ හැන්ඩ්ෂේක් සහ ඉල්ලීම් හෝ ප්‍රතිචාර ප්‍රවාහයක එක් කියවීමක් පමණක් සීමා කරයි. දැනටමත් ස්ථාපිත පාලන ප්‍රවාහ සහ QPACK ප්‍රවාහ දිගු කාලයක් නිෂ්ශබ්දව පැවතිය හැකි බැවින්, එය සම්බන්ධතාවය නිෂ්ක්‍රිය වීමේ කාලසීමාවක් නොවේ.
- `head_timeout` යනු සම්පූර්ණ හෙඩරයක් කියවීම ආරම්භ වූ මොහොතේ සිට (පළමු බයට් එක බලා සිටින කාලය ඇතුළුව) ක්ෂේත්‍ර විකේතනය සම්පූර්ණ වන තෙක් ගතවන මුළු කාලය සීමා කරයි. මෙයට QPACK අවහිර වීමේ බලා සිටින කාලයද ඇතුළත් වේ; මන්දගාමී හෝ අවහිර වූ හෙඩර් එකක් දිගු කාලයක් හෙඩර් කාර්යය අල්ලා නොරඳවයි; body කියවීම තවමත් `read_timeout` විසින් පමණක් සීමා වේ.
- ප්‍රතිචාර ලිවීමේදී, ඊළඟ කොටස බලා සිටින අතරම අනෙක් පාර්ශ්වයේ `STOP_SENDING` එකද නිරීක්ෂණය කරයි; ප්‍රවාහය අවලංගු වූ විට නිෂ්පාදකයා වහාම අවදි කර එයින් පිටවීමට සලස්වයි.
- ඉල්ලීම් හෙඩර් RFC 9114 අනුව පරීක්ෂා කරනු ලැබේ: හෙඩර් නාම අවශ්‍යයෙන්ම කුඩා අකුරුවලින් යුක්ත විය යුතු අතර, ක්ෂේත්‍ර අගයන් SP හෝ HTAB වලින් ආරම්භ නොවිය යුතු අතර ඒවායින් අවසන් නොවිය යුතුය; ව්‍යාජ හෙඩර් සාමාන්‍ය ක්ෂේත්‍රවලට පෙර තැබිය යුතු අතර, ඒවා නැවත නැවත දැක්විය නොහැක; hop-by-hop ක්ෂේත්‍ර තහනම් වන අතර `content-length` ද පරීක්ෂා කරනු ලැබේ.

## භාවිතය

සම්පූර්ණයෙන් ක්‍රියාත්මක කළ හැකි උදාහරණය `examples/echo.rs` හි දැක්වේ: එය ස්වයං-අත්සන් කළ QUIC අන්තයක් ආරම්භ කර, එක් ඉල්ලීමක් සකසා ප්‍රතිචාරය මුද්‍රණය කරයි.

QUIC හැන්ඩ්ෂේක් එක සම්පූර්ණ වූ පසු සර්වරය:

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

පාරිභෝගිකයා:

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

QUIC හි TLS සැකසුම `alpn_protocols` තුළ `hio_h3::ALPN_H3` ඇතුළත් කර තිබිය යුතුය.

## අතුරුමුහුණත්

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: අනෙක් පාර්ශ්වයේ `SETTINGS` ෆ්‍රේමයේ ඇති සැකසුම්.
- `QpackEncoder` සහ `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` සහ `static_entry`: ගතික වගුව සහ RFC ස්ථාවර ඇතුළත් කිරීම්.
- `HeaderField`、`RequestHead`、`ResponseHead` සහ `validate_field`：විකේතනය කළ හෙඩර් වර්ග සහ ක්ෂේත්‍ර ව්‍යාකරණ සත්‍යාපනය.
- `response_from_field` සහ `trailer_from_field`: ප්‍රතිචාර හෙඩර් කොටස් සහ trailer කොටස් විශ්ලේෂණය කරයි. සෑම ෆීල්ඩයක්ම ව්‍යාකරණ ස්කෑන් එක් වරක් පමණක් කරන අතර, `content-length` ද එකම ස්කෑන් කිරීමේදී විශ්ලේෂණය කෙරේ.
- `Error`、`Result`、`code` සහ `ALPN_H3`：දෝෂ වර්ග සහ ප්‍රොටෝකෝල නියත.
