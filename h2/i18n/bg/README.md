[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Английски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Опростен китайски](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Общи за клиента и сървъра на hio примитиви за формата на линията HTTP/2.

Обединява частите, които и двете страни трябва да поддържат еднакви: RFC 7541 HPACK, кодиране и декодиране на рамки според RFC 9113, както и порти за генерационно разпространение върху едно ядро. За буферите се използва единно `hio_buf::LocalBuf`; декодираните полета и товарите на рамките сочат към прозореца за четене на предаването, без допълнително копиране. Модулите са взаимно независими и повикващият код включва само необходимите части.

## Основни характеристики

- Статичната таблица на HPACK се генерира по време на компилиране; кодирането на често използвани полета изисква само едно търсене в таблицата, без сканиране и без аллокации.
- Таблицата на Хафман идва от `hio_http_base`; при декодирането 12-битова бърза таблица извлича наведнъж един или два символа, а за дългите кодове се преминава към побитово декодиране по спецификацията; допълващите битове, вграденият EOS и горната граница за разгъване се проверяват.
- Динамичната таблица съсредоточава байтовете на елементите в един `LocalBufMut` и поддържа цикличен индекс само за дескрипторите; хеш-веригата на имената позволява както точното съвпадение, така и съвпадението само по име да се извършват с един обход.
- Декодерът консумира целия блок със заглавки дори при превишаване на горната граница, зададена от повикващия код, за да гарантира синхронизацията на споделената динамична таблица с отсрещната страна; превишаването води до неуспех само на съответния поток.
- Четецът на рамки използва повторно един и същ прозорец за четене; пълните рамки се разделят директно на изгледи към прозореца, а малките рамки не увеличават броя на четенията и не изискват отделна аллокация.
- Портата за генерационно разпространение използва `Cell<u64>` за записване на генерацията; чакащите първо заменят генерацията и след това се регистрират, така че промяната в състоянието между проверката и регистрацията не води до загуба на събуждане.
- Всяко чакане държи независим възел; множество чакащи, които споделят един и същ събуждащ задачата, не се събуждат или отменят взаимно.
- Зависи само от `hio_buf`, `hio_sync` и `hio_trait` и не е обвързано с конкретен транспорт или цикъл на събитията.

## Използване

Трите модула могат да се включват поотделно. Четене на рамка:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx е произволен AsyncReadRent транспорт.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id и frame.payload
}
```

Декодиране на блок със заглавки на заявка:

```rust
use hio_h2::hpack::HpackDecoder;

// raw е целият блок със заглавки като LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size е header list size от RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name и field.val са изгледи към LocalBuf.
  }
}
```

Кодиране на поле:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Чакане на промяна в споделеното състояние:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейси

- `frame`: `Frame` и `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, както и константи за типове на рамки, флагове, кодове на грешки, идентификатори на настройки и размери.
- `head`：`PendingHead`, `HeadFragErr` и `MAX_EMPTY_FRAG` – инкрементално сглобяване на заглавни блокове, разпратени през `CONTINUATION`, според ограничения в байтове и бюджет за празни кадри.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` и `ENTRY_OVERHEAD`; проверка на крайна част `trailer_ok`; кодиране и декодиране на Хафман се преправят от `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` и `wait`.
- `mux`：обща за клиент и сървър машина на състоянията за мултиплексиране на връзката (`conn::{Conn, Slot, Role, Fail}`), прозорец за приемане и измерване на кредита (`flow::{ConnFlow, StreamFlow}`), пространство за идентификатори на потоци (`id::StreamId`), опашка за изходящи кадри (`out::{Out, MAX_PENDING_CTRL}`), задачи за пакетно записване (`pump::{Writer, write_pump}`, с автоматично последователно отстъпване при `Unsupported`) и изпращане на тялото с контрол на потока (`send::{Env, SendSlot, SendEnd, send_body}`).
