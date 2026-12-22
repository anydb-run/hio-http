[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Инглиз](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Гарби чын](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio клиентлары белән серверлары уртак куллана торган HTTP/2 сызык форматы примитивлары.

Ул ике якның да бердәй булырга тиешле өлешләрен бергә җыя: RFC 7541 HPACK, RFC 9113 кадрларын кодлау-декодлау, шулай ук бер ядро өстендә нәселләр буенча трансляция капкасы. Буферлар өчен бердәм рәвештә `hio_buf::LocalBuf` кулланыла; декодланган кырлар белән кадр йөкләмәләре күчерүнең уку тәрәзәсенә күрсәтелә, кабат күчерү таләп ителми. Модульләр бер-берсеннән бәйсез, чакыручы як кирәкле өлешләрне генә кертеп ала.

## Төп үзенчәлекләр

- HPACK статик таблицасы компиляция вакытында төзелә; еш кулланыла торган кырларны кодлау өчен таблицадан бер тапкыр гына эзләп табу җитә, сканерлау яки хәтер бүлеп бирү таләп ителми.
- Huffman таблицасы `hio_http_base` модуленнән алына; декодлауда 12 битле тиз таблица берьюлы бер яки ике символны чишә, ә озын кодлар өчен стандарт буенча битмә-бит декодлауга күчә; тутыру битлары, эчкә урнаштырылган EOS һәм ачу чиге тикшерелә.
- Динамик таблица элементларның байтларын бер `LocalBufMut` эчендә туплый һәм әйләнмә индексны барыс дескрипторлар өчен генә алып бара; исемнәрнең хэш-чылбыры төгәл туры килүне дә, исем буенча гына эзләүне дә бер тапкыр гына үтү белән башкара.
- Декодер, чакыручы билгеләгән чиктән артса да, башлык блогын тулысынча куллана, шуның белән уртак дина
- Кадр укучы бер үк уку тәрәзәсен кабат куллана; тулы кадрлар турыдан-туры тәрәзә күренешләренә киселә, кечкенә кадрлар уку санын арттырмый һәм алар өчен аерым урын бүленми.
- Буын тарату капкасы `Cell<u64>` ярдәмендә буын санын теркәп бара; көтүчеләр башта буын санын яңартып, аннары теркәлә — тикшерү белән теркәү арасында килеп чыккан хәл үзгәрешләре уятуны югалтмый.
- Һәр көтү үзенә аерым төен тотып тора; бер үк бурыч уятучысын уртаклашучы берничә көтү бер-берсен уятмый һәм юкка чыгармый.
- Тик `hio_buf`, `hio_sync` һәм `hio_trait` гына таяна; конкрет тапшыру яки вакыйгалар циклына бәйләнми.

## Куллану

Өч модульне аерым кертеп була. Бер кадрны уку:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — теләсә кайсы AsyncReadRent тапшыруы.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id һәм frame.payload
}
```

Сорау башкаблогын декодлау:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — тулы башкаблок LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size — RFC 9113 6.5.2 бүлегендәге header list size.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name һәм field.val — LocalBuf күренешләре.
  }
}
```

Бер кырны кодлау:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Уртак хәл үзгәрүен көтү:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейс

- `frame`: `Frame` һәм `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, шулай ук кадр төрләре, билгеләре, хата кодлары, көйләү идентификаторлары һәм үлчәм константалары.
- `head`: `PendingHead`, `HeadFragErr` һәм `MAX_EMPTY_FRAG` — байтлар чиге һәм буш кадрлар бюджеты нигезендә `CONTINUATION` баш блокларын аша инкременталь рәвештә өстәп берләштерә.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` һәм `ENTRY_OVERHEAD`, өстәмә өлеш тикшерүе `trailer_ok`, Huffman кодлау-декодлау `hio_http_base` аша яңадан чыгарыла: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` һәм `wait`.
- `mux`: клиент һәм сервер өчен уртак тоташуның күп юнәлешле куллану халәт машинасы (`conn::{Conn, Slot, Role, Fail}`), кабул итү тәрәзәсе һәм кредитны исәпләү (`flow::{ConnFlow, StreamFlow}`), агым идентификаторлары киңлеге (`id::StreamId`), чыгарыла торган кадрлар чираты (`out::{Out, MAX_PENDING_CTRL}`), күпләп язу бурычы (`pump::{Writer, write_pump}`, `Unsupported` очрагында автоматик рәтле кире кайтуны хуплый) һәм агым контроле белән тән җибәрү (`send::{Env, SendSlot, SendEnd, send_body}`).
