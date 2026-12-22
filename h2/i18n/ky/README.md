[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Жөнөкөй кытай](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio кардары менен сервери орток колдонгон HTTP/2 сызык форматынын примитивдери.

Ал эки тарап тең сөзсүз бирдей болушу керек бөлүктөрдү бириктирет: RFC 7541 HPACK, RFC 9113 кадрларын коддоо жана декоддоо, ошондой эле бир өзөктөгү муундук трансляция дарбазасы. Буферлер үчүн бирдиктүү түрдө `hio_buf::LocalBuf` колдонулат; декоддалган талаалар жана кадрдын жүгү берүүнүн окуу терезесине шилтеме берет, мындан ары көчүрүлбөйт. Модульдар бири-биринен көз карандысыз, чакыруучу өзүнө керек бөлүктөрдү гана кошушат.

## Негизги өзгөчөлүктөрү

- HPACK'тын туруктуу таблицасы компиляция учурунда түзүлөт; кеңири колдонулган талааларды коддоо үчүн таблицадан бир жолу гана издөө-салыштыруу жетиштүү, сканерлөө да, ээлеме бөлүү да талап кылынбайт.
- Huffman таблицасы `hio_http_base` модулунан алынат; декоддоодо 12 биттик тез таблица аркылуу бир-эки символ бир заматта чечилет, узун коддор болсо стандартка ылайык бит сайын декоддоого өтөт; толтуруу биттери, ичине жайгаштырылган EOS жана кеңейтүүнүн жогорку чеги текшерилет.
- Динамикалык таблицада элементтердин байттары бир `LocalBufMut` ичинде топтолот, сүрөттөмөлөр үчүн гана айлампа индекси кармалат; аталыштардын хэш-чынжыры так дал келүүдө да, болгону аталыш боюнча дал келүүдө да бир гана өтүүнү талап кылат.
- Декодер чакыруучу белгилеген чектен ашып кетсе да, башкаруучу блоктун толук мазмунун иштетет, бул бөлүшүлгөн динамикалык таблицанын экинчи тарап менен синхрондуулугун камсыздайт; чектен ашуу тиешелүү агымдын гана ишке ашпай калышына алып келет.
- Кадр окугучу бир эле окуу терезесин кайра колдонот; толук кадр түздөн-түз терезе көрүнүшүнө бөлүнөт, кичине кадрлар окуу санын көбөйтпөйт жана өзүнчө ээлеме бөлүнбөйт.
- Муундук трансляция дарбазасы муундун номерин `Cell<u64>` аркылуу жазат; күтүүчүлөр адегенде муундун номерин жаңыртып, андан соң катталышат, ошондуктан текшерүү менен катталуунун ортосунда болгон абалдын өзгөрүшү ойготууну жоготпойт.
- Ар бир күтүү өзүнө таандык түйүндү кармайт; бир эле тапшырманын ойготкучун бөлүшкөн бир нече күтүү бири-бирин ойготпойт жана күтүүнү жокко чыгарбайт.
- Болгону `hio_buf`, `hio_sync` жана `hio_trait` модульдарына таянат, конкреттүү берүү механизми же окуялар циклине байланбайт.

## Колдонуу

Үч модулдун ар бирин өзүнчө кошууга болот. Бир кадрды окуу:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — каалаган AsyncReadRent берүү объекти.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id жана frame.payload
}
```

Сурам башкаруучу блогуна декоддоо:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — башкаруучу блоктун толук LocalBuf формасындагы мазмуну.
let mut dec = HpackDecoder::new();
// max_list_size — RFC 9113түн 6.5.2 бөлүмүндөгү header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name жана field.val — LocalBuf көрүнүштөрү.
  }
}
```

Бир талааны коддоо:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Бөлүшүлгөн абалдын өзгөрүшүн күтүү:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейстер

- `frame`: `Frame` жана `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, ошондой эле кадрдын түрү, белгилери, ката коддору, жөндөө идентификаторлору жана өлчөмдөрү боюнча туруктуулар.
- `head`：`PendingHead`、`HeadFragErr` жана `MAX_EMPTY_FRAG` — байттык чек жана бош кадрлардын квотасы боюнча `CONTINUATION` аркылуу өтүүчү башкаруу блокторун инкременттүү түрдө бириктирет。
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` жана `ENTRY_OVERHEAD`, соңку бөлүктүн текшерүүсү `trailer_ok`, Huffman коддоо жана декоддоо `hio_http_base` аркылуу кайра экспорттолот: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` жана `wait`.
- `mux`：кардар жана сервер үчүн орток байланыш мультиплекстөө абалдык машинасы（`conn::{Conn, Slot, Role, Fail}`）、кабыл алуу терезеси жана кредитти эсептөө（`flow::{ConnFlow, StreamFlow}`）、агым идентификаторлорунун мейкиндиги（`id::StreamId`）、чыгуучу кадрлар кезеги（`out::{Out, MAX_PENDING_CTRL}`）、топтомдук жазуу тапшырмалары（`pump::{Writer, write_pump}`，`Unsupported` учурунда автоматтык кезектүү артка кайтууну колдойт）жана агым башкаруусу боюнча маалымат жөнөтүү（`send::{Env, SendSlot, SendEnd, send_body}`）。
