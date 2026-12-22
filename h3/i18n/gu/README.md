# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) ટ્રાન્સપોર્ટ લેયર પર આધારિત HTTP/3 અને QPACK.

આ crate RFC 9114ના ફ્રેમ્સ, કન્ટ્રોલ ફ્લો અને દ્વિદિશાત્મક રિક્વેસ્ટ ફ્લો તેમજ RFC 9204 QPACKની સ્થિર તાલિકા અને એક જ કનેક્શનમાં તમામ રિક્વેસ્ટ્સ વચ્ચે શેર કરાતી મર્યાદિત ગતિશીલ તાલિકાનો અમલ કરે છે. દરેક કનેક્શન માત્ર એક QUIC કનેક્શન વાપરે છે, તમામ ફ્લો પોતાના કોર પર જ રહે છે અને રિક્વેસ્ટ પાથમાં કોઈ `Arc`, લૉક, `dyn` ઑબ્જેક્ટ કે બોક્સ કરેલું future નથી.

## પ્રદર્શન મૂલ્યાંકન

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)ના ડ્યુઅલ-સ્ટેક સર્વર દ્વારા એન્ડ-ટુ-એન્ડ તુલના કરવામાં આવે છે. પરીક્ષણ સ્થાનિક મશીન પર ચલાવવામાં આવ્યું છે અને ટર્મિનલમાં દર્શાવેલા તમામ મૂલ્યો વાસ્તવિક માપન છે:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## મુખ્ય લક્ષણો

- RFC 9114ના `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` અને `MAX_PUSH_ID` ફ્રેમ્સનો અમલ.
- કન્ટ્રોલ ફ્લોનો પ્રથમ ફ્રેમ ફરજિયાત `SETTINGS` હોવો જોઈએ; પુનરાવર્તિત મહત્વપૂર્ણ એકદિશાત્મક ફ્લો નકારવામાં આવે છે અને `GOAWAY`માં આપેલા ફ્લો નંબરના આધારે નવા રિક્વેસ્ટ્સ નકારવામાં આવે છે.
- ક્લાઇન્ટ ક્યારેય `MAX_PUSH_ID` જાહેર કરતો નથી; `PUSH_PROMISE` મળતાં અથવા પુશ ફ્લો મળતાં તે `H3_ID_ERROR` સાથે કનેક્શન બંધ કરે છે; સર્વર પણ `PUSH_PROMISE` મળતાં `H3_FRAME_UNEXPECTED` સાથે તેને નકારે છે.
- અજાણી ફ્રેમ પ્રકારો, GREASE ફ્રેમ પ્રકારો અને અજાણી સેટિંગ્સ સુરક્ષિત રીતે અવગણવામાં આવે છે; HTTP/2 માટે અનામત રાખેલા ફ્રેમ નંબરો `H3_FRAME_UNEXPECTED` સાથે નકારવામાં આવે છે.
- QPACKની સ્થિર તાલિકા, પ્રીફિક્સ પૂર્ણાંકો, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) દ્વારા શેર કરાતા Huffman સ્ટ્રિંગ્સ, એન્કોડર અને ડિકોડરના એકદિશાત્મક ફ્લો, ગતિશીલ તાલિકામાં ઇન્સર્શન, નકલ, રિંગ-બેઝ્ડ ઇવિક્શન, સેગમેન્ટ કન્ફર્મેશન, ફ્લો કેન્સલેશન અને ઇન્સર્શન કાઉન્ટ વધારવાની કાર્યક્ષમતા. Huffman ન હોય તેવા લાંબા ફિલ્ડ નામો અને ફિલ્ડ મૂલ્યો સીધા HEADERS ફ્રેમ બફરમાંથી રેફર કરવામાં આવે છે; હવે દરેક ફિલ્ડની અલગથી નકલ કરવામાં આવતી નથી.
- ફિલ્ડ સેગમેન્ટ માટે જરૂરી ઇન્સર્શન કાઉન્ટ હજુ પૂર્ણ ન થયું હોય ત્યાં સુધી સામેના એન્કોડર ફ્લોની રાહ જોવામાં આવે છે; એન્ટ્રી મળતાં જ તે ડિકોડ કરવામાં આવે છે અને પહેલેથી જાહેર કરાયેલી બ્લોક્ડ ફ્લોની મહત્તમ મર્યાદાનું પાલન કરવામાં આવે છે.
- એન્કોડર સેગમેન્ટની પુષ્ટિ સાથે સ્વીકારેલો ઇન્સર્ટ કાઉન્ટ આગળ વધારે છે, અને એ કાઉન્ટમાં ડાયનેમિક ટેબલ એન્ટ્રી વિન્ડો ઉમેરતાં તે પૂરતું થયા પછી ડાયનેમિક ટેબલમાં વધુ ઇન્સર્ટ કરતું નથી, Required Insert Count ને સામેવાળા પક્ષે રિપ્રાઉન્ડ મૂલ્ય તરીકે વાંચવામાં નહીં આવે.
- સર્વર અને ક્લાઇન્ટ કનેક્શન પ્રકારો રિક્વેસ્ટ હેડર્સ, સ્ટ્રીમ્ડ રિક્વેસ્ટ બોડી, ટ્રેલર્સ, સ્ટ્રીમ્ડ રિસ્પોન્સ અને `GOAWAY` પૂરા પાડે છે.
- સર્વર દરેક રિક્વેસ્ટ ફ્લો માટે રિક્વેસ્ટ હેડર્સ અલગથી પાર્સ કરે છે, તેથી ધીમા હેડર્સ પછી સ્વીકારવામાં આવતા ફ્લોને અવરોધતા નથી.
- અધૂરું વાંચાયેલું રિક્વેસ્ટ બોડી અથવા રિસ્પોન્સ બોડી ફેંકી દેવામાં આવે ત્યારે સામેના પક્ષને `STOP_SENDING` મોકલવામાં આવે છે અને ફ્લો તથા કનેક્શનના ફ્લો કન્ટ્રોલ ક્વોટા મુક્ત કરવામાં આવે છે.
- `read_timeout` માત્ર એકદિશાત્મક ફ્લો હેન્ડશેક અને રિક્વેસ્ટ કે રિસ્પોન્સ ફ્લોના એક વાંચનને મર્યાદિત કરે છે; સ્થાપિત કન્ટ્રોલ ફ્લો અને QPACK ફ્લો લાંબા સમય સુધી નિષ્ક્રિય રહી શકે છે, તેથી તે કનેક્શન આઇડલ ટાઇમઆઉટ નથી.
- `head_timeout` એક સંપૂર્ણ હેડર વાંચવાની શરૂઆતથી (પ્રથમ બાઇટની રાહ સહિત) લઈને ફિલ્ડ ડિકોડિંગ પૂર્ણ થવા સુધીનો કુલ સમય મર્યાદિત કરે છે; તેમાં QPACK બ્લોકેજની રાહ પણ સામેલ છે. ધીમા અથવા બ્લોક થયેલા હેડર્સ લાંબા સમય સુધી હેડર ટાસ્કને વ્યસ્ત રાખતા નથી; બોડી વાંચવાને હજુ પણ માત્ર `read_timeout`ની મર્યાદા હેઠળ રાખવામાં આવે છે.
- રિસ્પોન્સ લખતી વખતે આગામી ચુંકની રાહ દરમિયાન સામેના પક્ષના `STOP_SENDING`ને પણ લિસન કરવામાં આવે છે; ફ્લો રદ થતાં જ પ્રોડ્યુસરને તાત્કાલિક જાગૃત કરીને બહાર નીકળવા દેવામાં આવે છે.
- રિક્વેસ્ટ હેડર્સને RFC 9114 અનુસાર માન્ય કરવામાં આવે છે: હેડર નામો નાના અક્ષરોમાં હોવાં જોઈએ, ફિલ્ડ મૂલ્યો SP અથવા HTABથી શરૂ કે સમાપ્ત ન થવાં જોઈએ, પ્સ્યુડો-હેડર્સ સામાન્ય ફિલ્ડ્સ પહેલાં આવવાં જોઈએ, પ્સ્યુડો-હેડર્સ પુનરાવર્તિત ન થવાં જોઈએ, હોપ-બાય-હોપ ફિલ્ડ્સ નિષેધિત છે અને `content-length`ની પણ ચકાસણી કરવામાં આવે છે.

## ઉપયોગ

સંપૂર્ણ અને ચાલુ કરી શકાય તેવું ઉદાહરણ `examples/echo.rs`માં જોઈ શકાય છે: તે સ્વ-હસ્તાક્ષરિત QUIC એન્ડપોઇન્ટ શરૂ કરે છે, એક રિક્વેસ્ટ સંભાળે છે અને રિસ્પોન્સ પ્રિન્ટ કરે છે.

QUIC હેન્ડશેક પૂર્ણ થયા પછી સર્વર:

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

ક્લાઇન્ટ:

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

QUICની TLS કૉન્ફિગરેશનમાં `alpn_protocols`માં `hio_h3::ALPN_H3`નો સમાવેશ થવો જરૂરી છે.

## ઇન્ટરફેસ

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: સામેના પક્ષના `SETTINGS` ફ્રેમમાં રહેલી સેટિંગ્સ.
- `QpackEncoder` અને `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` અને `static_entry`: ગતિશીલ કોષ્ટક અને RFC સ્થિર પ્રવેશ.
- `HeaderField`, `RequestHead`, `ResponseHead` અને `validate_field` : ડિકોડ કરેલ હેડર પ્રકારો અને ફીલ્ડ વ્યાકરણની ચકાસણી.
- `response_from_field` અને `trailer_from_field`: પ્રતિભાવ હેડર સેગમેન્ટ અને trailer સેગમેન્ટનું વિશ્લેષણ કરે છે, દરેક ફિલ્ડ માટે માત્ર એક વાર વ્યાકરણ સ્કેન થાય છે, અને `content-length` એ જ સ્કેન દરમિયાન વિશ્લેષિત થાય છે.
- `Error`, `Result`, `code` અને `ALPN_H3` : ત્રુટિ પ્રકારો અને પ્રોટોકોલ નિયતાંકો.
