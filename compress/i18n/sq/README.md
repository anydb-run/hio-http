[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglisht](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Kinezisht e thjeshtuar](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Kontrata e kodimit të përmbajtjes HTTP e përbashkët mes klientit dhe serverit hio.

Ky paket përgjigjet vetëm për tri gjëra që i nevojiten çdo pike përfundimtare HTTP, por që një paketë protokollish të thjeshtë nuk duhet t'i mbajë: tokenët e kodimit sipas RFC 9110, negociatorin e `Accept-Encoding`, si dhe Trait-in e kodimit/dekodimit pa asnjë `dyn` dhe zbatimet për Zstandard, Brotli dhe gzip. Ajo ndodhet mbi paketat e gramatikës së thjeshtë dhe poshtë `hio_srv` e `hio_req`, prandaj një copëz që vetëm analizon fushat nuk detyrohet të tërheqë kodimin/dekodimin e kuadrove ose një runtime.

## Karakteristikat kryesore

- `Encoding` përfaqëson tokenët `identity`, `zstd`, `br`, `gzip` si dhe çdo token `Custom(&'static str)`. Barazia e tokenëve të personalizuar bëhet me krahasim të ndjeshëm ndaj shkronjave të mëdha e të vogla sipas rregullave të tokenëve HTTP, por ata kurrë nuk përputhen me variantet e integruara.
- `parse_content_encoding_buf` analizon me një kalim të vetëm listën `Content-Encoding` në një tamis të mbajtur nga thirrësi (mjafton ai në grumbull, me alokim zero), duke refuzuar elemente që nuk janë tokenë, kode të panjohura dhe numër shtresash që tekalon kapacitetin e mbetur; `parse_content_encoding_li` është hyrja e ngjashme që i shton rezultatet në një `Vec`.
- `negotiate_accept_encoding` zbaton RFC 9110 §12.5.3, me gjithë statusin në grumbull. Kodi i saktë mbulon `*`, `q=0` refuzohet shprehurisht, një `q` i pavlefshëm anashkalon atë element, dhe me peshë të barabartë fiton ai që renditet i pari sipas rendit `pref_li` të serverit; `*` vetëm i jep të drejtë, por rezultati është gjithmonë një element nga lista e parapëlqimeve.
- `Codec`, `OneShotEncoder`, `StreamEncoder` dhe `StreamDecoder` shpërndahen të gjithë statikisht. `CodecChain` bashkon çdo numër shtresash duke përdorur `NoCodec` si njësi përfundimtare, pa nevojë për `Box<dyn ...>`.
- `DecodeLimit` kufizon dritaren rrëshqitëse, dalje të akumuluar dhe numrin e shtresave të ngulmuara përpara se të dhënat e pabesa të hyjnë në kodues/dekodues.
- Zstandard përdor `mzstd` dhe shënon shprehimisht `window_log <= 23` (kufiri 8 MiB i RFC 9659, i detyrueshëm në Chrome 123+ dhe Firefox 126+), dhe përdor `ZSTD_e_flush` për pastrim sinkron.
- Brotli përdor `brotli`, me diapazonin e cilësisë `0..=11` dhe `lgwin <= 22`; gzip dhe RFC 1950 zlib (`deflate`) përdorin së bashku backendin e pastër Rust `zlib-rs` të `flate2`, duke shkruar kodimin dhe dekodimin drejtpërdrejt në kapacitetin e synuar për të shmangur kopjimet e panevojshme; ku gzip mbështet shumë anëtarë dhe lejon të gjithë anëtarët të ndajnë të njëjtën buxhet të daljes.
- `default-features = false` nuk lidh asnjë backend kompresimi. `zstd` dhe `br` mund të ndërtohen pa `std`; `gzip` dhe `deflate` përfshijnë `std`, sepse `flate2` nuk ka modalitet `no_std`.

## Përdorimi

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

## Ndërfaqja

- Tokenë kodi: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (bashkon me radhë çdo vlerë të përsëritur të kryefjalës në të njëjtin tamis).
- Negociimi: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait-e të kodimit/dekodimit: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Bashkimet statike: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Kufizimet: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritmet e integruara (sipas ndërprerësve të veçorive): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (kërkon aktivizimin e veçorisë `deflate`; nuk përfshihet në listën e negociatave parazgjedhëse).
- Gabimet: `CompressError`.
