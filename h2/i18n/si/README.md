[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ඉංග්‍රීසි](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![සරල චීන](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio පාරිභෝගිකය සහ සේවාදායකය එක්ව භාවිත කරන HTTP/2 රේඛීය ආකෘති මූලික ක්‍රියා.

මෙය දෙපාර්ශ්වයම එකසේ පැවැත්විය යුතු කොටස් එකම තැනකට එක් කරයි: RFC 7541 HPACK, RFC 9113 ෆ්‍රේම් කේතනය/විකේතනය, සහ තනි-කෝරයක පරම්පරා ප්‍රචාරණ දොර. බෆර් සඳහා සාමාන්‍යයෙන් `hio_buf::LocalBuf` භාවිත කෙරෙන අතර, විකේතනය කළ ක්ෂේත්‍ර සහ ෆ්‍රේම් පාර්ශ්වික දත්ත සංවහන කියවීමේ කවුළුව දෙසට යොමු වන බැවින් තවදුරටත් පිටපත් කිරීමක් සිදු නොවේ. ඒකක එකිනෙකින් ස්වාධීන වන අතර, කැඳවුම්කරුට අවශ්‍ය කොටස් පමණක් ඇතුළත් කළ හැක.

## ප්‍රධාන ලක්ෂණ

- HPACK ස්ථිර වගුව සංකලන වේලාවේ ජනනය කෙරේ; නිතර භාවිත වන ක්ෂේත්‍ර කේතනය සඳහා වගුවෙන් එක් වරක් සෙවීම සහ ගැළපීම පමණක් ප්‍රමාණවත් වන අතර, ස්කෑන් කිරීමක් හෝ වෙන්කිරීමක් සිදු නොවේ.
- Huffman වගුව `hio_http_base` වෙතින් ලැබේ; විකේතනයේදී 12-බිටු වේග වගුව භාවිතයෙන් එක් වරක් සංකේතයක් හෝ දෙකක් විකේතනය කෙරෙන අතර, දිගු කේත සඳහා ප්‍රමිතියට අනුව බිටුවෙන් බිටුව විකේතනය කිරීමට පසුබසිය හැක. පුරවන බිටු, ඇතුළත් EOS සහ විස්තාරණ උපරිම සීමා සියල්ල පරීක්ෂා කෙරේ.
- දායික වගුවේ ඇතුළත්කරණ බයිට් එකම `LocalBufMut` බෆරයකට එක්රැස් කරන අතර, විස්තරකය සඳහා වෘත්තාකාර දර්ශකයක් පමණක් පවත්වාගෙන යයි. නාම හැෂ් දාමය හේතුවෙන් නිශ්චිත ගැළපීම සහ නාමය පමණක් සලකා බලන ගැළපීම දෙකම එක් සංචාරයකින් සම්පූර්ණ කළ හැක.
- විකේතකය කැඳවුම්කරුගේ උපරිම සීමාව ඉක්මවා ගියත් සම්පූර්ණ හෙඩර් කොටස පරිභෝජනය කරයි; එමඟින් බෙදාගත් දායික වගුව විරුද්ධ පාර්ශ්වය සමඟ සමකාලීනව පවත්වාගෙන යනු ලැබේ. සීමාව ඉක්මවීමෙන් අදාළ ප්‍රවාහය පමණක් අසාර්ථක වේ.
- ෆ්‍රේම් කියවන්නා එකම කියවීමේ කවුළුව නැවත භාවිත කරයි. සම්පූර්ණ ෆ්‍රේම් කෙළින්ම කවුළු දර්ශනවලට කොටස් කෙරෙන අතර, කුඩා ෆ්‍රේම් සඳහා කියවීම් සංඛ්‍යාව වැඩි නොකරන අතර වෙනම වෙන්කිරීමක් ද සිදු නොකෙරේ.
- පරම්පරා ප්‍රචාරණ දොර `Cell<u64>` භාවිතයෙන් පරම්පරා අගය සටහන් කරයි. බලා සිටින්නා පළමුව පරම්පරා අගය යාවත්කාලීන කර පසුව ලියාපදිංචි වන බැවින්, පරීක්ෂාව සහ ලියාපදිංචිය අතර සිදුවන තත්ත්ව වෙනස්කම් නිසා අවදි කිරීම අහිමි නොවේ.
- සෑම බලා සිටීමකටම ස්වාධීන නෝඩයක් තිබෙන අතර, එකම කාර්ය අවදිකරු බෙදාගන්නා බලා සිටින්නන් එකිනෙකාට අවදි නොවේ හෝ අවලංගු නොකෙරේ.
- `hio_buf`, `hio_sync` සහ `hio_trait` පමණක් මත රඳා පවතින අතර, නිශ්චිත සංවහන පද්ධතියකට හෝ සිදුවීම් රථවලට බැඳී නොසිටී.

## භාවිතය

මෙම ඒකක තුනෙන් එක එක වෙනම ඇතුළත් කළ හැක. ෆ්‍රේමයක් කියවීම:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx යනු ඕනෑම AsyncReadRent සංවහන විශයයකි.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id සහ frame.payload
}
```

අයදුම් හෙඩර් කොටස විකේතනය කිරීම:

```rust
use hio_h2::hpack::HpackDecoder;

// raw යනු සම්පූර්ණ හෙඩර් කොටසේ LocalBuf බෆරයයි.
let mut dec = HpackDecoder::new();
// max_list_size යනු RFC 9113 6.5.2 හි header list size වේ.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name සහ field.val යනු LocalBuf දර්ශන වේ.
  }
}
```

ක්ෂේත්‍රයක් කේතනය කිරීම:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

බෙදාගත් තත්ත්ව වෙනසක් බලා සිටීම:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## අතුරුමුහුණත්

- `frame`: `Frame` සහ `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` සහ ෆ්‍රේම් වර්ග, සංඥා, දෝෂ කේත, සැකසුම් හැඳුනුම් සහ ප්‍රමාණ නියත.
- `head`：`PendingHead`、`HeadFragErr` සහ `MAX_EMPTY_FRAG` — බයිට් උපරිම සහ හිස් ෆ්‍රේම් බජට් අනුව `CONTINUATION` හරහා හෙඩර් බ්ලොක් පරිමාණයෙන් එකතු කරයි.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` සහ `ENTRY_OVERHEAD`, පසුකොටස් පරීක්ෂාව `trailer_ok`, සහ `hio_http_base` වෙතින් නැවත ආනයනය කරන Huffman කේතනය/විකේතනය: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` සහ `wait`.
- `mux`：පාරිභෝගික සහ සේවාදායක දෙපැත්තටම පොදු සම්බන්ධතා බහුපථකරණ තත්ත්ව යන්ත්‍රය (`conn::{Conn, Slot, Role, Fail}`), පිළිගැනීමේ ජනේලය සහ ක්‍රෙඩිට් මිනුම (`flow::{ConnFlow, StreamFlow}`), ප්‍රවාහ හැඳුනුම් අවකාශය (`id::StreamId`), පිටපත් ෆ්‍රේම් පෝලිම (`out::{Out, MAX_PENDING_CTRL}`), සමූහ ලිවීමේ කාර්යයන් (`pump::{Writer, write_pump}`, `Unsupported` ස්වයංක්‍රීය වර්තාවාහිත පසුබැසීමට සහායයි) සහ ප්‍රවාහ පාලන ශරීර යැවීම (`send::{Env, SendSlot, SendEnd, send_body}`).
