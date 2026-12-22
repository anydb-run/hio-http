[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Қытайша (жеңілдетілген)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio клиенті мен сервері ортақ пайдаланатын HTTP мазмұнын кодтау келісімі.

Бұл пакет әрбір HTTP нүктесіне қажет, алайда таза желілік протокол пакеті атқармауы тиіс үш міндетті ғана орындайды: RFC 9110 кодтау токендері, `Accept-Encoding` келіссөзін жүргізуші және ешқандай `dyn` қолданбайтын кодтау/кодтан шығару Trait-тері мен Zstandard, Brotli және gzip іске асырылымдары. Ол таза грамматикалық пакеттердің үстінде, ал `hio_srv` мен `hio_req`-тің астында орналасқан, сондықтан тек өрістерді талдауға арналған слайстар кадрларды кодтау/кодтан шығару немесе жұмыс уақытын міндетті түрде енгізбейді.

## Негізгі ерекшеліктері

- `Encoding` — `identity`, `zstd`, `br`, `gzip` және кез келген `Custom(&'static str)` токенін білдіреді. Жеке токендердің теңдігі HTTP токендеріне тән регистрге тәуелсіз салыстыру арқылы анықталады, бірақ олар ішкі нұсқалармен тең болмайды.
- `parse_content_encoding_buf` бір өтуде `Content-Encoding` тізімін шақырушының өз буферіне (стекте де жеткілікті, нөлдік бөлінбес) талдайды; токен емес кодтауларды, белгісіз кодтауларды және қалған сыйымдылықтан асатын қабаттар санын қабылдамайды; `parse_content_encoding_li` — осыны `Vec`-ке қосатын аналогты кіру нүктесі.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 талаптарын іске асырады, барлық күйі стекте сақталады. Нақты кодтаулар `*` белгісін толық жауып қамтиды, `q=0` анық бас тарту ретінде қабылданады, жарамсыз `q` бар элементтер өткізіліп жіберіледі, ал бірдей салмақтарда сервердің `pref_li` реті бойынша жеңімпаз таңдалады; `*` тек құқық береді, ал нәтиже әрқашан басымдық тізіміндегі элемент болады.
- `Codec`, `OneShotEncoder`, `StreamEncoder` және `StreamDecoder` — бәрі статикалық түрде бағытталады. `CodecChain` кез келген қабаттарды `NoCodec` аяқтаушы буынымен біріктіреді, сондықтан `Box<dyn ...>` қажет емес.
- `DecodeLimit` сенімсіз байттар кодтау/кодтан шығару құрылғысына түсер алдында сырғымалы терезені, жинақталған шығысты және қабаттар санын шектейді.
- Zstandard үшін `mzstd` қолданылады, `window_log <= 23` мәні анық жазылады (RFC 9659-дағы 8 MiB шегі; Chrome 123+ және Firefox 126+ міндетті түрде қолдайды), ал синхронды тазарту `ZSTD_e_flush` арқылы іске асырылады.
- Brotli үшін `brotli` қолданылады, quality ауқымы `0..=11`, `lgwin <= 22`; gzip және RFC 1950 zlib (`deflate`) бірге `flate2`-тің таза Rust `zlib-rs` артқы интерфейсін пайдаланады. Кодтау/кодтан шығару мақсатты сыйымдылыққа тікелей жазылып, артық көшірулер болдырмайды; соның ішінде gzip бірнеше мүшені қолдап, барлық мүшелерге бір шығыс бюджетін ортақ пайдалануға мүмкіндік береді.
- `default-features = false` кезінде ешқандай сығу артқы интерфейсі байланыстырылмайды. `zstd` мен `br` `std` болмай тұра құрастырыла алады; `gzip` пен `deflate` `std`-ті қажет етеді, өйткені `flate2`-тің `no_std` режимі жоқ.

## Қолдану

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

- Кодтау токендері: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (қайталанған әрбір өріс мәнін бір буферге кезекпен біріктіреді).
- Келіссөз: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Кодтау/кодтан шығару Trait-тері: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Статикалық біріктіру: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Шектеулер: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ішкі алгоритмдер (ескертпелер арқылы қосылады): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ескертпесін қосу қажет, әдеттегі келіссөз тізіміне енгізілмейді).
- Қателер: `CompressError`.
