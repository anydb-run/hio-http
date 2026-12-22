[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Англійська](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Спрощена китайська](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Примітиви формату лінії HTTP/2, спільні для клієнта та сервера hio.

У ній зібрані частини, які обидві сторони мають зберігати узгодженими: HPACK з RFC 7541, кодування та декодування кадрів з RFC 9113, а також генератор розсилання поколінь на одному ядрі. Для буферів уніфіковано використання `hio_buf::LocalBuf`; розкодовані поля та навантаження кадрів указують на вікно читання передавання — копіювання більше не відбувається. Модулі незалежні один від одного; викликач підключає лише ті частини, які йому потрібні.

## Основні особливості

- Статичну таблицю HPACK генерується на етапі компіляції, тому кодування частовживаних полів потребує лише одноразового пошуку в таблиці — без сканування чи виділення пам'яті.
- Таблиця Хаффмана надходить із `hio_http_base`; під час декодування 12-бітова швидка таблиця за один крок розшифровує один або два символи, а для довгих кодів здійснюється перехід до стандартного побітового декодування. Перевіряються заповнювальні біти, вкладений EOS та верхня межа розгортання.
- У динамічній таблиці байти записів зосереджено в одному `LocalBufMut`, а для дескрипторів підтримується лише кільцевий індекс; ланцюжок хешування назв забезпечує точне та часткове (лише за назвою) зіставлення всього за один прохід.
- Декодер навіть за перевищення встановленої викликачем межі повністю опрацьовує блок заголовків, щоб зберегти синхронізацію спільної динамічної таблиці з протилежним кінцем; перевищення межі призводить лише до відмови відповідного потоку.
- Зчитувач кадрів повторно використовує одне й те саме вікно читання: повні кадри безпосередньо розбиваються на перегляди вікна, а для малих кадрів не збільшується кількість зчитувань і не виділяється окрема пам'ять.
- Генератор розсилання поколінь використовує `Cell<u64>` для запису номеру покоління; очікувачі спочатку замінюють номер покоління, а потім реєструються, тому зміни стану між перевіркою та реєстрацією не призводять до втрати пробудження.
- Кожне очікування утримує власний вузол, тому кілька очікувань, які спільно використовують один пробуджувач завдань, не пробуджують і не скасовують одне одного.
- Залежить лише від `hio_buf`, `hio_sync` та `hio_trait`; без прив'язки до конкретного передавання чи циклу обробки подій.

## Використання

Три модулі можна підключати окремо. Зчитування одного кадру:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — будь-яке передавання AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id та frame.payload
}
```

Декодування блоку заголовків запиту:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — пов
let mut dec = HpackDecoder::new();
// max_list_size — це header list size з розділу 6.5.2 RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name і field.val — це представлення LocalBuf.
  }
}
```

Кодування поля:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Очікування зміни спільного стану:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Інтерфейс

- `frame`: `Frame` та `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, а також типи кадрів, прапорці, коди помилок, ідентифікатори налаштувань і константи розмірів.
- `head`: `PendingHead`, `HeadFragErr` та `MAX_EMPTY_FRAG` — інкрементальне збирання блоків заголовків, що поширюються на кілька кадрів `CONTINUATION`, відповідно до байтового ліміту та бюджету порожніх кадрів.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` та `ENTRY_OVERHEAD`, перевірка хвостової частини `trailer_ok`, кодування та декодування Хаффмана реекспортуються з `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` та `wait`.
- `mux`: спільна для клієнта й сервера машина станів мультиплексування з'єднання (`conn::{Conn, Slot, Role, Fail}`), вікно приймання та облік кредитів (`flow::{ConnFlow, StreamFlow}`), простір ідентифікаторів потоків (`id::StreamId`), черга вихідних кадрів (`out::{Out, MAX_PENDING_CTRL}`), завдання пакетного запису (`pump::{Writer, write_pump}`, що підтримує автоматичне послідовне повернення при `Unsupported`) та відправка тіла з керуванням потоком (`send::{Env, SendSlot, SendEnd, send_body}`).
