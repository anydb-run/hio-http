[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Oddiy xitoycha](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio klientsi va serveri uchun umumiy HTTP/2 chiziq formati primitivlari.

U ikki tomonda ham bir xil bo'lishi shart bo'lgan qismlarni bitta joyda jamlaydi: RFC 7541 HPACK, RFC 9113 kadrlarini kodlash va dekodlash, shuningdek, yadro ichidagi avlod tarqatish darvozasi. Buferlar uchun yagona `hio_buf::LocalBuf` ishlatiladi; dekodlangan maydonlar va kadr yuklamalari uzatish o'qish oynasiga ishora qiladi, takror nusxalanmaydi. Modullar bir-biridan mustaqil, chaqiruuvchi faqat o'ziga kerakli qismlarni kiritadi.

## Asosiy xususiyatlar

- HPACK statik jadvali kompilyatsiya paytida hosil qilinadi; odatdagi maydonlarni kodlash uchun jadvaldan faqat bitta marta qidirish va moslashtirish kifoya, skanerlash yoki ajratish talab qilinmaydi.
- Huffman jadvali `hio_http_base`dan olinadi; dekodlashda 12 bitli tez jadval yordamida bir vaqtda bitta yoki ikkita symbol chiqariladi, uzun kodlar esa standart bo'yicha bitma-bit dekodlanadi; to'ldirish bitlari, ichiga joylashtirilgan EOS va yoyish chegarasi tekshiriladi.
- Dinamik jadvelda element baytlari bitta `LocalBufMut` ichida jamlanadi, faqat deskriptorlar uchun halqaviy indeks saqlanadi; nomlarning qalamushi zanjiri aniq moslashtirish ham, faqat nom bo'yicha moslashtirish ham bitta o'tishda bajarilishini ta'minlaydi.
- Dekoder chaqiruuvchi chegarasidan oshsa ham, butun sarlavha blokini iste'mol qilib, umumiy dinamik jadvalni qarshi tomon bilan sinxron saqlaydi; chekaraning oshishi faqat tegishli oqimning muvaffaqiyatsizlikka uchrashiga olib keladi.
- Kadrlar o'quvchisi bitta o'qish oynasidan qayta foydalanadi; to'liq kadrlar bevosita oyna ko'rinishiga bo'linadi, kichik kadrlar uchun o'qish soni oshmaydi va alohida ajratish amalga oshirilmaydi.
- Avlod tarqatish darvozasi avlod raqamini `Cell<u64>` orqali qayd etadi; kutuvchi avval avlod raqamini almashtiradi, keyin ro'yxatdan o'tadi, shuning uchun tekshirish bilan ro'yxatdan o'tish orasida yuz bergan holat o'zgarishlari uyg'otish signalini yo'qotmaydi.
- Har bir kutish mustaqil tugunni egallaydi; bitta vazifa uyg'otgichini umumlashtiradigan ko'plab kutishlar bir-birini uyg'otmaydi yoki bekor qilmaydi.
- Faqat `hio_buf`, `hio_sync` va `hio_trait` modullariga tayanadi, aniq uzatish yoki voqea sikliga bog'lanmagan.

## Ishlatish

Uchta modulni alohida kiritish mumkin. Bitta kadrni o'qish:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — istalgan AsyncReadRent uzatish.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id va frame.payload
}
```

So'rov sarlavha blokini dekodlash:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — to'liq sarlavha bloki LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size — bu RFC 9113 6.5.2 bandidagi header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name va field.val — LocalBuf ko'rinishlari.
  }
}
```

Bitta maydonni kodlash:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Umumiy holat o'zgarishini kutish:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfeyslar

- `frame`: `Frame` va `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, shuningdek, kadr turlari, belgilari, xato kodlari, sozlamalar identifikatorlari va o'lcham doimiy'lari.
- `head`：`PendingHead`、`HeadFragErr` va `MAX_EMPTY_FRAG` — bayt chegarasi va bo'sh ramka byudjeti asosida `CONTINUATION` orqali bosqichma-bosqich bosh bloklarini yig'adi.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` va `ENTRY_OVERHEAD`, traq qismi tekshiruvi `trailer_ok`, Huffman kodlash va dekodlash `hio_http_base` orqali qayta eksport qilinadi: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` va `wait`.
- `mux`：mijoz va server uchun umumiy ulanish ko'p kanalli sozlamasi holat mashinasi (`conn::{Conn, Slot, Role, Fail}`), qabul oynasi va kredit hisobi (`flow::{ConnFlow, StreamFlow}`), oqim identifikatorlar makoni (`id::StreamId`), chiqish ramkalar navbati (`out::{Out, MAX_PENDING_CTRL}`), ommaviy yozish vazifalari (`pump::{Writer, write_pump}`, `Unsupported` holatida avtomatik ketma-ketlikka qaytishni qo'llaydi) va oqimni boshqarish orqali matn yuborish (`send::{Env, SendSlot, SendEnd, send_body}`).
