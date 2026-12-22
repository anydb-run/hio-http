[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англиски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Поедноставен кинески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Заеднички примитиви за форматот на линијата HTTP/2 за клиентот и серверот на hio.

Ги обединува деловите што мора да останат исти кај двете страни: HPACK од RFC 7541, кодирање и декодирање на рамки од RFC 9113, како и генерациониот широкообемни вентил на едно јадро. Баферите еднакво користат `hio_buf::LocalBuf`, а декодираните полиња и товарот на рамките упатуваат кон прозорецот за читање на преносот, без дополнително копирање. Модулите се меѓусебно независни, па повикувачот ги воведува само потребните делови.

## Клучни карактеристики

- Статичката табела на HPACK се генерира за време на компајлирање, па кодирањето на често користените полиња бара само една проверка во табелата, без скенирање ниту алокација.
- Хафмановата табела доаѓа од `hio_http_base`; при декодирање, брзата табела од 12 бита извлекува еден или два симбола одеднаш, а за долгите кодови се враќа на стандардното побитно декодирање. Проверка поминава и за пополнителните битови, вградениот EOS и горната граница за проширување.
- Динамичката табела ги собира байтевите на записите во еден `LocalBufMut`, при што за дескрипторите се одржува само прстенест индекс; синџирот на хеш-вредности на имињата овозможува и прецизното совпаѓање и совпаѓањето само по име да се извршат со едно преминување.
- Дури и кога ќе ја надмине горната граница зададена од повикувачот, декодерот ги обработува целосните блокови заглавја, со што се гарантира синхронизација на заедничката динамичка табела со спротивниот крај; надминувањето на границата предизвикува неуспех само на соодветниот тек.
- Читачот на рамки го користи истиот прозорец за читање; целосните рамки директно се претвораат во поглledi врз прозорецот, а малите рамки не го зголемуваат бројот на читања ниту бараат посебна алокација.
- Генерациониот широкообемни вентил го бележи бројот на генерации со `Cell<u64>`; чекачите прво го заменуваат бројот на генерации, па потоа се регистрираат, така што промените на состојбата што се случуваат меѓу проверката и регистрацијата не го пропуштаат будењето.
- Секој чекач задржува независен јазол, па повеќе чекачи што ја делат истата будилна задача не се будат ниту откажуваат еден од друг.
- Се потпира само на `hio_buf`, `hio_sync` и `hio_trait`, без врзување за конкретен пренос или циклус на настани.

## Употреба

Трите модули може да се воведат одделно. Читање на една рамка:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx е произволен пренос што го реализира AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id и frame.payload
}
```

Декодирање на блокот заглавја на барањето:

```rust
use hio_h2::hpack::HpackDecoder;

// raw е целосниот блок заглавја во LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size е header list size од RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name и field.val се погледи врз LocalBuf.
  }
}
```

Кодирање на едно полиње:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Чекање на промена на заедничката состојба:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфејси

- `frame`: `Frame` и `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, како и константи за типови на рамки, ознаки, кодови на грешки, ознаки на поставувања и димензии.
- `head`: `PendingHead`, `HeadFragErr` и `MAX_EMPTY_FRAG`, инкрементално спојување на блокови на заглавја низ `CONTINUATION`, според лимитот на бајти и буџетот за празни рамки.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` и `ENTRY_OVERHEAD`, проверка на завршен дел `trailer_ok`; Хафманово кодирање и декодирање се реизвезуваат од `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` и `wait`.
- `mux`: делена меѓу клиент и сервер состојбена машина за мултиплексирање на врски (`conn::{Conn, Slot, Role, Fail}`), прозорец за примачење и мерење на кредит (`flow::{ConnFlow, StreamFlow}`), простор за ID на текови (`id::StreamId`), ред на излезни рамки (`out::{Out, MAX_PENDING_CTRL}`), задачи за групно запишување (`pump::{Writer, write_pump}`, со автоматско последователно враќање за `Unsupported`) и испраќање на содржина под контрола на протокот (`send::{Env, SendSlot, SendEnd, send_body}`).
