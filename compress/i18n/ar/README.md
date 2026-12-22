[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![الصينية المبسطة](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

عقد ترميز محتوى HTTP مشترك بين عميل hio وخادمه.

تتولى هذه الحزمة ثلاث مهام فقط يحتاجها كل طرف في HTTP ولا ينبغي لحزم البروتوكول النصي البحت أن تتحملها: رموز ترميز RFC 9110، ومُساوِم `Accept-Encoding`، وسمات الترميز وفكّ الترميز بلا `dyn` مع تطبيقات Zstandard وBrotli وgzip. تقع فوق حزم القواعد النحوية البحتة وتحت `hio_srv` و`hio_req`، فلا يفرض تحليل شرائح الحقول وحدها استيراد ترميز الإطارات أو وقت التشغيل.

## الميزات الأساسية

- يمثّل `Encoding` الرموز `identity` و`zstd` و`br` و`gzip` وأي رمز مخصص من نوع `Custom(&'static str)`. تُقارَن الرموز المخصَّصة بحسب عدم الحساسية لحجم الحرف وفق رموز HTTP، لكنها لا تُعدّ مساوية للمتغيرات المدمجة.
- تحلِّل `parse_content_encoding_buf` قائمة `Content-Encoding` في مرور واحد إلى مخزَّن مؤقت مملوك للمستدعي (يكفي أن يكون على المكدَّس، دون تخصيص أي ذاكرة)، وترفض ما ليس رمزًا، والترميزات غير المعروفة، وعدد الطبقات التي تتجاوز السعة المتبقية؛ أما `parse_content_encoding_li` فهي مدخل مماثل يُلحق النتائج في `Vec`.
- تنفِّذ `negotiate_accept_encoding` الفقرة 12.5.3 من RFC 9110، مع بقاء كل الحالات على المكدَّس. تغطي الترميزات الدقيقة `*`، وترفض `q=0` صراحةً، وتتخطَّى قيم `q` غير الصالحة، وعند تساوي الأوزان يعلو الترتيب حسب `pref_li` الخاص بالخادم؛ أما `*` فتُسنِد صلاحية فقط، وتبقى النتيجة دائمًا عنصرًا من قائمة التفضيلات.
- تُوزَّع `Codec` و`OneShotEncoder` و`StreamEncoder` و`StreamDecoder` جميعًا توزيعًا ثابتًا. تجمع `CodecChain` أي عدد من الطبقات معتمدةً `NoCodec` كعنصر إنهاء، دون الحاجة إلى `Box<dyn ...>`.
- تفرض `DecodeLimit` حدودًا على النافذة المنزلقة والمخرجات التراكمية وعدد الطبقات المتداخلة قبل دخول البايتات غير الموثوقة إلى المُرمِّز/المُفكِّك.
- يستخدم Zstandard مكتبة `mzstd`، مع كتابة صريحة لـ `window_log <= 23` (الحد الأقصى 8 MiB وفق RFC 9659، إلزامي في Chrome 123+ وFirefox 126+)، ويستعمل `ZSTD_e_flush` لدفع التفريغ المتزامن.
- يستخدم Brotli مكتبة `brotli` بنطاق جودة `0..=11` و`lgwin <= 22`؛ ويتشارك gzip مع zlib من RFC 1950 (أي `deflate`) في الواجهة الخلفية `zlib-rs` بلغة Rust البحتة ضمن `flate2`. يكتب الترميز وفكّ الترميز مباشرةً في سعة الهدف لتجنُّب النسخ الزائدة، ويدعم gzip تعدُّد الأعضاء مع مشاركة جميع الأعضاء ميزانية مخرجات واحدة.
- لا تربط `default-features = false` أي واجهة خلفية للضغط. يمكن بناء `zstd` و`br` دون `std`؛ أما `gzip` و`deflate` فتشتركان `std` لأن `flate2` لا يوفِّر وضع `no_std`.

## الاستخدام

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## الواجهات

- رموز الترميز: `Encoding` (مع `as_token` و`from_token` و`is_compress` و`priority`)، و`is_token` و`is_tchar` و`trim_ows` و`parse_content_encoding_buf` و`parse_content_encoding_field_li` (تدمج كل قيمة حقل متكررة تباعًا في المخزَّن نفسه).
- المساومة: `negotiate_accept_encoding` و`negotiate_accept_encoding_owned` و`NEGOTIATE_MAX_PREF`.
- سمات الترميز وفكّ الترميز: `Codec` و`OneShotEncoder` و`StreamEncoder` و`StreamDecoder` و`DecodeStep`.
- التجميع الثابت: `CodecStack` و`CodecChain` و`NoCodec` و`ChainEncoder` و`ChainDecoder` و`PassEncoder` و`PassDecoder`.
- الحدود: `DecodeLimit` و`DEFAULT_MAX_WINDOW_BYTE` و`DEFAULT_MAX_OUTPUT_BYTE` و`DEFAULT_MAX_LAYER_CNT`.
- الخوارزميات المدمجة (حسب مفاتيح الميزات): `BuiltinCodec` و`BuiltinOneShot` و`BuiltinStream` و`BuiltinDecoder` و`DEFAULT_PREF_LI` و`zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}` و`br::{BrCfg, BrCodec}` و`gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}` و`deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (تتطلَّب تفعيل ميزة `deflate`، ولا تُضاف إلى قائمة المساومة الافتراضية).
- الأخطاء: `CompressError`.
