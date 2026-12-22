# hio_h3

HTTP/3 និង QPACK ដែលអនុវត្តដោយផ្អែកលើស្រទាប់ផ្ទេរ [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md)។

crate អនុវត្តផ្ទាំង、លំហូរគ្រប់គ្រង និងលំហូរសំណើពីរទិសតាម RFC 9114 ព្រមទាំងតារាងថេរ និងតារាងឌីណាមិកមានដែនកំណត់ដែលសំណើទាំងអស់ក្នុងតភ្ជាប់តែមួយចែករំលែកតាម RFC 9204 QPACK។ តភ្ជាប់ H3 នីមួយៗប្រើតែតភ្ជាប់ QUIC មួយ លំហូរទាំងអស់ស្ថិតនៅលើ core ដែលខ្លួនស្ថិតក្រោម ផ្លូវសំណើមិនមាន `Arc`、lock、`dyn` object ឬ boxed future ឡើយ។

## ការវាយតម្លៃប្រសិទ្ធភាព

ធ្វើការប្រៀបធៀបពីចុងមួយទៅចុងមួយតាមរយៈម៉ាស៊ីនមេស្តេកទ្វេ [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)។ ការរត់នៅលើម៉ាស៊ីនផ្ទាល់ខ្លួន តម្លៃទាំងអស់ក្នុង terminal គឺជាតម្លៃវាស់វែងជាក់ស្តែង៖

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## លក្ខណៈពិសេសស្នូល

- អនុវត្តផ្ទាំង `DATA`、`HEADERS`、`CANCEL_PUSH`、`SETTINGS`、`PUSH_PROMISE`、`GOAWAY` និង `MAX_PUSH_ID` តាម RFC 9114។
- ផ្ទាំងដំបូងនៃលំហូរគ្រប់គ្រងត្រូវតែជា `SETTINGS` បដិសេធលំហូរទិសតែមួយដែលមានគន្លឹះដែលត្រូវបានធ្វើឡើងដដែល ហើយបដិសេធសំណើថ្មីតាមលេខលំហូរក្នុង `GOAWAY`។
- កម្មវិធីគ្រាប់យន្តមិនប្រកាស `MAX_PUSH_ID` ជាដាច់ខាត ពេលទទួលបាន `PUSH_PROMISE` ឬ push stream វានឹងបិទតភ្ជាប់ដោយ `H3_ID_ERROR`；ម៉ាស៊ីនមេពេលទទួលបាន `PUSH_PROMISE` នឹងបដិសេធដោយ `H3_FRAME_UNEXPECTED`។
- ប្រភេទផ្ទាំងមិនស្គាល់、ប្រភេទផ្ទាំង GREASE និងជម្រើសមិនស្គាល់ត្រូវបានរំលងដោយសុវត្ថិភាព；លេខផ្ទាំងដែលត្រូវបានរក្សាទុកក្នុង HTTP/2 ត្រូវបានបដិសេធដោយ `H3_FRAME_UNEXPECTED`។
- QPACK រួមមានតារាងថេរ、prefix integer、ខ្សែស្ត្រីង Huffman ដែលចែករំលែកតាម [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)、លំហូរទិសតែមួយសម្រាប់ឧបករណ៍កូដ និងឧបករណ៍ដកកូដ、ការបញ្ចូលក្នុងតារាងឌីណាមិក、ការចម្លង、ការជំនួសរាងរង្វង់、ការបញ្ជាក់ផ្នែក、ការលុបចោលលំហូរ និងការបង្កើនចំនួនការបញ្ចូល។ ឈ្មោះវាល និងតម្លៃវាលវែងដែលមិនមែន Huffman ត្រូវបានយោងដោយផ្ទាល់ទៅក្នុងប៊ូហ្វឺរផ្ទាំង HEADERS ដោយមិនចម្លងម្តងមួយវាលទៀត។
- ពេលដែលចំនួនការបញ្ចូលដែលត្រូវការសម្រាប់ផ្នែកវាលមិនទាន់មកដល់ វានឹងរង់ចាំលំហូរឧបករណ៍កូដរបស់ភាគីទល់មុខ ពេល entry មកដល់ វានឹងដកកូដភ្លាមៗ ហើយស្ថិតក្រោមការកំណត់នៃដែនកំណត់លំហូរដែលត្រូវបានបិទ។
- អ៊ិនកូដឌ័រពន្យល់កម្រិតបញ្ចូលដែលបានទទួលតាមការបញ្ជាក់បំណែកនីមួយៗ ហើយនៅពេលដែលកម្រិតនេះបន្ថែមនឹងបង្គ់ចំណុចតារាងឌីណាមិកត្រូវបានប្រើអស់ វានឹងលែងបញ្ចូលទៅក្នុងតារាងឌីណាមិកទៀត ហើយ Required Insert Count នឹងមិនត្រូវបានភាគីម្ខាងទៀតអានជាតម្លៃវិលជុំឡើយ។
- ប្រភេទតភ្ជាប់របស់ម៉ាស៊ីនមេ និងកម្មវិធីគ្រាប់យន្តផ្តល់នូវក្បាលសំណើ、ខ្លឹមសារសំណើប្រភេទលំហូរ、trailer、ការឆ្លើយតបប្រភេទលំហូរ និង `GOAWAY`។
- ម៉ាស៊ីនមេវិភាគក្បាលសំណើដាច់ដោយឡែកសម្រាប់លំហូរសំណើនីមួយៗ ក្បាលសំណើដែលយឺតមិន block លំហូរដែលទទួលបានក្រោយមក។
- ពេលដែលខ្លឹមសារសំណើ ឬខ្លឹមសារឆ្លើយតបដែលមិនទាន់អានចប់ត្រូវបានបោះចោល វានឹងផ្ញើ `STOP_SENDING` ទៅភាគីទល់មុខ ដើម្បីដោះស្រាយលំហូរ និងកូតាគ្រប់គ្រងលំហូររបស់តភ្ជាប់។
- `read_timeout` កំណត់តែដំណើរការ handshake លំហូរទិសតែមួយ និងការអានមួយដងនៃលំហូរសំណើ ឬឆ្លើយតបប៉ុណ្ណោះ；លំហូរគ្រប់គ្រង និងលំហូរ QPACK ដែលបានបង្កើតរួចអាចស្ងាត់អស់រយៈពេលយូរ ដូច្នេះវាមិនមែនជាពេលវេលាផុតកំណត់នៃភាពស្ងាត់របស់តភ្ជាប់ទេ។
- `head_timeout` កំណត់រយៈពេលសរុបដែលត្រូវការសម្រាប់ក្បាលពេញលេញមួយ ចាប់ពីពេលចាប់ផ្តើមអាន（រួមទាំងការរង់ចាំ byte ដំបូង）រហូតដល់វាលត្រូវបានដកកូដចប់ រួមទាំងការរង់ចាំ QPACK ដែលត្រូវបាន block；ក្បាលដែលយឺត ឬត្រូវបាន block មិនកាន់កាប់ header task អស់រយៈពេលយូរទេ；ការអាន body នៅតែស្ថិតក្រោមការកំណត់របស់ `read_timeout` ប៉ុណ្ណោះ។
- ការសរសេរឆ្លើយតបពេលរង់ចាំ chunk បន្ទាប់ ក៏ listen `STOP_SENDING` របស់ភាគីទល់មុខព្រមទាំង ពេលលំហូរត្រូវបាន cancel វានឹងជំរុញឱ្យ producer ចាកចេញភ្លាមៗ។
- ក្បាលសំណើត្រូវបានផ្ទៀងផ្ទាត់តាម RFC 9114៖ ឈ្មោះក្បាលត្រូវតែជាអក្សរតូច、តម្លៃវាលមិនត្រូវចាប់ផ្តើម ឬបញ្ចប់ដោយ SP ឬ HTAB、pseudo-header ត្រូវស្ថិតនៅមុនវាលធម្មតា、pseudo-header មិនត្រូវមានដដែលៗ、ហាមវាល hop-by-hop、ហើយផ្ទៀងផ្ទាត់ `content-length`។

## ការប្រើប្រាស់

ឧទាហរណ៍ដែលអាចរត់បានពេញលេញមើលនៅ `examples/echo.rs`៖ វាចាប់ផ្តើម endpoint QUIC ដែលមានការចុះហត្ថលេខាខ្លួនឯង ដំណើរការសំណើមួយ និងបោះពុម្ពការឆ្លើយតប។

ម៉ាស៊ីនមេបន្ទាប់ពី QUIC handshake បានបញ្ចប់៖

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

កម្មវិធីគ្រាប់យន្ត៖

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

ការកំណត់ TLS របស់ QUIC ត្រូវតែរាយក្នុង `alpn_protocols` នូវ `hio_h3::ALPN_H3`។

## ចំណុចប្រទាក់

- `H3ServerConn`៖ `accept`、`accept_request`、`take_request`、`goaway`、`goaway_with`、`accepted_max`、`stop`、`finish`、`close`、`peer_setting`、`peer_addr`、`fail`។
- `H3ClientConn`៖ `connect`、`request`、`open_request`、`goaway_id`、`peer_setting`、`conn`។
- `H3Request`៖ `peer`、`head`、`body`、`send`、`into_part`។
- `RequestBody`៖ `next_chunk`、`read_all`、`trailer_li`、`content_length`។
- `ResponseWriter`៖ `write_head`、`write_data`、`write_chunk`、`finish`、`reset`、`stopped`、`fail`។
- `H3ResponseReader`៖ `recv_head`、`next_chunk`、`read_all`、`cancel`、`trailer_li`។
- `H3Response`៖ `status`、`header_li`、`body`、`trailer_li`។
- `H3ConnCfg`៖ `max_head_len`、`max_header_cnt`、`max_body_len`、`read_timeout`、`head_timeout`、`qpack_max_table_capacity`、`qpack_blocked_stream`។
- `H3Setting`៖ ការកំណត់ក្នុងផ្ទាំង `SETTINGS` របស់ភាគីទល់មុខ។
- `QpackEncoder` និង `QpackDecoder`៖ `new`、`encode`、`decode`、`feed_encoder`、`feed_decoder`、`take_pending`។
- `DynTable`、`STATIC_TABLE` និង `static_entry`៖ តារាងឌីណាមិក និង entry ថេរតាម RFC។
- `HeaderField`、`RequestHead`、`ResponseHead` និង `validate_field`៖ ប្រភេទក្បាលដែលបានបកស្រាយ និងការផ្ទៀងផ្ទាត់វាគ្យសាស្ត្រនៃវាល។
- `response_from_field` និង `trailer_from_field`៖ វិភាគបំណែកមេក្បាលឆ្លើយតប និងបំណែក trailer ដោយធ្វើការស្កេនវេយ្យាករណ៍លើវាលនីមួយៗតែម្តង ហើយ `content-length` ត្រូវបានវិភាគក្នុងការស្កេនដំណាក់កាលតែមួយដូចគ្នា។
- `Error`、`Result`、`code` និង `ALPN_H3`៖ ប្រភេទកំហុស និងថេរពិធីការ។
