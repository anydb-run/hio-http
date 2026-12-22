[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![અંગ્રેજી](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![સરળ ચીની](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio ક્લાઇન્ટ અને સર્વર બંને દ્વારા શેર કરવામાં આવતા HTTP/2 લાઇન-ફોર્મેટ પ્રિમિટિવ્સ.

આ બંને પક્ષોએ સુસંગત રાખવાનું જરૂરી છે એવા ભાગોને એક જ સ્થાને એકત્રિત કરે છે: RFC 7541 HPACK, RFC 9113 ફ્રેમ એન્કોડિંગ-ડિકોડિંગ, અને સિંગલ-કોર પરના જનરેશન બ્રોડકાસ્ટ ગેટ. બફર માટે સર્વત્ર `hio_buf::LocalBuf`નો ઉપયોગ થાય છે; ડિકોડ કરેલા ફીલ્ડ્સ અને ફ્રેમ પેલોડ ટ્રાન્સમિશન રીડ વિન્ડો તરફ ઇશારો કરે છે, તેથી હવે કોઈ નકલ થતી નથી. મોડ્યુલ્સ એકબીજાથી સ્વતંત્ર છે અને કોલર માત્ર જરૂરી ભાગો જ સમાવે છે.

## મુખ્ય લક્ષણો

- HPACK સ્ટેટિક ટેબલ કમ્પાઇલ સમયે બનાવવામાં આવે છે; સામાન્ય રીતે ઉપયોગમાં આવતા ફીલ્ડ્સના એન્કોડિંગ માટે માત્ર એક વાર ટેબલ-લુકઅપ અને મેચિંગ જરૂરી છે—કોઈ સ્કેનિંગ કે એલોકેશન નથી.
- Huffman ટેબલ `hio_http_base`માંથી આવે છે; ડિકોડિંગમાં 12-બિટ ફાસ્ટ ટેબલથી એકસાથે એકથી બે સિમ્બલ ડિકોડ થાય છે, જ્યારે લાંબા કોડ માટે માનક અનુસાર બિટ-દર-બિટ ડિકોડિંગ પર પાછા ફરવામાં આવે છે; પેડિંગ બિટ્સ, એમ્બેડેડ EOS અને એક્સપાન્શનની ઉપરલીમાની ચકાસણી થાય છે.
- ડાયનેમિક ટેબલ એન્ટ્રીના બાઇટ્સને એક જ `LocalBufMut`માં એકત્રિત રાખે છે અને માત્ર ડિસ્ક્રિપ્ટર માટે રિંગ ઇન્ડેક્સ જ જાળવે છે; નામની હેશ ચેઇનને કારણે ચોક્કસ મેચિંગ અને માત્ર નામ મુજબનું મેચિંગ—બંને માટે માત્ર એક વાર ટ્રાવર્સલ જરૂરી છે.
- ડિકોડર કોલરની ઉપરલીમા પાર પડ્યા પછી પણ સંપૂર્ણ હેડર બ્લોક વાંચે છે, જેથી શેર કરેલી ડાયનેમિક ટેબલ સામેના પક્ષ સાથે સિંક રહે; ઉપરલીમા પાર થવાથી માત્ર સંબંધિત સ્ટ્રીમ જ નિષ્ફળ થાય છે.
- ફ્રેમ રીડર એક જ રીડ વિન્ડોનો પુનઃઉપયોગ કરે છે; સંપૂર્ણ ફ્રેમને સીધી વિન્ડો વ્યૂમાં વિભાજિત કરવામાં આવે છે, તેથી નાના ફ્રેમ્સ માટે વધારાની રીડ કે અલગ એલોકેશન જરૂરી નથી.
- જનરેશન બ્રોડકાસ્ટ ગેટ `Cell<u64>`થી જનરેશન નંબર રેકોર્ડ કરે છે; રાહ જોનારો પહેલાં જનરેશન નંબર અપડેટ કરે છે અને પછી રજિસ્ટર થાય છે, તેથી ચકાસણી અને રજિસ્ટ્રેશન વચ્ચે થયેલા સ્ટેટ પરિવર્તનોને કારણે વેકઅપ ગુમ થતું નથી.
- દરેક વાર રાહ જોનારો વ્યક્તિગત નોડ ધારણ કરે છે; એક જ ટાસ્ક વેકઅપર શેર કરતાં અનેક રાહ જોનારાઓ એકબીજાને વેકઅપ કે કેન્સલ કરતાં નથી.
- આ માત્ર `hio_buf`, `hio_sync` અને `hio_trait` પર નિર્ભર છે અને કોઈ ચોક્કસ ટ્રાન્સમિશન કે ઇવેન્ટ લૂપ સાથે બંધાયેલું નથી.

## ઉપયોગ

ત્રણેય મોડ્યુલ્સને અલગ-અલગ સમાવી શકાય છે. એક ફ્રેમ વાંચવા માટે:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx કોઈપણ AsyncReadRent ટ્રાન્સમિશન છે.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id અને frame.payload
}
```

રિક્વેસ્ટ હેડર બ્લોક ડિકોડ કરવા માટે:

```rust
use hio_h2::hpack::HpackDecoder;

// raw સંપૂર્ણ હેડર બ્લોકનો LocalBuf છે.
let mut dec = HpackDecoder::new();
// max_list_size એ RFC 9113ના 6.5.2માં જણાવેલ header list size છે.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name અને field.val LocalBuf વ્યૂઝ છે.
  }
}
```

એક ફીલ્ડ એન્કોડ કરવા માટે:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

શેર કરેલા સ્ટેટમાં પરિવર્તનની રાહ જોવા માટે:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ઇન્ટરફેસ

- `frame`: `Frame` અને `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, તેમજ ફ્રેમ પ્રકાર, ફ્લેગ્સ, એરર કોડ, સેટિંગ આઇડેન્ટિફાયર અને કદના કોન્સ્ટન્ટ્સ.
- `head`: `PendingHead`, `HeadFragErr` અને `MAX_EMPTY_FRAG`, બાઇટ મર્યાદા અને ખાલી ફ્રેમ બજેટ પ્રમાણે ઇન્ક્રિમેન્ટલ રીતે `CONTINUATION` માં વિતરિત હેડર બ્લોકોને જોડે છે.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` અને `ENTRY_OVERHEAD`; ટ્રેઇલર ચકાસણી માટે `trailer_ok`; Huffman એન્કોડિંગ-ડિકોડિંગ `hio_http_base`માંથી રી-એક્સપોર્ટ થાય છે: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` અને `wait`.
- `mux`: ક્લાયન્ટ અને સર્વર દ્વારા સહ-વપરાતો કનેક્શન મલ્ટિપ્લેક્સિંગ સ્ટેટ મશીન (`conn::{Conn, Slot, Role, Fail}`), રિસિવિંગ વિંડો અને ક્રેડિટ માપન (`flow::{ConnFlow, StreamFlow}`), સ્ટ્રીમ ઓળખ સ્પેસ (`id::StreamId`), આઉટગોઇંગ ફ્રેમ ક્યૂ (`out::{Out, MAX_PENDING_CTRL}`), બેચ લેખન કાર્યો (`pump::{Writer, write_pump}`, `Unsupported` માટે સ્વચાલિત ક્રમિક રીગ્રેસન સપોર્ટ) અને ફ્લો-કંટ્રોલ બોડી પ્રસરણ (`send::{Env, SendSlot, SendEnd, send_body}`).
