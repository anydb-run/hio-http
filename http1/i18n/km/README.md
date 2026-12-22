[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ចិនសាមញ្ញ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

បំណែងក្រុមបៃត្តក្នុងស្រទាប់ HTTP/1.1 ដែលកម្មវិធីភាគីអ្នកប្រើ និងភាគីមេរបស់ hio ប្រើរួមគ្នា។

ទិសទាំងពីរវិភាគទម្រង់បន្ទាត់តែមួយដូចគ្នា ដូច្នេះស្នូលវិភាគដែលរសើបចំពោះសុវត្ថិភាពរក្សាទុកតែមួយកំណែប៉ុណ្ណោះ៖ ការបំបែកបន្ទាត់វាល បង្អួចអានជាមុន ការដកស្រង់កូដការផ្ទេរបែប chunked និងការបត់វាលតភ្ជាប់/បំណែងក្រុម។ តារាង token និងការស្កេនបៃត្តគ្រប់គ្រងរបស់ RFC 9110 មកពី [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ហើយត្រូវបានប្រើរួមគ្នាជាមួយ HTTP/2 និង HTTP/3។ ស្រទាប់ពិធីការនីមួយៗរក្សាទុកតែបន្ទាត់ចាប់ផ្តើម យុទ្ធសាស្ត្រទិស និងការផ្គូផ្គងកំហុសរបស់ខ្លួនប៉ុណ្ណោះ។

## លក្ខណៈសំខាន់ៗ

- ការស្កេនបៃត្តគ្រប់គ្រងដែលប្រើរួមគ្នា វាយតម្លៃបៃត្តប្រាំប្យួនក្នុងមួយដងតាមទំហំម៉ាស៊ីន ហើយតារាង token ត្រូវបានបង្កើតនៅពេលកុំប៊ីល។
- ឈ្មោះវាល និងតម្លៃវាលសុទ្ធតែជាចន្លោះបៃត្តនៅលើបង្អួចអាន ហើយការបំបែកវាលមិនក្លែងប្រែខ្លឹមសារទេ។
- បង្អួចអានត្រឹមតែរុញទៅមុខនៅទីតាំងដែលបានប្រើរួច ដោយមិនផ្លាស់ប្តូរបៃត្តទេ ដូច្នេះក្បាលពេញលេញត្រូវបានបំបែកដោយផ្ទាល់ជាទិដ្ឋភាព zero-copy ពីបំណែកតែមួយ។
- ឧបករណ៍ស្កេនក្បាលបែបបន្ថែមតែមួយគត់រក្សាទុកចំណុចសរសេរបន្ទាត់ ការកំណត់ CRLF និងបន្ទាត់ទទេ ចំនួនវាល និងដែនកំណត់ពីរ។ ភាគីអ្នកប្រើ និងភាគីមេផ្តល់តែបន្ទាត់ចាប់ផ្តើម យុទ្ធសាស្ត្រទិស និងការបង្កើតកំហុសប៉ុណ្ណោះ។
- ការបត់វាល `Connection`、`Content-Length` និង `Transfer-Encoding` ត្រូវបានអនុវត្តតែមួយដងក្នុង crate នេះ ហើយភាគីទាំងពីរត្រឹមតែជ្រើសរើសយុទ្ធសាស្ត្រសម្រាប់ប្រវែងដែលកើតឡើងម្តងទៀត និង coding ដែលមិនស្គាល់ប៉ុណ្ណោះ។
- ឧបករណ៍ដកស្រង់កូដ chunked រក្សាទុកតែម៉ាស៊ីនស្ថានភាព ខណៈដែលបង្អួចអាន ការផ្ទេរ និងការរង់ចាំពេលវេលាត្រូវបានផ្តល់ដោយតភ្ជាប់។
- ប្រភេទកំហុសតែមួយគត់បែងចែកការផ្ទេរលាក់កំបាំង កំហុសពិធីការ វាល ការលើសដែនកំណត់ EOF ការរង់ចាំពេលវេលា និងការបរាជ័យក្នុងការផ្ទេរ ហើយភាគីទាំងពីរផ្គូផ្គងវាទៅកំហុសរបស់ខ្លួនឯង។
- ពឹងផ្អែកតែលើ `hio_buf`、`hio_exec` និង `hio_trait` មិនភ្ជាប់ជាមួយការផ្ទេរ ឬវដ្តព្រឹត្តិការណ៍ជាក់លាក់ណាមួយទេ។

## ការប្រើប្រាស់

បំបែកវាលមួយបន្ទាត់៖

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name និង field.val ខ្ចីយืมបៃត្តពីទិន្នន័យបញ្ចូល។
```

អានក្បាលលើការផ្ទេរ `AsyncReadRent` ណាមួយ បន្ទាប់មកអានខ្លឹមសារ chunked៖

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// បន្តបំពេញបង្អួចអានរហូតដល់មានក្បាលពេញលេញ រួចបំបែកក្បាលចេញ។
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ប្រគល់បៃត្តទៅភាគីហៅប្រើ រួចប្រើវា។
  body.consume(cnt);
}
```

## ចំណុចប្រទាក់

- វេយ្យាករណ៍៖ `is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`។
- ចន្លោះ៖ `Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`។
- ការបត់បំណែងក្រុម៖ `Framing`、`FramingErr`、`ContentLenPolicy`។
- បង្អួចអាន៖ `Recv`។
- ការស្កេនក្បាល៖ `HeadScan`、`HeadLine`។
- ខ្លឹមសារ៖ `BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`។
- កំហុស៖ `FrameErr`、`TXT_BARE_LF` ព្រមទាំងអត្ថបទ `text` ដែលភាគីអ្នកប្រើ និងភាគីមេប្រើរួមគ្នា។
