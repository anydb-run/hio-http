[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![સરળ ચીની](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio ક્લાઇન્ટ અને સર્વર દ્વારા સામૂહિક રૂપે અપનાવવામાં આવતા HTTP કન્ટેન્ટ એન્કોડિંગ કરાર.

આ પેકેજ માત્ર એવી ત્રણ બાબતોનું સંભાળે છે જે દરેક HTTP એન્ડપોઇન્ટને જરૂરી છે પરંતુ શુદ્ધ લાઇન-પ્રોટોકોલ પેકેજ ધારણ કરવું જોઈએ નહીં: RFC 9110 એન્કોડિંગ ટોકન, `Accept-Encoding` નેગોશિએટર, તથા શૂન્ય `dyn` ધરાવતા એન્કોડ/ડિકોડ Trait અને Zstandard, Brotli, gzip ના અમલીકરણો. તે શુદ્ધ વ્યાકરણ પેકેજની ઉપર અને `hio_srv` તથા `hio_req` ની નીચે સ્થિત છે; તેથી ફક્ત ફીલ્ડના સ્લાઇસનું વિશ્લેષણ કરતા કોડને ફ્રેમ એન્કોડ/ડિકોડ અથવા રનટાઇમ ફરજિયાતપણે સામેલ કરવાની જરૂર પડતી નથી.

## મુખ્ય લક્ષણો

- `Encoding` એ `identity`, `zstd`, `br`, `gzip` તથા કોઈપણ `Custom(&'static str)` ટોકનને દર્શાવે છે. કસ્ટમ ટોકનની સમાનતા HTTP ટોકનના કેસ-અસંવેદનશીલ તુલના મુજબ નક્કી થાય છે, પરંતુ તે અંતર્નિહિત વેરિએન્ટ્સ સાથે સમાન ગણાતું નથી.
- `parse_content_encoding_buf` એક જ પસારમાં `Content-Encoding` યાદીનું વિશ્લેષણ કરીને કોલરના પોતાના બફરમાં (સ્ટેક પર પણ યોગ્ય, શૂન્ય એલોકેશન) સંગ્રહિત કરે છે; તે નોન-ટોકન, અજાણી એન્કોડિંગ અને બાકીની ક્ષમતાથી વધુ સ્તરો ધરાવતી યાદીઓને નકારી કાઢે છે. `parse_content_encoding_li` એ જ પ્રવેશબિંદુ છે જે `Vec` માં ઉમેરે છે.
- `negotiate_accept_encoding` RFC 9110 §12.5.3 નો અમલ કરે છે અને તેની સંપૂર્ણ સ્થિતિ સ્ટેક પર જ રહે છે. ચોક્કસ એન્કોડિંગ `*` ને આવરી લે છે, `q=0` સ્પષ્ટપણે નકારે છે, અમાન્ય `q` ધરાવતી આઇટમ છોડી દે છે અને સમાન વજન ધરાવતી આઇટમોમાં સર્વરના `pref_li` ક્રમ પ્રમાણે વિજેતા પસંદ થાય છે; `*` ને માત્ર અધિકાર આપવામાં આવે છે અને પરિણામ હંમેશાં પસંદગી યાદીનું એક તત્ત્વ હોય છે.
- `Codec`, `OneShotEncoder`, `StreamEncoder` અને `StreamDecoder` બધા સંપૂર્ણપણે સ્થિર-ડિસ્પેચ થાય છે. `CodecChain` કોઈપણ સ્તરોને `NoCodec` ને અંતિમ એકમ તરીકે લઈને સંયોજિત કરે છે અને તેમાં `Box<dyn ...>` ની જરૂર પડતી નથી.
- `DecodeLimit` અવિશ્વસનીય બાઇટ્સ એન્કોડ/ડિકોડરમાં પ્રવેશે તે પહેલાં સ્લાઇડિંગ વિન્ડો, સંચિત આઉટપુટ અને નેસ્ટેડ સ્તરોની સંખ્યા મર્યાદિત કરે છે.
- Zstandard માટે `mzstd` નો ઉપયોગ થાય છે અને `window_log <= 23` સ્પષ્ટપણે લખવામાં આવે છે (RFC 9659 ની 8 MiB મહત્તમ મર્યાદા, જે Chrome 123+ અને Firefox 126+ માં ફરજિયાત છે); તેને `ZSTD_e_flush` દ્વારા સમકાલીન ફ્લશિંગ માટે ચલાવવામાં આવે છે.
- Brotli માટે `brotli` નો ઉપયોગ થાય છે, જેમાં quality ની સીમા `0..=11` અને `lgwin <= 22` છે; gzip અને RFC 1950 zlib (`deflate`) સામૂહિક રીતે `flate2` ના શુદ્ધ Rust `zlib-rs` બેકએન્ડનો ઉપયોગ કરે છે. એન્કોડિંગ અને ડિકોડિંગ સીધાં લક્ષ્ય ક્ષમતામાં લખાય છે, જેથી અનાવશ્યક નકલ ટાળી શકાય; તેમાં gzip બહુ-સભ્ય ફાઇલોને સપોર્ટ કરે છે અને તમામ સભ્યો એક જ આઉટપુટ બજેટ શેર કરે છે.
- `default-features = false` કોઈપણ કમ્પ્રેશન બેકએન્ડને લિંક કરતું નથી. `zstd` અને `br` ને `std` વિના પણ બિલ્ડ કરી શકાય છે; `gzip` અને `deflate` માં `std` ની જરૂર પડે છે, કારણ કે `flate2` માં `no_std` મોડ નથી.

## ઉપયોગ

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

## ઇન્ટરફેસ

- એન્કોડિંગ ટોકન: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (પુનરાવર્તિત થતા દરેક ફીલ્ડ-વેલ્યૂને ક્રમશઃ એક જ બફરમાં સંયોજિત કરે છે).
- નેગોશિએશન: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- એન્કોડ/ડિકોડ Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- સ્થિર સંયોજન: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- મર્યાદાઓ: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- અંતર્નિહિત એલ્ગોરિધમ (ફીચર સ્વિચ પ્રમાણે): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ફીચર સક્રિય કરવું જરૂરી છે; તે ડિફૉલ્ટ નેગોશિએશન યાદીમાં સામેલ નથી).
- ત્રુટિ: `CompressError`.
