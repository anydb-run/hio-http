[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleză](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chineză simplificată](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contractul comun de codare a conținutului HTTP partajat între clientul și serverul hio.

Acest pachet se ocupă exclusiv cu trei aspecte necesare fiecărui endpoint HTTP, dar pe care un pachet pur axat pe protocolul pe linie nu ar trebui să le poarte: token-urile de codare din RFC 9110, negociatorul `Accept-Encoding`, precum și trait-urile de codare/decodare fără `dyn` și implementările pentru Zstandard, Brotli și gzip. Se află deasupra pachetului pur sintactic și sub `hio_srv` și `hio_req`, astfel încât o slice care parsează doar câmpuri nu este forțată să introducă codarea/decodarea cadrelor sau un runtime.

## Caracteristici principale

- `Encoding` reprezintă token-urile `identity`, `zstd`, `br`, `gzip` și orice token `Custom(&'static str)`. Egalitatea token-urilor personalizate se stabilește prin compararea fără distincție de majuscule/minuscule, conform regulii HTTP, dar nu vor fi considerate egale cu variantele încorporate.
- `parse_content_encoding_buf` parcurge o singură dată lista `Content-Encoding` și o scrie într-un buffer furnizat de apelant (stiva este suficientă, zero alocări), respingând elementele ne-token, codările necunoscute și un număr de niveluri care depășește capacitatea rămasă; `parse_content_encoding_li` este același punct de intrare, dar adaugă rezultatele într-un `Vec`.
- `negotiate_accept_encoding` implementează RFC 9110 §12.5.3, toate stările fiind pe stivă. Codările exacte acoperă `*`, `q=0` constituie o respingere explicită, un `q` invalid determină săritul elementului respectiv, iar la ponderi egale câștigă cel care apare primul în `pref_li`-ul serverului; `*` primește doar o autorizație, iar rezultatul este întotdeauna un element din lista de preferințe.
- `Codec`, `OneShotEncoder`, `StreamEncoder` și `StreamDecoder` folosesc toate dispatch static. `CodecChain` combină oricâte niveluri, având `NoCodec` ca unitate terminală, fără a necesita `Box<dyn ...>`.
- `DecodeLimit` impune limite ferestrei glisante, ieșirii cumulate și numărului de niveluri imbricate înainte ca octeții necunoscuți să ajungă la codificatorul/decodificatorul.
- Zstandard folosește `mzstd`, scriind explicit `window_log <= 23` (limita de 8 MiB din RFC 9659, impusă de Chrome 123+ și Firefox 126+) și folosește `ZSTD_e_flush` pentru a declanșa un flush sincron.
- Brotli folosește `brotli`, cu interval de calitate `0..=11` și `lgwin <= 22`; gzip și RFC 1950 zlib (`deflate`) partaj backend-ul `zlib-rs` în Rust pur din `flate2`, codificarea și decodificarea scriu direct în capacitatea țintă pentru a evita copierea suplimentară, iar gzip suportă mai mulți membri, permițând tuturor membrilor să partajeze același buget de ieșire.
- `default-features = false` nu leagă niciun backend de compresie. `zstd` și `br` pot fi construite fără `std`; `gzip` și `deflate` implică `std`, deoarece `flate2` nu are modul `no_std`.

## Utilizare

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

## Interfață

- Token de codare: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (îmbină fiecare valoare repetată a câmpului secvențial în același buffer).
- Negociere: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait de codare: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Compoziție statică: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limite: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritmii încorporați (conform comutatoarelor de caracteristici): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (necesară activarea caracteristicii `deflate`, nu este adăugată în lista implicită de negociere).
- Eroare: `CompressError`.
