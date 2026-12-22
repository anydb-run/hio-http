[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Vienkāršotā ķīniešu](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio klienta un servera kopīgojatā HTTP satura kodēšanas līgums.

Šī pakotne atbild tikai par trim lietām, kas nepieciešamas ikvienam HTTP galapunktam, taču kurām tīrai līniju protokola pakotnei nevajadzētu būt: RFC 9110 kodēšanas žetoni, `Accept-Encoding` saskaņotājs, kā arī `dyn` bez kodēšanas un dekodēšanas Trait ar Zstandard, Brotli un gzip realizācijām. Tā atrodas virs tīrās gramatikas pakotnes un zem `hio_srv` un `hio_req`, tāpēc lauka šķēlumu parsēšana neizraisa nepieciešamību ieviest kadru kodēšanu, dekodēšanu vai izpildlaiku.

## Galvenās īpašības

- `Encoding` apzīmē `identity`, `zstd`, `br`, `gzip` un jebkuru `Custom(&'static str)` žetonu. Pielāgotu žetonu vienādība tiek noteikta, salīdzinot HTTP žetonus bez reģistra, taču tie nepārklājas ar iebūvētajām variācijām.
- `parse_content_encoding_buf` vienā gājienā parsē `Content-Encoding` sarakstu izsaukēja pieejamā buferī (pietiek ar steku, nulles atvēlēšanas), noraidot ne-žetonu, nezināmus kodējumus un slāņu skaitu, kas pārsniedz atlikušo ietilpību; `parse_content_encoding_li` ir tāds pats ieejas punkts, kas pievieno rezultātus `Vec`.
- `negotiate_accept_encoding` īsteno RFC 9110 §12.5.3, un viss stāvoklis tiek glabāts stekā. Precīzs kodējums pārspēj `*`, `q=0` tiek skaidri noraidīts, nederīgs `q` izraisa šī ieraksta izlaišanu, bet pie vienādas svara vērtības uzvar servera `pref_li` secībā; `*` tiek piešķirta tikai prioritātes vērtība, un rezultāts vienmēr ir kāds no prioritāšu saraksta elementiem.
- `Codec`, `OneShotEncoder`, `StreamEncoder` un `StreamDecoder` visi tiek statiski novirzīti. `CodecChain` apvieno jebkuru slāņu skaitu, izmantojot `NoCodec` kā noslēguma vienību, bez nepieciešamības lietot `Box<dyn ...>`.
- `DecodeLimit` pirms neuzticamu baitu nonākšanas kodētājā vai dekodētājā ierobežo slīdošo logu, kumulatīvo izvadi un iekšējo slāņu skaitu.
- Zstandard izmanto `mzstd`, skaidri norādot `window_log <= 23` (8 MiB robeža saskaņā ar RFC 9659, ko obligāti piemēno Chrome 123+ un Firefox 126+), un izmanto `ZSTD_e_flush`, lai virzītu sinhronu iztukšošanu.
- Brotli izmanto `brotli`, ar kvalitātes diapazonu `0..=11` un `lgwin <= 22`; gzip un RFC 1950 zlib (`deflate`) kopīgi izmanto `flate2` tīrās Rust `zlib-rs` aizmuguri. Kodēšana un dekodēšana tiek veikta tieši mērķa ietilpībā, lai izvairītos no liekām kopijām, turklāt gzip atbalsta vairākus locekļus, ļaujot visiem dalīties vienā un tajā pašā izvades budžetā.
- `default-features = false` nesaista nevienu saspiešanas aizmuguri. `zstd` un `br` var tikt izveidoti bez `std`; `gzip` un `deflate` ietver `std`, jo `flate2` nav `no_std` režīma.

## Lietošana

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

## Saskarne

- Kodēšanas žetoni: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (katru atkārtoti parādīto galvenes vērtību secīgi apvieno vienā buferī).
- Saskaņošana: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodēšanas un dekodēšanas Trait: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statiskā kombinēšana: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ierobežojumi: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Iebūvētie algoritmi (atkarībā no iespējošanas karognecīnēm): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (nepieciešama `deflate` iespējošana; netiek iekļauts noklusējuma saskaņošanas sarakstā).
- Kļūdas: `CompressError`.
