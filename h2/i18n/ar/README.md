[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![الإنجليزية](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![الصينية المبسطة](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

أصليات تنسيق خط HTTP/2 المشتركة بين عميل وخادم hio.

تجمع هذه الوحدة الأجزاء التي يجب أن يتفق عليها الطرفان معًا: HPACK وفق RFC 7541، وترميز/فك ترميز الإطارات وفق RFC 9113، وبوابة البث المتعاقب على نواة واحدة. تستخدم المخازن المؤقتة بشكل موحد `hio_buf::LocalBuf`، وتُشير الحقول المفكوكة وأحمال الإطارات إلى نافذة قراءة الإرسال من دون نسخ. الوحدات مستقلة عن بعضها، ولا يستورد المستدعي سوى الأجزاء التي يحتاجها.

## الميزات الأساسية

- يتم إنشاء الجدول الثابت لـ HPACK أثناء الترجمة، ولا يتطلب ترميز الحقول شائعة الاستخدام سوى بحث واحد في الجدول، من دون مسح أو تخصيص.
- تُستمد جداول هوفمان من `hio_http_base`؛ ويستخدم فك الترميز جدولًا سريعًا بحجم 12 بت لاستخراج رمز أو رمزين دفعة واحدة، بينما تعود الرموز الطويلة إلى فك الترميز المعياري بتًا ببت؛ كما يتم التحقق من بتات الحشو وEOS المضمنة والحد الأقصى للتوسيع.
- تجمع الجداول الديناميكية بايتات الإدخالات داخل `LocalBufMut` واحد، ولا تحافظ إلا على فهرس دائري للمُعرِّفات؛ وتتيح سلسلة تجزئة الأسماء إجراء المطابقة الدقيقة ومطابقة الأسماء وحدها بمرور واحد فقط.
- حتى لو تجاوز حد المستدعي، يستهلك مفكك الترميز كتلة الرأس كاملةً لضمان التزامن بين الجدول الديناميكي المشترك والطرف الآخر؛ ولا يؤدي تجاوز الحد إلا إلى فشل التدفق المعني.
- يعيد قارئ الإطارات استخدام نافذة القراءة نفسها، ويحوّل الإطارات الكاملة مباشرةً إلى عروض داخل النافذة، فلا تزيد الإطارات الصغيرة عدد عمليات القراءة ولا تتطلب تخصيصًا منفصلًا.
- تستخدم بوابة البث المتعاقب `Cell<u64>` لتسجيل الجيل؛ ويستبدل المنتظرون الجيل أولًا ثم يسجلون، فلا تُفقد التنبيهات الناتجة عن تغيرات الحالة التي تحدث بين التحقق والتسجيل.
- يحتفظ كل انتظار بعقدة مستقلة، ولا يؤدي الانتظار المتعدد الذي يشترك في منبّه المهام نفسه إلى تنبيه المشاركين أو إلغاء بعضهم بعضًا.
- تعتمد فقط على `hio_buf` و`hio_sync` و`hio_trait`، ولا ترتبط بنقل أو حلقة أحداث محددة.

## الاستخدام

يمكن استيراد الوحدات الثلاث كلٌّ على حدة. لقراءة إطار:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx هو أي نقل يدعم AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind وframe.flag وframe.id وframe.payload
}
```

لفك ترميز كتلة رأس الطلب:

```rust
use hio_h2::hpack::HpackDecoder;

// raw هي كتلة الرأس الكاملة من نوع LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size هو حجم قائمة الترويسة (header list size) الوارد في القسم 6.5.2 من RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name وfield.val هما عرضان من نوع LocalBuf.
  }
}
```

لترميز حقل:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

لانتظار تغير الحالة المشتركة:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## الواجهات

- `frame`: `Frame` و`FrameReader`، و`read_frame`، و`read_frame_bounded`، و`body_range`، و`read_u32`، و`frame_buf`، و`head_buf`، و`data_head`، و`goaway_payload`، و`setting_frame`، بالإضافة إلى أنواع الإطارات والعلامات ورموز الأخطاء ومعرّفات الإعدادات وثوابت الأبعاد.
- `head`: يُجمّع `PendingHead` و`HeadFragErr` و`MAX_EMPTY_FRAG` كتلَ رؤوسٍ عبر إطارات `CONTINUATION` تدريجيًا وفق حدّ البايتات الأقصى ومخصّص الإطارات الفارغة.
- `hpack`: `HpackEncoder` و`HpackDecoder` و`DecodedBlock` و`HpackField` و`HpackError` و`MAX_DYNAMIC_TABLE_SIZE` و`ENTRY_OVERHEAD`، والتحقق من المقطع الختامي عبر `trailer_ok`، ويُعاد تصدير ترميز وفكّ ترميز Huffman من `hio_http_base`: `huffman_encode`، و`huffman_encode_into`، و`huffman_len`، و`huffman_decode`.
- `gate`: `Gate::new` و`ver` و`bump` و`wait`.
- `mux`: آلة حالة تعدّد الإرسال عبر الاتصال المشتركة بين العميل والخادم (`conn::{Conn, Slot, Role, Fail}`)، ونافذة الاستقبال وقياس الائتمان (`flow::{ConnFlow, StreamFlow}`)، ومساحة معرّفات التدفقات (`id::StreamId`)، وطابور الإطارات الصادرة (`out::{Out, MAX_PENDING_CTRL}`)، ومهامّ الكتابة المجمّعة (`pump::{Writer, write_pump}`، مع تراجع تلقائيّ تسلسليّ عند `Unsupported`)، وإرسال محتوى مضبوط التّدفق (`send::{Env, SendSlot, SendEnd, send_body}`).
