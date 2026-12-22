[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![អង់គ្រេស](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![ចិនសាធារណៈ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

ដ្យូរីមិវីទម្រង់ខ្សែ HTTP/2 ដែល hio ប្រើរួមគ្នាសម្រាប់ client និង server។

វាប្រមូលផ្តុំផ្នែកដែលភាគីទាំងពីរត្រូវរក្សាឱ្យស័ក្តិសម្មត្ថិគ្នា ដាក់ឃ្លាំងជាមួយគ្នា៖ HPACK របស់ RFC 7541, ការ cod/decode ក្រឡា RFC 9113, និងបង្គោលផ្សាយបរិមាណនៅលើស្ទូឃាមួយ។ កញ្ចប់ទិន្នន័យប្រើ `hio_buf::LocalBuf` ជាស្តង់ដារ, ព័ត៌មានដែលត្រូវបាន decode និងទិន្នន័យក្រឡា បង្កប់ទៅបង្អស់អានរបស់ការបញ្ជូន, មិន sao ទិន្នន័យរៀងម្តងទៀត។ មកូឌុលនីមួយៗឯករាជ្យពីគ្នា, អ្នកហៅសរសេរគម្រប់គ្រាន់ផ្នែកដែលត្រូវការ។

## មុខងារសំខាន់

- តារាងស្តាទិក HPACK ត្រូវបានបង្កើតនៅពេល compile, ការ cod ព័ត៌មានដែលប្រើញឹកញាប់ត្រូវការគ្រាន់តែស្វែងរកម្តង, មិន scan, មិន allocate។
- តារាង Huffman មកពី `hio_http_base`; ការ decode ប្រើតារាងរហ័ស 12-bit ដើម្បី decode មួយទៅពីរនិមិត្តសញ្ញាម្តង, កូដវែងត្រឡប់ទៅ decode bit-by-bit; bit ពេញ, EOS រួម និង ceiling ត្រូវបានរក្សាទុក។
- តារាង động ប្រមូល byte របស់ entry ក្នុង `LocalBufMut` មួយ, រក្សា index រង្វង់សម្រាប់ descriptor តែប៉ុណ្ណោះ; ខ្សែ hash ឈ្មោះធ្វើឱ្យ exact match និង name-only match ត្រូវការគ្រាន់តែ traverse ម្តង។
- ការ decode ទោះជាលើស ceiling របស់អ្នកហៅក៏នៅតែ consume header block ពេញលេញ, ធានាឱ្យ dynamic table រួមមាន sync ជាមួយភាគីទីកន្លែង; លើស ceiling ធ្វើឱ្យ stream ពាក់ព័ន្ធត្រូវបរាជ័យប៉ុណ្ណោះ។
- ក្នុង cod ក្រឡា reuse បង្អស់អានតែមួយ, ក្រឡាពេញលេញត្រូវបាន cut ជា view របស់បង្អស់, ក្រឡាតូចមិនបន្ថែមដងអាន, ក៏មិន allocate ដាច់ដោយខ្លួនឯង។
- បង្គោលផ្សាយបរិមាណប្រើ `Cell<u64>` ដើម្បីកត់ត្រាប់ generation; អ្នករង់ចាំយក generation មុនសិន បន្ទាប់មក register, ការផ្លាស់ប្តូរ state រវាង check និង register មិនបាត់ wake។
- ពេលរង់ចាំនីមួយៗមាន node ឯករាជ្យ, ការរង់ចាំច្រើនដែល share កម្មវិធី wake តែមួយមិន wake ឬ cancel គ្នាទៅវិញទៅមក។
- ពឹងផ្អែកតែលើ `hio_buf`, `hio_sync` និង `hio_trait`, មិន bind ការបញ្ជូនជាក់លាក់ឬ event loop ទេ។

## ការប្រើប្រាស់

មកូឌុលបីអាច import ដាច់ដោយខ្លួនឯង។ អានក្រឡាមួយ៖

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx គឺជា transport AsyncReadRent ណាមួយ។
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id និង frame.payload
}
```

Decode header block ដំណើរការ៖

```rust
use hio_h2::hpack::HpackDecoder;

// raw គឺជា LocalBuf header block ពេញលេញ។
let mut dec = HpackDecoder::new();
// max_list_size គឺជា header list size នៃ RFC 9113 6.5.2។
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name និង field.val គឺជា view របស់ LocalBuf។
  }
}
```

Cod ព័ត៌មានមួយ៖

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

រង់ចាំការផ្លាស់ប្តូរ state រួមមាន៖

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ចំណុចប្រទាក់

- `frame`: `Frame` និង `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, រួមទាំង frame type, flag, error code, setting identifier និង size constant។
- `head`：`PendingHead`、`HeadFragErr` និង `MAX_EMPTY_FRAG` ដោយភ្ជាប់បន្តិបន្តប្លុកក្បាលដែលខ្ចប់រាប់តាម `CONTINUATION` តាមកំណត់ឥណ្ឌាតាមបៃ និងថវិការក្រឡាស៊ីទទេ។
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` និង `ENTRY_OVERHEAD`, ការរក្សាទុក trailer `trailer_ok`, Huffman cod/decode ត្រូវបាន re-export ដោយ `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`។
- `gate`: `Gate::new`, `ver`, `bump` និង `wait`។
- `mux`：ម៉ាស៊ីនស្ថានភាពសម្រាប់ការបញ្ជូនតាមច្រកច្រើននៃការតភ្ជាប់ដែលប្រើរួមគ្នាដោយភាគីអតិថិជន និងភាគីមេដំណើរ（`conn::{Conn, Slot, Role, Fail}`）、បង្អួចទទួល និងការវាស់ស្ទង់ឥណទាន（`flow::{ConnFlow, StreamFlow}`）、លំហសម្គាល់ហូរ（`id::StreamId`）、បញ្ជីខ្សែក្រឡាស៊ីចេញ（`out::{Out, MAX_PENDING_CTRL}`）、ភារកិច្ចសរសេរជាសំណុំ（`pump::{Writer, write_pump}` គាំទ្រការថយក្រោយដោយស្វ័យប្រវត្តិតាមលំដាប់សម្រាប់ `Unsupported`）និងការផ្ញើខ្លឹមសារគ្រប់គ្រងហូរ（`send::{Env, SendSlot, SendEnd, send_body}`）。
