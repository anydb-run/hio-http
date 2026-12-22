[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Pojednostavljeni kineski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Ugovor o kodiranju HTTP sadržaja koji zajednički koriste klijent i poslužitelj hio.

Ovaj paket bavi se samo tri stvari koje su potrebne svakom HTTP krajnjem bodu, ali ih paket koji implementira isključivo tekstualni protokol ne bi trebao obuhvaćati: tokene kodiranja iz RFC 9110, pregovarač za `Accept-Encoding` te traitove za kodiranje i dekodiranje bez `dyn` uz implementacije za Zstandard, Brotli i gzip. Smješten je iznad paketa za isključivo gramatiku, a ispod `hio_srv` i `hio_req`, pa rezanje koje parsira samo polje neće biti prisiljeno uvesti kodiranje/dekodiranje okvira ni runtime.

## Ključne značajke

- `Encoding` predstavlja tokene `identity`, `zstd`, `br`, `gzip` te proizvoljni `Custom(&'static str)`. Jednakost prilagođenih tokena uspoređuje se prema pravilima HTTP tokena, bez obzira na veličinu slova, ali se ne smatra jednakom ugrađenim varijantama.
- `parse_content_encoding_buf` jednim prolazom parsira popis `Content-Encoding` u pozivateljev vlastiti spremnik (dovoljan je onaj na steku, bez dodjele memorije), odbacuje netokene, nepoznata kodiranja i slojeve čiji bi broj premašio preostali kapacitet; `parse_content_encoding_li` je isti ulazni mehanizam koji umjesto toga dodaje rezultate u `Vec`.
- `negotiate_accept_encoding` implementira RFC 9110 §12.5.3, pri čemu se sva stanja održavaju na steku. Precizna kodiranja nadjačavaju `*`, `q=0` izričito odbacuje opciju, nevaljani `q` preskače stavku, a pri jednakim težinama pobjeđuje stavka koja se prema `pref_li` poslužitelja pojavljuje ranije; `*` se samo ovlašćuje, pa je rezultat uvijek element iz popisa preferencija.
- `Codec`, `OneShotEncoder`, `StreamEncoder` i `StreamDecoder` svi koriste statičko raspoređivanje. `CodecChain` povezuje proizvoljan broj slojeva uz `NoCodec` kao završnu jedinicu, bez potrebe za `Box<dyn ...>`.
- `DecodeLimit` ograničava klizni prozor, kumulativni izlaz i broj ugniježdenih slojeva prije nego što nepouzdani bajtovi dospiju u koder ili dekodir.
- Zstandard koristi `mzstd`, uz izričito postavljanje `window_log <= 23` (gornja granica od 8 MiB iz RFC 9659, obvezna u Chromeu 123+ i Firefoxu 126+), te pokreće sinkrono pražnjenje pomoću `ZSTD_e_flush`.
- Brotli koristi `brotli`, s rasponom kvalitete `0..=11` i `lgwin <= 22`; gzip i zlib iz RFC 1950 (`deflate`) dijele isti čisto Rust `zlib-rs` backend iz `flate2`. Kodiranje i dekodiranje izravno pišu u ciljani kapacitet kako bi se izbjegle suvišne kopije, pri čemu gzip podržava više članova i svima dodjeljuje isti izlazni budžet.
- `default-features = false` ne povezuje nijedan backend za kompresiju. `zstd` i `br` mogu se izgraditi bez `std`; `gzip` i `deflate` podrazumijevaju `std` jer `flate2` nema način rada `no_std`.

## Korištenje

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

## Sučelja

- Tokeni kodiranja: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (svaku ponovljenu vrijednost polja spaja u isti spremnik).
- Pregovaranje: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traitovi za kodiranje i dekodiranje: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statičke kombinacije: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ograničenja: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ugrađeni algoritmi (prema značajkama): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (zahtijeva značajku `deflate`, nije uključen u popis pregovaranja prema zadanim postavkama).
- Pogreške: `CompressError`.
