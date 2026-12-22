[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Беларуская](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Прынцыпы фармату лінійкі HTTP/2, агульныя для кліента і сервера hio.

Яно аб'ядноўвае разам часткі, якія абодва бакі павінны захоўваць аднолькавымі: RFC 7541 HPACK, RFC 9113 кадаванне і дэкадаванне кадраў, а таксама брама шыравання пакаленняў на адным ядры. Для ўсіх буфераў аднастайна выкарыстоўваецца `hio_buf::LocalBuf`; дэкадаваныя палі і нагрузка кадраў указваюць на акно чытання перадачы, без дадатковага капіравання. Модулі незалежныя адзін ад аднаго, і выклікальнік падключае толькі патрэбныя часткі.

## Асноўныя асаблівасці

- Статычная табліца HPACK генеруецца на этапе кампіляцыі; кадаванне часта выкарыстоўваных палёў патрабуе толькі аднаразовага пошуку ў табліцы, без сканавання і выдзялення.
- Табліца Хафмана бярэцца з `hio_http_base`; дэкадаванне з дапамогай 12-бітовай хуткай табліцы аднаразова вызначае адзін або два сімвалы, а для доўгіх кодаў пераходзіць да стандартнага пабітовага дэкадавання; правяраюцца пазіцыі запаўнення, убудаваны EOS і верхняя мяжа разгортвання.
- У дынамічнай табліцы байты запісаў згрупаваны ў адным `LocalBufMut`; для дэскрыптараў падтрымліваецца толькі кольцавы індэкс; хэш-ланцужок імён дазваляе і дакладнаму супадзенню, і супадзенню толькі па імені выконва
- Дэкадэроўшчык спажывае цэлы блок загалоўкоў нават пры перавышэнні верхняй мяжы, зададзенай выклікаючым бакам, каб забяспечыць сінхранізацыю агульнай дынамічнай табліцы з аддаленым бокам; перавышэнне мяжы прыводзіць толькі да збою адпаведнага патоку.
- Чытальнік кадраў паўторна выкарыстоўвае адно і тое ж акно чытання: цэлыя кадры непасрэдна разбіваюцца на віджакі акна, а малыя кадры не павялічваюць колькасць чытанняў і не патрабуюць асобнага выдзялення.
- Шлюз рэтрансляцыі пакаленняў выкарыстоўвае `Cell<u64>` для запісу нумара пакалення; чакальнік спачатку атрымлівае нумар пакалення, а потым рэгіструецца, таму змены стану, якія адбыліся паміж праверкай і рэгістрацыяй, не прывядуць да страты абуджэння.
- Пры кожным чаканні выкарыстоўваецца асобны вузел, таму некалькі чаканняў, якія дзеляцца адным і тым жа абуджальнікам задачы, не абуджаюць і не адмяняюць адно адно.
- Залежыць толькі ад `hio_buf`, `hio_sync` і `hio_trait`, не звязаны з канкрэтным транспартам або цыклам падзей.

## Выкарыстанне

Тры модулі можна падключаць асобна. Чытанне аднаго кадра:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — любы транспарт з AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id і frame.payload
}
```

Дэкадаванне блока загалоўкоў запыту:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — цэлы блок загалоўкоў у выглядзе LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size — гэта памер спісу загалоўкаў паводле раздзела 6.5.2 RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name і field.val — гэта віды LocalBuf.
  }
}
```

Кадаванне поля:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Чакаем змяненне агульнага стану:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Інтэрфейс

- `frame`: `Frame` і `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, а таксама тыпы кадраў, сцягі, коды памылак, ідэнтыфікатары налад і канстанты памераў.
- `head`: `PendingHead`, `HeadFragErr` і `MAX_EMPTY_FRAG` — інкрыментальнае злучэнне блокаў загалоўкаў на працягу `CONTINUATION` з улікам абмежавання па байтах і квоты на пустыя кадры.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` і `ENTRY_OVERHEAD`, праверка канцавога сегмента `trailer_ok`; кадаванне і дэкадаванне Хафмана экспартаваны з `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` і `wait`.
- `mux`: машына становаў шматканальнага пераключэння злучэнняў, агульная для кліента і сервера (`conn::{Conn, Slot, Role, Fail}`), акно прыёму і ўлік крэдыту (`flow::{ConnFlow, StreamFlow}`), прастора ідэнтыфікатараў патокаў (`id::StreamId`), чарга выхадных кадраў (`out::{Out, MAX_PENDING_CTRL}`), задачы пакетнага запісу (`pump::{Writer, write_pump}`, з аўтаматычным паслядоўным вяртаннем пры `Unsupported`) і адпраўка асноўнай часткі з кантролем патоку (`send::{Env, SendSlot, SendEnd, send_body}`).
