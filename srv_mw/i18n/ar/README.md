[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![الإنجليزية](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![الصينية المبسطة](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

برمجيات وسيطة عامة لـ HTTP في [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): التحقق من عناوين IP الموثوقة للعملاء، وCORS، وتحديد الحد الأقصى لحجم جسم الطلب، وتسجيل مدة الطلب.

تقرأ البرمجية الوسيطة فقط رؤوس الطلبات ونظير الاتصال وخصائص الطلب، ولا تتعرف على تقسيمات RPC أو ملفات تعريف الارتباط الخاصة بالأجهزة أو رموز التحقق؛ لذا يمكن لتطبيقات الخادم العادية ونواة RPC مشاركة نفس الطبقات.

## الميزات

- تحلل `RealIp` عنوان العميل بالتتابع من `CF-Connecting-IP` و`X-Real-IP` والعنصر الأخير من `X-Forwarded-For`، وتدعم صيغة `ip:port` و`[ipv6]:port`. لا تقرأ رؤوس الوكيل إلا عند تفعيل الثقة صراحةً؛ ويجب أن يظهر الرأس ذو القيمة الواحدة مرةً واحدةً فقط وأن يُحلَّل كقيمة كاملة، أما تكراره أو احتواؤه على فواصل فتاؤدي إلى رفضه. يُستخدم أول رأس موجود وفق الترتيب المذكور حصريًّا للتحليل، وإذا لم توجد رؤوس مرشحة أو تعذَّر تحليلها، يُرجع إلى نظيرة الاتصال. وعند الحاجة إلى تحليل رأس بشكل منفصل، استَدْعِ `RealIp::parse_head`.
- تكتب `set_real_ip` قيمة `IpAddr` التي حُلِّلت في خصائص الطلب، بينما تقرأ `real_ip_of` / `real_ip_of_attr` القيمة وتُرجِع إلى النظيرة عند غيابها. وتُغلَّف `Ip` العنوان ضمن قيمة الطلب.
- تستجيب `Cors` برمز `204` لطلبات `OPTIONS` الاستباقية التي تتضمن `Access-Control-Request-Method`، وتُعلن عن الطرق ورؤوس الطلبات المسموح بها؛ أما طلبات `OPTIONS` العادية فتنتقل إلى التوجيه كالمعتاد. تسمح `Cors::new` افتراضيًّا بأي مصدر ولا تتضمن بيانات اعتماد، ولذلك تحمل الاستجابة `*` ولا تحتوي حقول بيانات اعتماد؛ وتُفعَّل بيانات الاعتماد صراحةً عبر `with_credential(true)`، وعندها تُعيد الاستراتيجية العامة مصدر الطلب بدلًا من `*`. وترسل الاستراتيجيات المعتمدة على مصدر الطلب دائمًا `Vary: Origin` حتى لو لم يتضمن الطلب مصدرًا. كما تُرفض أي قيمة مكررة لـ `Origin`؛ إذ لا تُدرج في التحقق المسبق ولا تُعاد في الاستجابة. تدعم `CorsOrigin` أي مصدر، وإعادة مصدر الطلب، وقائمة ثابتة من المصادر. وتسمح رؤوس الطلبات الافتراضية بـ `content-type` فقط، بينما تُضاف الرؤوس الأخرى صراحةً عبر `allow_header`.
- ترفض `BodyLimit` الطلب برمز `413` إذا تجاوز الطول المعلن عنه أو حجم جسم الطلب المستلم الحدَّ الأقصى.
- تُخرج `TraceLog` عبر `log` على الهدف `hio_srv_mw::trace` طريقة الطلب ومساره ورمز الحالة النهائي وعنوان العميل المُحلَّل والمدة المستغرقة، مع إرفاق بيانات مهيكلة بصيغة مفتاح-قيمة تشمل عدد بايتات الاستجابة `byte` ونتيجة التدفق غير الطبيعية `outcome`. بالنسبة للاستجابات غير المتدفقة المخزّنة مؤقتًا، تُؤخذ قيمة `byte` عند عودة البرمجية الوسيطة من `Response::body_len`، أي قبل تطبيق ضغط الخادم المدمج أو ترميز `CompressLayer::new` / `with_cfg` أثناء مرحلة الكتابة؛ وإن استُخدم المكدَّس المخصَّص `CompressLayer::with_stack` مع الرغبة في احتساب الطول بعد ترميز الاستجابة المخزَّنة مؤقتًا، فيُوضَع `CompressLayer::with_stack` داخل نطاق `TraceLog`. أما في الاستجابات المتدفقة العادية وتلك التي تُكتَب رؤوسها لاحقًا، فيُؤجَّل السجل حتى انتهاء التدفق أو إيقافه، وتُسجَّل المدة ورمز الحالة و`byte` بحسب عدد البايتات الفعلية المكتوبة على الشبكة بعد الضغط؛ ويحدَّد مستوى السجل تلقائيًا وفق رمز الحالة ونتيجة التدفق: `Info` أو `Warn` (4xx أو `aborted`) أو `Error` (5xx أو `io_err`)، ولا تُقاس المدة إذا لم يكن الهدف مفعّلًا على مستوى `Error`.

## الاستخدام

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // يجب السماح صراحةً بالمصادر التي تتضمن بيانات اعتماد ورؤوس رموز التحقق
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // الطبقات المسجَّلة لاحقًا تكون في الطبقة الخارجية؛ إذ تُحلِّل RealIp العنوان أولًا حتى تستطيع TraceLog تسجيل عنوان IP الحقيقي للعميل
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

يمكن أيضًا ربط هذه الطبقات مباشرةً بموجّه `hio_srv`.

تتصل `Ip` بنواة RPC عبر المستخرج:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## الواجهات

- `RealIp`: `new` و`trusted` و`with_trusted` و`parse_head`، وتنفذ `Layer`.
- `set_real_ip` و`real_ip_of` و`real_ip_of_attr`: دوال كتابة وقراءة محددة النوع؛ ومفتاح الخاصية ثابت داخلي، ولا يمكن تخزين سوى `IpAddr` فيه.
- `Ip`: توفير `get` إلى جانب حقول العنوان العامة؛ وتنفيذ `hix::Extract` بحيث تستقبل دوال العمل `Ext<Ip>`.
- `Cors` و`CorsOrigin`: `new` و`with_origin` و`allow_method` و`allow_header` و`with_credential` و`with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
