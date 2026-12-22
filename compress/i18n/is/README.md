[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Enska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Einfölduð kínverska](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Samþykki um HTTP-efnisþjöppun sem hio-afliður og hio-þjónn deila.

Þessi pakki sér aðeins um þrjú atriði sem hvert HTTP-endapunktur þarf en hreinir samskiptareglupakkar ættu ekki að bera: RFC 9110 þjöppunartákn, `Accept-Encoding`-samráðstæki og þjöppunar- og afþjöppunar-Trait án `dyn`, ásamt útfærslum fyrir Zstandard, Brotli og gzip. Hann er staðsettur yfir hreinum málfræðipökkum en undir `hio_srv` og `hio_req`, þannig að skurður sem einungis greinir svið verður ekki þvingaður til að koma inn rammaþjöppun eða keyrsluumsjón.

## Helstu eiginleikar

- `Encoding` táknar `identity`, `zstd`, `br`, `gzip` og hvaða `Custom(&'static str)`-tákn sem er. Jafngildi sérsniðinna táknanna er metið með stærðarónæmum samanburði HTTP-tákna, en þau verða ekki jöfn innbyggðu útgáfunum.
- `parse_content_encoding_buf` greinir `Content-Encoding`-listann í einni umferð inn í skiljendur-eigið buffert (á staknum er nóg, engin úthlutun), hafnar ógildum táknum, óþekktum þjöppunum og fleiri lögum en laus rúmd leyfir; `parse_content_encoding_li` er sams konar inngangur sem bætir niðurstöðunum við `Vec`.
- `negotiate_accept_encoding` útfærir RFC 9110 §12.5.3 og allir seðlar eru á staknum. Nákvæm þjöppun nær yfir `*`, `q=0` hafnar greinilega, ógilt `q` sleppir atriðinu og jafnir vægi vinna samkvæmt röð `pref_li` þjónsins; `*` gefur aðeins heimild en niðurstöðun er alltaf ein af atriðunum í forgangslistanum.
- `Codec`, `OneShotEncoder`, `StreamEncoder` og `StreamDecoder` eru öll stöðugt úthlutað. `CodecChain` sameinar hvaða lögum sem er með `NoCodec` sem lokaeiningu, án þess að þurfa `Box<dyn ...>`.
- `DecodeLimit` takmarkar rennandi glugga, safnað úttak og fjölda innfelldra laga áður en óáreiðanlegir bitar fara inn í þjöppunaraðgerðirnar.
- Zstandard notar `mzstd`, skrifar skýrt `window_log <= 23` (8 MiB hámarkið í RFC 9659, sem Chrome 123+ og Firefox 126+ krefjast) og knýr samstillta uppfærslu með `ZSTD_e_flush`.
- Brotli notar `brotli`, gæðabil `0..=11`, `lgwin <= 22`; gzip og RFC 1950 zlib (`deflate`) deila hreinni Rust-`zlib-rs`-bakhlið `flate2`-innar, þjöppun og afþjöppun skrifa beint í markrúmd til að forðast óþarfa afritun, þar sem gzip styður fleiri meðlimi en lætur alla deila sömu úttaksfjárveitingu.
- `default-features = false` tengir enga þjöppunarbakhlið. `zstd` og `br` má byggja án `std`; `gzip` og `deflate` krefjast `std`, því `flate2` hefur enga `no_std`-stillingu.

## Notkun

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

## Viðmót

- Þjöppunartákn: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (sameinar hvert endurtekið byrjunarvirki í sömu buffert í röð).
- Samráð: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Þjöppunar- og afþjöppunar-Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Stöðug samsetning: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Takmarkanir: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Innbyggðir reiknir (stýrðir af eiginleikastillingum): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (krefst þess að `deflate`-eiginleiki sé virkaður, ekki tekin með í sjálfgefna samráðslistann).
- Villa: `CompressError`.
