[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![الإنجليزية](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![الصينية المبسطة](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

طبقة بايتات HTTP/1.1 المشتركة بين عميل hio وخادمه لتقسيم الإطارات.

يُحلَّل تنسيق الأسلاك نفسه في كلا الاتجاهين، لذا لا يُحتفظ إلا بنسخة واحدة من نواة التحليل الحسّاسة أمنياً: تقسيم أسطر الحقول، ونافذة القراءة المسبقة، وفكّ ترميز الإرسال المقطّع (chunked)، وطَيّ حقول الاتصال/تقسيم الإطارات. تأتي جداول رموز RFC 9110 ومسح بايتات التحكم من [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)، وهي مشتركة مع HTTP/2 وHTTP/3. ولا تحتفظ كل طبقة بروتوكول إلا بسطر البداية الخاصّ بها وسياسة الاتجاه ورسم أخطائها.

## الميزات الأساسية

- يحدّد مسح بايتات التحكم المشترك ثمانية بايتات دفعة واحدة بحجم الكلمة الآلية، وتُولَّد جداول الرموز (token) أثناء الترجمة.
- أسماء الحقول وقيمها جميعها نطاقات بايتات ضمن نافذة القراءة، ولا يُنسخ المحتوى عند تقسيم الحقول.
- تتقدّم نافذة القراءة إلى الموضع المستهلك فقط دون نقل البايتات، ويُقسَّم الرأس الكامل مباشرةً إلى عروض بلا نسخ (zero-copy) على الكتلة نفسها.
- يحتفظ ماسح الرؤوس التزايدي الوحيد بمؤشّر السطر وكشف CRLF والسطر الفارغ، وعدد الحقول، وحدَّين أقصيين؛ ولا يُقدِّم العميل والخادم سوى سطر البداية وسياسة الاتجاه وإنشاء الأخطاء.
- يُنفَّذ طيُّ حقول `Connection` و`Content-Length` و`Transfer-Encoding` مرّة واحدة داخل هذه الوحدة (crate)، ويختار الطرفان فقط سياسة الطول المكرَّر والترميز المجهول.
- لا يحتفظ مفكّك ترميز chunked إلا بآلة الحالة، بينما تُوفّر طبقة الاتصال نافذة القراءة والإرسال ومهلة الانتهاء.
- يُميِّز نوع خطأ واحد بين التهريب وأخطاء البروتوكول وأخطاء الحقول وتجاوز الحدّ وEOF وانتهاء المهلة وفشل الإرسال، ويُرسم كلٌّ من الطرفين الأخطاء إلى نوع الخطأ الخاصّ به.
- تعتمد فقط على `hio_buf` و`hio_exec` و`hio_trait`، ولا ترتبط بناقِل محدّد أو حلقة أحداث.

## الاستخدام

تقسيم سطر حقول:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// يستعير field.name وfield.val بايتات الإدخال.
```

قراءة الرأس على أيّ ناقِل ينفّذ `AsyncReadRent`، ثمّ قراءة جسم chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// استمرّ في ملء نافذة القراءة حتى تشمل الرأس الكامل، ثمّ استخرج الرأس.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // سلِّم البايتات إلى المستدعي، ثمّ استهلكها.
  body.consume(cnt);
}
```

## الواجهات

- القواعد النحوية: `is_tchar` و`is_token` و`field_split` و`trim_ows` و`check_trailer` و`has_bad_ctl` و`has_bad_field_ctl` و`find_byte` و`find_lf` و`find_colon`.
- النطاقات: `Span` و`HeaderSpan` و`HeaderView` و`Field` و`INLINE_SPAN_CNT`.
- طيُّ تقسيم الإطارات: `Framing` و`FramingErr` و`ContentLenPolicy`.
- نافذة القراءة: `Recv`.
- مسح الرؤوس: `HeadScan` و`HeadLine`.
- الجسم: `BodyMode` و`BodyReader` و`H1Cfg` و`DEFAULT_MAX_HEAD_LEN`.
- الأخطاء: `FrameErr` و`TXT_BARE_LF`، بالإضافة إلى نصوص `text` المشتركة بين العميل والخادم.
