[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Béarla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Sínis Shimpli](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Conradh comhroinnte hio idir an chliaint agus an fhreastalaí maidir le códú ábhair HTTP.

Ní dhéanann an pacáiste seo ach triú rud a bhfuil gá acu le gach pointe deiridh HTTP, ach nach gceapfaí go mbeadh i bpacáiste prótacail líne-ghlan: tokenanna códaithe de réir RFC 9110, comhaontaitheoir `Accept-Encoding`, agus Traitanna códaithe/díchódaithe gan aon `dyn`, chomh maith le cur i bhfeidhm Zstandard, Brotli agus gzip. Tá sé suite os cionn an phacáiste gramadaigh ghlain agus faoi `hio_srv` agus `hio_req`, mar sin ní gá do pharsáil snipéad réimsí aon chódú nó díchódú frámaí ná aon rún oibríochta a thabhairt isteach.

## Príomhthréithe

- Cuireann `Encoding` in iúl `identity`, `zstd`, `br`, `gzip` agus aon token `Custom(&'static str)`. Déantar comhionannas tokenanna saincheaptha a mheas de réir chomparáid neamhsenscórtha do litreacha mór/bheag mar a shainítear i dtokenanna HTTP, ach ní bheidh siad cothrom le haon cheann de na leaganacha ionsuite.
- Déanann `parse_content_encoding_buf` an liosta `Content-Encoding` a pharsáil i gcuar amháin isteach i mbafar an ghlaoiteora (is leor bafar ar an stak, gan aon leithdháileadh), agus diúltaíonn sé do chomhábhair nach dtokain iad, do chódaithe anaithnide agus do líon sraitheanna a sháraíonn an toilleadh atá fágtha; is ionann `parse_content_encoding_li` agus an t-iontráil chéanna ach le haghaidh cur leis le `Vec`.
- Cuireann `negotiate_accept_encoding` RFC 9110 §12.5.3 chun feidhme, agus coinnítear an staid ar fad ar an stak. Clúdaíonn códú beacht `*`, diúltaítear go sainráite do `q=0`, fágtar `q` neamhbhailí ar lár, agus i gcás cothromaíocht chothrom buaileann an ceann atá níos airde i `pref_li` an fhreastalaí; ní dhéanann `*` ach cead a thabhairt, agus is éileamh ón liosta roghanna é an toradh i gcónaí.
- Déantar `Codec`, `OneShotEncoder`, `StreamEncoder` agus `StreamDecoder` a dháileadh go statach ar fad. Comhcheanglaíonn `CodecChain` aon líon sraitheanna le `NoCodec` mar aonad críochaithe, gan `Box<dyn ...>` a bheith de dhíth.
- Srianann `DecodeLimit` an fhuinneog sleamhnánach, an t-aschur carntha agus líon na sraitheanna neadaithe sula dtagann baitséir neamh-iontaofa isteach sa chódaitheoir/díchódaitheoir.
- Baineann Zstandard úsáid as `mzstd`, agus scríobhtar go sainráite `window_log <= 23` (uasteorainn 8 MiB de réir RFC 9659, atá éigeantach in Chrome 123+ agus Firefox 126+), agus úsáidtear `ZSTD_e_flush` chun nuashonruithe comhuaineacha a stiúradh.
- Baineann Brotli úsáid as `brotli`, le raon cáilíochta `0..=11` agus `lgwin <= 22`; roinneann gzip agus zlib de réir RFC 1950 (`deflate`) an cúlra `zlib-rs` glan-Rust de `flate2`. Scríobhtar an códú agus an díchódú go díreach isteach sa toilleadh sprioc chun aistriúcháin iomarcaigh a sheachaint; tacaíonn gzip le roinnt ball agus cuireann sé ar chumas gach ball an buiséad aschuir céanna a roinnt.
- Ní nascann `default-features = false` aon chúlra comhbhrúite. Is féidir `zstd` agus `br` a thógáil gan `std`; baineann `gzip` agus `deflate` `std` leo, mar níl mód `no_std` ag `flate2`.

## Úsáid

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

## Comhéadain

- Tokenanna códaithe: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (comhcheanglaíonn sé gach luach réimse a fheictear arís agus arís eile isteach sa bhafar céanna go seicheamhach).
- Comhaontú: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitanna códaithe/díchódaithe: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Comhcheangail statacha: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Srianta: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algartaimh ionsuithe (ag brath ar na gnéithe a ghníomhachtaítear): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (ní gá ach an ghné `deflate` a ghníomhachtú; ní chuirtear isteach é sa liosta comhaontaithe réamhshocraithe).
- Earráidí: `CompressError`.
