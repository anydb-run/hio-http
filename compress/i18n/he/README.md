[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![סינית מפושטת](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

מסמך הסכם קידוד תוכן HTTP משותף ללקוח ולשרת של hio.

חבילה זו אחראית רק לשלושה דברים שכל נקודת קצה של HTTP זקוק להם אך חבילת פרוטוקול טהורה אינה אמורה לשאת: סימני קידוד של RFC 9110, מתווך `Accept-Encoding`, וכן Trait לקידוד ולפירוק ללא `dyn` ויישומים עבור Zstandard, Brotli ו-gzip. היא ממוקמת מעל חבילת התחביר הטהורה ומתחת ל-`hio_srv` ול-`hio_req`, ולכן ניתוח של נתחי שדות בלבד אינו מחייב להכניס קידוד/פירוק של מסגרות או זמן הרצה.

## מאפיינים מרכזיים

- `Encoding` מייצג את `identity`, `zstd`, `br`, `gzip` וכל סימן `Custom(&'static str)` שמוגדר מחדש. השוואת שוויון בין סימנים מותאמים אישית מתבצעת ללא הבחנת אותיות לפי כללי הסימנים של HTTP, אך הם אינם שווים לגרסאות המובנות.
- `parse_content_encoding_buf` מנתח במעבר אחד את רשימת `Content-Encoding` אל בופר שהקורא מחזיק (גם ערימת קריאה מספיקה, ללא הקצאה), ודוחה סימנים שאינם טוקנים, קידודים לא מוכרים ומספר שכבות החורג מהקיבולת שנותרה; `parse_content_encoding_li` הוא נקודת כניסה דומה שמצמידה את התוצאות ל-`Vec`.
- `negotiate_accept_encoding` מיישם את RFC 9110 §12.5.3, כאשר כל המצבים נשמרים בערימת הקריאה. קידוד מדויק מכסה את `*`, `q=0` דוחה במפורש, `q` לא חוקי מדלג על איבר זה, ובמשקלים שווים מנצח לפי הסדר שב-`pref_li` של השרת; `*` מקבל רק הרשאה, והתוצאה תמיד היא איבר מתוך רשימת ההעדפות.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ו-`StreamDecoder` כולם מבצעים הפעלה סטטית. `CodecChain` משלב שכבות שונות תוך שימוש ב-`NoCodec` כיחידת סיום, ללא צורך ב-`Box<dyn ...>`.
- `DecodeLimit` מגביל את החלון החלק, את הפלט המצטבר ואת מספר השכבות המקונות לפני שהבתים הלא-אמינים נכנסים למקודד או למפענח.
- Zstandard משתמש ב-`mzstd`, כותב במפורש `window_log <= 23` (הגבול העליון של 8 MiB לפי RFC 9659, שנכפה ב-Chrome 123+ וב-Firefox 126+), ומפעיל רענון סינכרוני באמצעות `ZSTD_e_flush`.
- Brotli משתמש ב-`brotli`, עם טווח איכות `0..=11` ו-`lgwin <= 22`; gzip ו-zlib של RFC 1950 (`deflate`) משתפים את אותו מנוע Rust טהור `zlib-rs` של `flate2`. הקידוד והפירוק כותבים ישירות לקיבולת היעד כדי להימנע מהעתקות מיותרות, כאשר gzip תומך במספר חברים ומאפשר לכל החברים לשתף את אותו תקציב פלט.
- `default-features = false` אינו מקשר שום מנוע קידוד. `zstd` ו-`br` ניתנים לבנייה ללא `std`; `gzip` ו-`deflate` מחייבים `std`, משום ש-`flate2` אינו כולל מצב `no_std`.

## שימוש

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

## ממשקים

- סימני קידוד: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (מאחד לכל בופר את כל ערכי הכותרת המופיעים שוב ושוב).
- משא ומתן: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits לקידוד ולפירוק: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- שילוב סטטי: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- גבולות: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- אלגוריתמים מובנים (בהתאם למתגי התכונות): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (דורש הפעלת התכונה `deflate` ואינו נכלל ברשימת המשא ומתן המוגדרת כברירת מחדל).
- שגיאות: `CompressError`.
