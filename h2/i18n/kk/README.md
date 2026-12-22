[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Қытайша](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio клиенті мен сервері ортақ пайдаланатын HTTP/2 желілік форматының примитивтері.

Ол екі тарап та міндетті түрде бірдей болуы тиіс бөліктерді бірге жинайды: RFC 7541 HPACK, RFC 9113 кадрларын кодтау/декодтау және бір ядродағы буындық хабар тарату қақпасы. Буферлер үшін бірыңғай `hio_buf::LocalBuf` қолданылады; декодталған өрістер мен кадр пайымы деректерді оқу терезесіне сілтеме жасайды, қайталап көшіру қажет емес. Модульдер бір-бірінен тәуелсіз, ал шақырушы тек қажетті бөліктерді енгізеді.

## Негізгі ерекшеліктері

- HPACK статикалық кестесі компиляция кезінде жасалады; жиі қолданылатын өрістерді кодтау үшін кестеден бір рет іздеу жеткілікті, сканерлеу де, аллокация да қажет емес.
- Huffman кестесі `hio_http_base` модулінен алынады; декодтау кезінде 12 биттік жедел кесте бір мезгілде бір немесе екі символды шешеді, ал ұзын кодтар стандартқа сәйкес бит-битпен декодтауға ауысады; толықтыру биттері, кірістірілген EOS және кеңейту шегі міндетті түрде тексеріледі.
- Динамикалық кесте жазбалардың байттарын бір `LocalBufMut` ішінде шоғырландырады және тек сипаттамалар үшін шеңберлік индексті ұстайды; атаулардың хэш-тізбегі дәл сәйкестік пен тек атау бойынша сәйкестік үшін де бір реттік өту жеткілікті болуын қамтамасыз етеді.
- Декодтаушы шақырушы белгілеген шектен асса да, бас блогының толығын тұтынады, бұл ортақ динамикалық кестенің қарсы тараппен синхронды болуын қамтамасыз етеді; шектен асу тек тиісті ағынның сәтсіз аяқталуына әкеледі.
- Кадр оқығышы бір оқу терезесін қайта пайдаланады; толық кадрлар тікелей терезе көрінісіне бөлінеді, ал кіші кадрлар оқу санын арттырмайды және жеке аллокация жасалмайды.
- Буындық хабар тарату қақпасы буын санын `Cell<u64>` арқылы жазып ұстайды; күтушілер алдымен буын санын жаңартып, содан кейін тіркеледі, сондықтан тексеру мен тіркеу арасында болған күй өзгерістерінен ояру хабары жоғалмайды.
- Әр күту тәуелсіз түйінді ұстайды; бір оятушы міндетті ортақ пайдаланатын бірнеше күтуші бір-бірін оятпайды немесе бір-бірін тоқтатпайды.
- Тек `hio_buf`, `hio_sync` және `hio_trait` модульдеріне сүйенеді, нақты деректер тасымалдауына немесе оқиғалар цикліне байланбайды.

## Қолдану

Үш модульді жеке-жеке енгізуге болады. Бір кадрды оқу:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — кез келген AsyncReadRent тасымалдаушысы.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id және frame.payload
}
```

Сұрау бас блогын декодтау:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — бас блогының толық LocalBuf нұсқасы.
let mut dec = HpackDecoder::new();
// max_list_size — RFC 9113 6.5.2 бөліміндегі header list size мәні.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name және field.val — LocalBuf көріністері.
  }
}
```

Бір өрісті кодтау:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Ортақ күй өзгерісін күту:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Интерфейстер

- `frame`: `Frame` және `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, сондай-ақ кадр түрлері, белгілері, қате кодтары, баптау идентификаторлары және өлшем тұрақтылары.
- `head`：`PendingHead`、`HeadFragErr` және `MAX_EMPTY_FRAG` — байт шегі мен бос кадр квотасына сүйеніп, `CONTINUATION` арқылы таралған бас бөліктерді кезең-кезеңімен біріктіреді。
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` және `ENTRY_OVERHEAD`, соңғы бөліктің тексеруі `trailer_ok`, Huffman кодтау/декодтау функциялары `hio_http_base` арқылы қайта экспортталады: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` және `wait`.
- `mux`：клиент пен сервер үшін ортақ байланыс мультиплексорының күй машинасы (`conn::{Conn, Slot, Role, Fail}`), қабылдау терезесі мен кредит өлшеуі (`flow::{ConnFlow, StreamFlow}`), ағын идентификатор кеңістігі (`id::StreamId`), шығатын кадрлар кезегі (`out::{Out, MAX_PENDING_CTRL}`), топтап жазу тапсырмалары (`pump::{Writer, write_pump}`, `Unsupported` болған кезде автоматты реттік қайтаруды қолдайды) және ағын реттеу мәтінін жіберу (`send::{Env, SendSlot, SendEnd, send_body}`)۔
