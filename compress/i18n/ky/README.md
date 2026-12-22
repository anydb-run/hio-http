[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Жөнөкөйлөштүрүлгөн кытай](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio кардары менен сервери орток колдонуучу HTTP мазмун коддоо келишими.

Бул пакет ар бир HTTP чекитине зарыл болгон, бирок таза линиялык протоколдук пакеттер тарабынан алып жүрүшү керек эмес үч нерсени гана аткарат: RFC 9110 коддоо токендери, `Accept-Encoding` сүйлөшүүчүсү, ошондой эле нөл `dyn` колдонуучу коддоо-чечүү Trait'тери жана Zstandard, Brotli, gzip ишке ашыруулары. Ал таза грамматикалык пакеттердин үстүндө, `hio_srv` менен `hio_req` үстүндө жайгашкандыктан, талаалардын слайстарын гана талдоо кадрларды коддоо-чечүүнү же иштөө убактысын сөзсүз киргизүүгө алып келбейт.

## Негизги өзгөчөлүктөр

- `Encoding` `identity`, `zstd`, `br`, `gzip` жана каалагандай `Custom(&'static str)` токендерин билдирет. Ылайыкташтырылган токендердин теңдештиги HTTP токендери сыяктуу баш тамгаларга карабастан салыштырылат, бирок алар ичинен киргизилген варианттар менен тең болбойт.
- `parse_content_encoding_buf` `Content-Encoding` тизмесин бир гана өтүүдө чакыруучунун өз буферине (стекте жетиштүү, нөл бөлүштүрүү) талдап жазат; токен эмес нерселерди, белгисиз коддоолорду жана калган сыйымдуулуктан ашкан катмарлардын санын четке кагат; `parse_content_encoding_li` болсо ошол эле киргизүүнү `Vec`ке кошот.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 бөлүмүн ишке ашырат, бардык абалдар стекте сакталат. Так коддоолор `*` белгисин камтыйт, `q=0` ачыктан-ачык четке кагылат, жараксыз `q` болсо тиешелүү элементти өткөрүп жиберет; бирдей салмактагы варианттардан сервердин `pref_li` иретине жараша жеңүүчү тандалат; `*` белгиси болгону укук берет, натыйжа дайыма артыкчылыктуу тизмедеги элемент болот.
- `Codec`, `OneShotEncoder`, `StreamEncoder` жана `StreamDecoder` толугу менен статикалык жол менен бөлүштүрүлөт. `CodecChain` каалагандай катмарларды `NoCodec` менен аяктап бириктирет, `Box<dyn ...>` талап кылынбайт.
- `DecodeLimit` ишенимсиз байттар коддоо-чечүүчүгө кире электе жылыма терезенин көлөмүн, жалпы чыгарылышты жана катмарлардын санын чектейт.
- Zstandard үчүн `mzstd` колдонулат, терезе логарифми `window_log <= 23` деп ачык белгиленет (RFC 9659 боюнча 8 MiB чек, Chrome 123+ жана Firefox 126+ муну сөзсүз талап кылат), ал эми `ZSTD_e_flush` аркылуу синхрондуу жаңыртуу ишке ашырылат.
- Brotli үчүн `brotli` колдонулат, сапат аралыгы `0..=11`, `lgwin <= 22`; gzip жана RFC 1950 zlib (`deflate`) `flate2` китепканасынын таза Rust `zlib-rs` аркасын бирге колдонушат. Коддоо-чечүү максаттуу сыйымдуулукка түздөн-түз жазылып, ашыкча көчүрүүлөрдөн алыс болот; gzip бир нече мүчөнү колдоп, бардык мүчөлөргө бирдей чыгарылыш бюджетин бөлүштүрөт.
- `default-features = false` эч кандай кысуу аркасын байланыштырбайт. `zstd` жана `br` `std` жок шартта да курулат; `gzip` жана `deflate` `std`ни талап кылат, анткени `flate2`дин `no_std` режиминде иштеген варианты жок.

## Колдонуу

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

## Интерфейстер

- Коддоо токендери: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (кайталанып келген ар бир талаа маанисин кезектешип бирдей буферге бириктирет).
- Сүйлөшүү: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Коддоо-чечүү Trait'тери: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статикалык бириктирүү: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Чектөөлөр: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ичинен киргизилген алгоритмдер (өзгөчөлүктөрдүн ачылышына жараша): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` өзгөчөлүгүн активдештирүү талап кылынат, ал эми алар демейки сүйлөшүү тизмесине киргизилбейт).
- Ката: `CompressError`.
