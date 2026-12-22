[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Kiingereza](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Kichina Rahisi](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Mkataba wa uwekaji kodhi wa maudhui ya HTTP unaoshirikiwa kati ya kizuiazi na seva ya hio.

Kifurushi hiki kinahudumu mambo matatu pekee ambayo kila ncha ya HTTP inahitaji, lakini ambayo kifurushi cha protokoli ya safu ya mstari hakipaswi kubeba: tokeni za uwekaji kodhi za RFC 9110, mpangalizi wa `Accept-Encoding`, pamoja na Trait za uwekaji na utenganishaji kodhi zisizo na `dyn` na utekelezaji wa Zstandard, Brotli, gzip. Kiko juu ya kifurushi cha kanuni za lugha tu na chini ya `hio_srv` na `hio_req`; kwa hiyo, sehemu inayochanganua tu uga haijalazimishwa kuingiza uwekaji na utenganishaji wa fremu au mazingira ya uendeshaji.

## Sifa kuu

- `Encoding` inawakilisha tokeni za `identity`, `zstd`, `br`, `gzip` na `Custom(&'static str)` yoyote. Ulinganishaji wa tokeni za kawaida hufuata kanuni ya kutofautisha herufi kubwa na ndogo ya tokeni za HTTP, lakini hazitafanana na aina zilizojengwa ndani.
- `parse_content_encoding_buf` hupitia orodha ya `Content-Encoding` mara moja na kuichanganua katika bhafu ya mteja mwenyewe (inatosha iwe juu ya steke, bila ugawaji wowote), hiki hukaata tokeni zisizofaa, aina zisizojulikana za uwekaji kodhi na tabaka zilizozidi nafasi iliyosalia; `parse_content_encoding_li` ni kuingilia sawa la kuongeza matokeo katika `Vec`.
- `negotiate_accept_encoding` hutekeleza RFC 9110 §12.5.3, huku hali zote zikihifadhiwa juu ya steke. Uwekaji kodhi sahihi hufunika `*`, `q=0` hukataliwa waziwazi, `q` isiyofaa hupitishwa bila kuchukua kipengele hicho, na vipimo vinavyo na uzani sawa hushindwa kwa kuzingatia mpangilio wa `pref_li` ya seva; `*` hupewa mamlaka tu, na matokeo daima huwa kipengele kilichoko katika orodha ya mapendeleo.
- `Codec`, `OneShotEncoder`, `StreamEncoder` na `StreamDecoder` zote hutumia ugawaji tuli. `CodecChain` hujumuisha tabaka zozote kwa kutumia `NoCodec` kama kitengo cha mwisho, bila kuhitaji `Box<dyn ...>`.
- `DecodeLimit` huweka mipaka kwenye dirisha linalosogea, matokeo yaliyokusanywa na idadi ya tabaka vinavyoingizwa kabla ya byte zisizotegemewa kuingia kwenye kifaa cha uwekaji na utenganishaji kodhi.
- Zstandard hutumia `mzstd`, huku `window_log <= 23` ikiandikwa waziwazi (kikomo cha 8 MiB cha RFC 9659, ambacho Chrome 123+ na Firefox 126+ vinakilazimisha), na `ZSTD_e_flush` hutumiwa kuchochea kusasisha kwa wakati halisi.
- Brotli hutumia `brotli`, ikiwa na masafa ya ubora ya `0..=11` na `lgwin <= 22`; gzip na zlib ya RFC 1950 (`deflate`) zote hutumia sehemu ya nyuma ya `zlib-rs` ya Rust safi ya `flate2`. Uwekaji na utenganishaji kodhi huandikwa moja kwa moja katika nafasi iliyopangwa ya lengo ili kuepuka nakala zisizohitajika, ambapo gzip huunga mkono wanachama kadhaa na kuwafanya wote washiriki bajeti ileile ya matokeo.
- `default-features = false` haiunganishi sehemu yoyote ya nyuma ya ukombozi. `zstd` na `br` zinaweza kujengwa bila `std`; `gzip` na `deflate` hutegemea `std`, kwa sababu `flate2` haina hali ya `no_std`.

## Matumizi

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

## Vizio

- Tokeni za uwekaji kodhi: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (hujumuisha thamani kila kichwa kinapojitokeza mfululizo katika bhafu ileile).
- Ushauriano: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait za uwekaji na utenganishaji kodhi: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Ujumuishaji tuli: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Vikomo: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritimu zilizojengewa ndani (kulingana na viwianishi vya vipengele): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (huhitaji kuwezesha kipengele cha `deflate` na haingizwi katika orodha ya kawaida ya ushauriano).
- Makosa: `CompressError`.
