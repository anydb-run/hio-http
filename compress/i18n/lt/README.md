[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglų kalba](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Paprastinta kinų kalba](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio kliento ir serverio bendras HTTP turinio kodavimo protokolas.

Šis paketas atsako tik už tris dalykus, kurių reikia kiekvienam HTTP galiniam taškui, tačiau grynai linijinio protokolo paketas neturėtų prisiimti: RFC 9110 kodavimo žetonų, `Accept-Encoding` derinimo bei nulinio `dyn` kodavimo ir dekodavimo traktų ir Zstandard, Brotli bei gzip implementacijų. Jis yra virš grynai gramatikos paketo, bet žemiau `hio_srv` ir `hio_req`, todėl vien laukų supjaustymų analizavimas neprivers įtraukti kadrų kodavimo, dekodavimo ar vykdomosios aplinkos.

## Pagrindinės savybės

- `Encoding` reiškia `identity`, `zstd`, `br`, `gzip` ir bet kurį `Custom(&'static str)` žetoną. Pasirinktiniai žetonai lyginami pagal HTTP žetonų nelyginamumą didžiosiomis ir mažosiomis raidėmis, tačiau jie neprilygsta įdiegtoms atmainoms.
- `parse_content_encoding_buf` vienu praėjimu analizuoja `Content-Encoding` sąrašą į kviečiančiojo kode naudojamą buferį (pakanka krūvos, jokių paskirstymų), atmesdamas ne žetonus, nežinomus kodavimus ir sluoksnius, kuriems nebetilptų likusi talpa; `parse_content_encoding_li` yra tas pats įėjimas, tik papildantis `Vec`.
- `negotiate_accept_encoding` įgyvendina RFC 9110 §12.5.3, o visa būsenos informacija laikoma krūvoje. Tikslus kodavimas apima `*`, `q=0` aiškiai atmetamas, netinkamas `q` praleidžia elementą, o vienodo prioriteto atveju laimi serverio `pref_li` eilutėje pirmesnis; `*` tik suteikia teisę, todėl rezultatas visada yra prioriteto sąrašo elementas.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ir `StreamDecoder` visiškai skirstomi statiniu būdu. `CodecChain` jungia bet kokį sluoksnių skaičių, o `NoCodec` yra pabaigos vienetas, todėl nereikia `Box<dyn ...>`.
- `DecodeLimit` prieš nepatikimus baitus patekstant į koduotoją ar dekoduotoją apriboja slankųjį langą, sukauptą išvestį ir įterptų sluoksnių skaičių.
- Zstandard naudoja `mzstd`, aiškiai užrašant `window_log <= 23` (8 MiB viršutinę ribą pagal RFC 9659, kurią privalomai taiko Chrome 123+ ir Firefox 126+), o sinchroninį atnaujinimą valdo `ZSTD_e_flush`.
- Brotli naudoja `brotli`, quality diapazonas yra `0..=11`, `lgwin <= 22`; gzip ir RFC 1950 zlib (`deflate`) naudoja bendrą `flate2` grynojo Rusto `zlib-rs` galinį modulį. Kodavimas ir dekodavimas rašomi tiesiai į tikslinę talpą, kad nebūtų perteklinių kopijavimų, o gzip palaiko kelis narius ir leidžia visiems nariams naudoti tą pačią išvesties biudžeto dalį.
- `default-features = false` nesusieja jokių kompresijos galinių modulių. `zstd` ir `br` galima sukurti be `std`; `gzip` ir `deflate` reikalauja `std`, nes `flate2` neturi `no_std` režimo.

## Naudojimas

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

## Sąsajos

- Kodavimo žetonai: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (kartotinai pasikartojančias kiekvieno lauko reikšmes nuosekliai sujungia tame pačiame buferyje).
- Derinimas: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodavimo ir dekodavimo traktai: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statinis jungimas: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Apribojimai: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Įdiegti algoritmai (priklausomai nuo funkcijų jungiklių): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (reikia įjungti `deflate` funkciją, ji neįtraukiama į numatytąjį derinimo sąrašą).
- Klaidos: `CompressError`.
