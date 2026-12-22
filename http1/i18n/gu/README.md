[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![અંગ્રેજી](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![સાદી ચીની](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ક્લાઇન્ટ અને સર્વર માટે સામાન્ય HTTP/1.1 બાઇટ-લેયર ફ્રેમિંગ.

બંને દિશાઓ એક જ લાઇન-ફોર્મેટનું વિશ્લેષણ કરે છે, તેથી સુરક્ષા-સંવેદનશીલ વિશ્લેષણ કરનારા કર્નેલની માત્ર એક જ નકલ રાખવામાં આવે છે: ફીલ્ડ-લાઇન વિભાજન, પ્રીરીડ વિન્ડો, chunked ટ્રાન્સફર ડિકોડિંગ અને કનેક્શન/ફ્રેમિંગ ફીલ્ડ્સનું ફોલ્ડિંગ. RFC 9110 ટોકન તાલિકા અને કંટ્રોલ-બાઇટ સ્કેનિંગ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)માંથી લેવામાં આવે છે, HTTP/2 તથા HTTP/3 સાથે સામાન્ય છે. દરેક પ્રોટોકોલ-લેયર પોતાની શરૂઆતની લાઇન, દિશા-નીતિ અને ત્રુટિ-મેપિંગ જ રાખે છે.

## મુખ્ય લક્ષણો

- સામાન્ય કંટ્રોલ-બાઇટ સ્કેનિંગ મશીન-વર્ડના આધારે એક સાથે આઠ બાઇટની તપાસ કરે છે, ટોકન તાલિકા કમ્પાઇલ સમયે બનાવવામાં આવે છે.
- ફીલ્ડના નામ અને મૂલ્ય બંને રીડ વિન્ડો પરના બાઇટ-અંતરાલ છે; ફીલ્ડ વિભાજિત કરતી વખતે સામગ્રીની નકલ કરવામાં આવતી નથી.
- રીડ વિન્ડો માત્ર વપરાઈ ચૂકેલા સ્થાન તરફ આગળ વધે છે, બાઇટ્સને સ્થાનાંતરિત કરતી નથી; સંપૂર્ણ હેડરને સીધા એક જ બ્લોકના ઝીરો-કોપી વ્યૂ તરીકે વિભાજિત કરવામાં આવે છે.
- એકમાત્ર ઇન્ક્રિમેન્ટલ હેડર સ્કેનર લાઇન કર્સર, CRLF અને ખાલી લાઇનની ઓળખ, ફીલ્ડની ગણતરી તથા બે મહત્તમ મર્યાદાઓ ધારણ કરે છે; ક્લાઇન્ટ અને સર્વર માત્ર શરૂઆતની લાઇન, દિશા-નીતિ અને ત્રુટિ-રચના પૂરી પાડે છે.
- `Connection`, `Content-Length` અને `Transfer-Encoding` ફીલ્ડ્સનું ફોલ્ડિંગ આ crateમાં માત્ર એક વાર અમલમાં મૂકવામાં આવે છે; બંને છેડા માત્ર પુનરાવર્તિત લંબાઈ અને અજાણી coding માટેની નીતિઓ પસંદ કરે છે.
- chunked ડિકોડર માત્ર સ્ટેટ-મશીન જ સાચવે છે; રીડ વિન્ડો, ટ્રાન્સફર અને ટાઇમઆઉટ કનેક્શન દ્વારા પૂરા પાડવામાં આવે છે.
- એક જ ભૂલ પ્રકાર રિક્વેસ્ટ સમગ્રી, પ્રોટોકોલ, ફિલ્ડ, મર્યાદા-ઓવર, EOF, ટાઈમઆઉટ અને ટ્રાન્સપોર્ટ નિષ્ફળતા ઓળખે છે; દરેક બાજુ પોતાની ભૂલોમાં મેપ કરે છે.
- ફક્ત `hio_buf`, `hio_exec` અને `hio_trait` પર આધારિત, કોઈ ચોક્કસ ટ્રાન્સપોર્ટ કે ઇવન્ટ લ

## વાપરણિકરણ

એક લાઇનના ક્ષેત્રો વિભાજિત કરો:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name અને field.val ઇનપુટ બાઇટ્સ ઉધાર લે છે.
```

કોઈપણ `AsyncReadRent` ટ્રાન્સપોર્ટ પર હેડર વાંચો, પછી chunked બોડી વાંચો:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// વાંચવાનું વિન્ડો પૂરતું ભરતો રાખો જ્યાં સુધી તેમાં સંપૂર્ણ હેડર ન હોય, પછી હેડર કાઢી નાખો.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // બાઇટ્સ કોલરને આપો, પછી સેવન કરો.
  body.consume(cnt);
}
```

## ઇન્ટરફેસ

- વ્યુહરૂપ: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- અંતરાલ: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- ફ્રેમિંગ ફોલ્ડિંગ: `Framing`, `FramingErr`, `ContentLenPolicy`.
- વાંચવાનું વિન્ડો: `Recv`.
- હેડર સ્કેન: `HeadScan`, `HeadLine`.
- બોડી: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- ભૂલો: `FrameErr`, `TXT_BARE_LF`, અને ક્લાયન્ટ અને સર્વર વચ્ચે સાંચળિક `text` સંદેશાઓ.
