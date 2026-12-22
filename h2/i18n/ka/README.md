[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ინგლისური](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![მარტივი ჩინური](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio-ის კლიენტისა და სერვერისთვის საერთო HTTP/2-ის ლაინ-ფორმატის პრიმიტივები.

ის ერთ ადგილზე აერთიანებს იმ ნაწილებს, რომლებიც ორივე მხარისთვის უნდა იყოს თანხვედრილი: RFC 7541 HPACK, RFC 9113 ჩარჩოების კოდირება-დეკოდირება და ერთბირთვიან სისტემაში თაობების ბროდკასტ-კარიბჭე. ბუფერებისთვის ერთიანად გამოიყენება `hio_buf::LocalBuf`; დეკოდირებული ველები და ჩარჩოს მუხტი მიუთითებს გადაცემის წაკითხვის ფანჯარაზე და აღარ კოპირდება. მოდულები ერთმანეთისგან დამოუკიდებელია, ხოლო მწვერვალი იტანის მხოლოდ საჭირო ნაწილებს.

## ძირითადი მახასიათებლები

- HPACK-ის სტატიკური ცხრილი წარმოიქმნება კომპილაციის ეტაპზე; ხშირად გამოყენებული ველების კოდირებას მხოლოდ ერთხელ სჭირდება ცხრილში შესაბამისობის მოძიება — გარეშე სკანირებისა და ალოკაციისა.
- Huffman-ის ცხრილი მოდულიდან `hio_http_base` მოდის; დეკოდირებისას 12-ბიტიანი სწრაფი ცხრილით ერთდროულად იშლება ერთი ან ორი სიმბოლო, ხოლო გრძელი კოდებისთვის ხდება სპეციფიკაციის შესაბამისად ბიტ-ბიტ დეკოდირებაზე გადასვლა; შემოვსების ბიტები, ჩაშენებული EOS და გაშლის ზედა ზღვარი — ყველა შემოწმდება.
- დინამიკური ცხრილი ჩანართების ბაიტებს ერთ `LocalBufMut`-ში აერთიანებს და მხოლოდ დესკრიპტორებისთვის ინარჩუნებს წრიულ ინდექსს; სახელთა ჰეშ-ცამხვი ზუსტ შესაბამსა და მხოლოდ სახელზე დაფუძნებულ შესაბამს ერთივე გადავლა ითხოვს.
- დეკოდერი, მხოლოდ გამომქვალის ზედა ზღვარსაც რომ გადააჭარბოს, მთელ სათავს ბლოკს ადამლევს, რათა საერთო დინამიკური ცხრილი მეორე მხარესთან სინქრონული რჩებოდეს; ზღვრის გადაჭარბება მხოლოდ შესაბამის ნაკადს აფუჭებს.
- ჩარჩოს მკითხველი ერთსა და იმავე საკითხავ ფანჯარას ხელახლა იყენებს: სრული ჩარჩო პირდაპირ ფანჯ
- გენერაციის გაგზავნის კარი `Cell<u64>`-ით ინახავს გენერაციის ნომერს; მოლოდინის მქონეები ჯერ იღებენ ნომერს, შემდეგ რეგისტრირდებიან, ამიტომ შემოწმებასა და რეგისტრაციას შორის დაფიქსირებული მდგომარეობის ცვლილება გაღვიძების დაკარგვას არ იწვევს.
- ყოველი მოლოდინი დამოუკიდებელ კვანძს ინახავს; ერთი და იმავე დავალების გაღვიძების მექანიზმს გაზიარებულ მრავალ მოლოდინს შორის ერთმანეთის გაღვიძება ან გაუქმება არ ხდება.
- ეყრდნობა მხოლოდ `hio_buf`, `hio_sync` და `hio_trait`-ს; კონკრეტულ გადაცემას ან მოვლენების ციკლთან არ არის დაკავშირებული.

## გამოყენება

სამივე მოდული ცალ-ცალკე შეიძლება შემოიტანოთ. ჩარჩოს წაკითხვა:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx არის ნებისმიერი AsyncReadRent გადაცემა.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id და frame.payload
}
```

მოთხოვნის თავსართის ბლოკის დეკოდირება:

```rust
use hio_h2::hpack::HpackDecoder;

// raw არის სრული თავსართის ბლოკის LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size არის RFC 9113 6.5.2-ის header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name და field.val არის LocalBuf-ის ხედები.
  }
}
```

ველის კოდირება:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

საერთო მდგომარეობის ცვლილების მოლოდინი:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## ინტერფეისი

- `frame`: `Frame` და `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ასევე ჩარჩოს ტიპები, ნიშნულები, შეცდომის კოდები, პარამეტრების იდენტიფიკატორები და ზომის მუდმივები.
- `head`：`PendingHead`, `HeadFragErr` და `MAX_EMPTY_FRAG` — `CONTINUATION`-ის ჩარჩოების გასწვრივ თავის ბლოკების ინკრემენტული შეკრება ბაიტების ზედა ზღვრისა და ცარიელი ჩარჩოების ბიუჯეტის მიხედვით.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` და `ENTRY_OVERHEAD`; ბოლო ნაწილის შემოწმება `trailer_ok`-ით; ჰაფმანის კოდირება-დეკოდირება `hio_http_base`-დან ხელახლა გავრცელდება: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` და `wait`.
- `mux`：კლიენტსა და სერვერს შორის საერთო კავშირის მულტიპლექსირების მდგომარეობის მანქანა（`conn::{Conn, Slot, Role, Fail}`）、მიღების ფანჯარა და კრედიტის გაზომვა（`flow::{ConnFlow, StreamFlow}`）、ნაკადის იდენტიფიკატორების სივრცე（`id::StreamId`）、გამომავალი ჩარჩოების რიგი（`out::{Out, MAX_PENDING_CTRL}`）、პაკეტურად დაწერის დავალებები（`pump::{Writer, write_pump}`, `Unsupported`-ის ავტომატური თანმიმდევრული უკუგდებით）და ნაკადის კონტროლის სხეულის გაგზავნა（`send::{Env, SendSlot, SendEnd, send_body}`）。
