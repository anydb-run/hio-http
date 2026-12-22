[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Китайский](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Примитивы линейного формата HTTP/2, общие для клиента и сервера hio.

Здесь объединены компоненты, которые обе стороны должны поддерживать идентично: HPACK (RFC 7541), кодирование и декодирование фреймов (RFC 9113), а также шлюз поколенческого вещания на одном ядре. Все буферы используют `hio_buf::LocalBuf`; декодированные поля и полезная нагрузка фреймов указывают на окно чтения транспорта без дополнительного копирования. Модули независимы; вызывающая сторона подключает только нужные компоненты.

## Основные особенности

- Статическая таблица HPACK генерируется на этапе компиляции; кодирование часто используемых полей требует лишь однократного поиска — без сканирования и выделения памяти.
- Таблица Хаффмана берётся из `hio_http_base`; при декодировании 12-битная быстрая таблица позволяет за один шаг извлечь один–два символа, для длинных кодов используется стандартное побитовое декодирование. Проверяются биты дополнения, встроенный EOS и предел развёртывания.
- В динамической таблице байты записей собраны в одном `LocalBufMut`, для дескрипторов поддерживается лишь кольцевой индекс; цепочка хэшей имён позволяет и точному, и совпадению только по имени завершиться одним проходом.
- Даже при превышении лимита вызывающей стороны декодер продолжает потреблять весь блок заголовков, поддерживая синхронизацию общей динамической таблицы с удалённой стороной; превышение приводит к сбою только соответствующего потока.
- Читатель фреймов повторно использует одно и то же окно чтения: полные фреймы просто разбиваются на представления окна, для малых фреймов не растёт ни число чтений, ни выделяется дополнительная память.
- Шлюз поколенческого вещания использует `Cell<u64>` для хранения номера поколения; ожидающий сначала фиксирует номер, затем регистрируется, поэтому изменения состояния между проверкой и регистрацией не приводят к потере пробуждения.
- Каждое ожидание владеет отдельным узлом; несколько ожидающих, использующих один и тот же механизм пробуждения задачи, не пробуждают и не отменяют друг друга.
- Зависит только от `hio_buf`, `hio_sync` и `hio_trait`, без привязки к конкретному транспорту или циклу событий.

## Использование

Три модуля можно подключать по отдельности. Чтение фрейма:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — любой транспорт, реализующий AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id и frame.payload
}
```

Декодирование блока заголовков запроса:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — полный блок заголовков в LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size — это header list size из RFC 9113, § 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name и field.val — представления LocalBuf.
  }
}
```

Кодирование поля:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Ожидание изменения общего состояния:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейсы

- `frame`: `Frame` и `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, а также константы типов фреймов, флагов, кодов ошибок, идентификаторов настроек и размеров.
- `head`: `PendingHead`, `HeadFragErr` и `MAX_EMPTY_FRAG` — пошаговое объединение блоков заголовков, пересекающих `CONTINUATION`, с учётом лимита в байтах и квоты на пустые кадры.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` и `ENTRY_OVERHEAD`; проверка хвостовой части — `trailer_ok`; кодирование и декодирование Хаффмана экспортируются из `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` и `wait`.
- `mux`: общая для клиента и сервера конечная машина состояний мультиплексирования соединений (`conn::{Conn, Slot, Role, Fail}`), окно приёма и учёт кредитов (`flow::{ConnFlow, StreamFlow}`), пространство идентификаторов потоков (`id::StreamId`), очередь исходящих кадров (`out::{Out, MAX_PENDING_CTRL}`), задачи пакетной записи (`pump::{Writer, write_pump}` с автоматическим последовательным откатом при `Unsupported`) и отправка содержимого с учётом управления потоком (`send::{Env, SendSlot, SendEnd, send_body}`).
