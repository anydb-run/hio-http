# hio_h3

تنفيذ HTTP/3 وQPACK بناءً على طبقة النقل [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

تنفّذ crate إطارات RFC 9114 وتدفقات التحكم والتدفقات ثنائية الاتجاه للطلبات، فضلًا عن الجدول الثابت وQPACK والجدول الديناميكي المحدود الذي تتشاركه جميع الطلبات ضمن الاتصال نفسه وفق RFC 9204. يشغل كل اتصال خط QUIC واحدًا فقط، وتبقى جميع التدفقات على النواة المُلِكة لها، ولا يحتوي مسار الطلب على `Arc` أو أقفال أو كائنات `dyn` أو future مُغَلَّفة.

## تقييم الأداء

يُجرى مقارنة شاملة من طرف إلى طرف عبر خادم البروتوكولات المزدوجة في [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). تُنفَّذ الاختبارات محليًا، وجميع القيم الظاهرة في الطرفية نتائج قياس فعلية:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## الميزات الأساسية

- تنفيذ إطارات `DATA` و`HEADERS` و`CANCEL_PUSH` و`SETTINGS` و`PUSH_PROMISE` و`GOAWAY` و`MAX_PUSH_ID` الواردة في RFC 9114.
- يجب أن يكون الإطار الأول في تدفق التحكم هو `SETTINGS`؛ ويُرفض تكرار التدفقات الأحادية المهمة، وتُرفض الطلبات الجديدة وفق رقم التدفق في `GOAWAY`.
- لا يعلن العميل أبدًا عن `MAX_PUSH_ID`، ويُغلق الاتصال بـ `H3_ID_ERROR` عند استلام `PUSH_PROMISE` أو تدفق دفع؛ أما الخادم فيرفض أي `PUSH_PROMISE` مستلم بـ `H3_FRAME_UNEXPECTED`.
- تُتجاهل بأمان أنواع الإطارات غير المعروفة وأنواع إطارات GREASE وخيارات الإعدادات غير المعروفة؛ أما أرقام الإطارات المحجوزة في HTTP/2 فتُرفض بـ `H3_FRAME_UNEXPECTED`.
- يضمّ QPACK الجدول الثابت والأعداد الصحيحة المبوّبة والسلاسل المشفّرة بـ Huffman المشتركة عبر [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) والتدفقات الأحادية للمُشفِّر وفك التشفير وإدراج الجدول الديناميكي والنسخ والاستبدال الحلقي وتأكيد الأجزاء وإلغاء التدفق وزيادة عداد الإدراج. أما أسماء الحقول وقيمها الطويلة غير المُشفّرة بـ Huffman فتُستخدَم من مخزن إطار HEADERS مباشرةً دون نسخ لكل حقل على حدة.
- عندما لم يصل بعد عداد الإدراج المطلوب لجزء الحقول، ينتظر التدفق المُشفِّر لدى الطرف الآخر؛ وبمجرد وصول العناصر تُفكّ شيفرتها فورًا، مع الالتزام بالحد الأقصى المُعلَن للتدفقات المحظورة.
- يقدّم المُشفِّر العداد المُستلم للإدراج مع تأكيد كل مقطع، وبعد استنفاد نافذة إدخالات الجدول الديناميكي لهذا العداد، يتوقف عن إدراج المزيد في الجدول الديناميكي، ولن يقرأ الطرف الآخر قيمة Required Insert Count على أنها قيمة التفافية.
- توفّر أنماط اتصال الخادم والعميل رؤوس الطلبات وأجسام الطلبات المتدفقة والتذييلات (trailer) والاستجابات المتدفقة و`GOAWAY`.
- يحلّل الخادم رؤوس الطلبات بشكل مستقل لكل تدفق طلب، فلا تعيق الرؤوس البطيئة التدفقات المقبولة لاحقًا.
- عند استبعاد جسم طلب أو استجابة لم يُكتمل قراءته، يُرسل `STOP_SENDING` إلى الطرف الآخر، محرِّرًا بذلك حصص التحكم في التدفق والاتصال.
- يقيّد `read_timeout` فقط مصافحة التدفقات الأحادية وقراءةً واحدة على تدفق الطلب أو الاستجابة؛ أما تدفقات التحكم وQPACK المنشأة فتبقى صامتةً لفترات طويلة، لذا لا يُعدّ مهلةً لخيول الاتصال.
- يقيّد `head_timeout` المدة الإجمالية لقراءة رأس كامل، من بدء القراءة (بما فيها انتظار أول بايت) حتى اكتمال فكّ شفرة الحقول، بما فيها انتظار الحظر في QPACK؛ فلا تحتلّ الرؤوس البطيئة أو المحظورة مهمة المعالجة لفترة طويلة، بينما تبقى قراءة الجسم خاضعةً لـ `read_timeout` فقط.
- أثناء كتابة الاستجابة وانتظار الكتلة التالية، يُراقَب `STOP_SENDING` من الطرف الآخر في آنٍ واحد؛ وعند إلغاء التدفق يُستيقظ المُنتِج فورًا للخروج.
- تُتحقَّق من رؤوس الطلب وفق RFC 9114: يجب أن تكون أسماء الرؤوس بأحرف صغيرة، وألّا تبدأ قيم الحقول أو تنتهي بـ SP أو HTAB، وأن تسبق الرؤوس الوهمية الحقول العادية، وألّا تتكرر الرؤوس الوهمية، ويُمنَع حقول القفزات، كما يُفتَّش في `content-length`.

## الاستخدام

يوجد مثال كامل قابل للتشغيل في `examples/echo.rs`؛ يُنشئ نقطة نهاية QUIC ذاتية التوقيع، يعالج طلبًا واحدًا، ثم يطبع الاستجابة.

بعد اكتمال مصافحة QUIC، يقوم الخادم بما يلي:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

العميل:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

يجب أن تتضمن إعدادات TLS الخاصة بـ QUIC قيمة `hio_h3::ALPN_H3` ضمن `alpn_protocols`.

## الواجهات

- `H3ServerConn`: `accept` و`accept_request` و`take_request` و`goaway` و`goaway_with` و`accepted_max` و`stop` و`finish` و`close` و`peer_setting` و`peer_addr` و`fail`.
- `H3ClientConn`: `connect` و`request` و`open_request` و`goaway_id` و`peer_setting` و`conn`.
- `H3Request`: `peer` و`head` و`body` و`send` و`into_part`.
- `RequestBody`: `next_chunk` و`read_all` و`trailer_li` و`content_length`.
- `ResponseWriter`: `write_head` و`write_data` و`write_chunk` و`finish` و`reset` و`stopped` و`fail`.
- `H3ResponseReader`: `recv_head` و`next_chunk` و`read_all` و`cancel` و`trailer_li`.
- `H3Response`: `status` و`header_li` و`body` و`trailer_li`.
- `H3ConnCfg`: `max_head_len` و`max_header_cnt` و`max_body_len` و`read_timeout` و`head_timeout` و`qpack_max_table_capacity` و`qpack_blocked_stream`.
- `H3Setting`: إعدادات إطار `SETTINGS` لدى الطرف الآخر.
- `QpackEncoder` و`QpackDecoder`: `new` و`encode` و`decode` و`feed_encoder` و`feed_decoder` و`take_pending`.
- `DynTable` و`STATIC_TABLE` و`static_entry`: الجدول الديناميكي والمدخلات الثابتة في RFC.
- `HeaderField`، `RequestHead`، `ResponseHead` و`validate_field`：أنواع الرؤوس بعد فكّ الترميز والتحقق من صياغة الحقول.
- `response_from_field` و`trailer_from_field`: يُحلِّلان مقطع رأس الاستجابة ومقطع trailer، مع إجراء فحص نحوي واحد فقط لكل حقل، كما يُحلَّل `content-length` ضمن الفحص نفسه.
- `Error`، `Result`، `code` و`ALPN_H3`：أنواع الأخطاء وثوابت البروتوكول.
