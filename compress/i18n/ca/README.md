[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglès](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Xinès simplificat](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contracte de codificació de contingut HTTP compartit entre el client i el servidor de hio.

Aquest paquet només s'encarrega de tres tasques que tot punt final HTTP necessita, però que un paquet basat exclusivament en el protocol de text no hauria d'assumir: els tokens de codificació de l'RFC 9110, el negociador de `Accept-Encoding` i els traits de codificació/descodificació sense cap `dyn`, així com les implementacions de Zstandard, Brotli i gzip. Se situa per damunt del paquet de gramàtica pura i per sota de `hio_srv` i `hio_req`; per tant, l'anàlisi només dels camps no obliga a introduir la codificació/descodificació de fotogrames ni el runtime.

## Característiques principals

- `Encoding` representa els tokens `identity`, `zstd`, `br`, `gzip` i qualsevol `Custom(&'static str)`. L'equivalència entre tokens personalitzats es determina segons la comparació insensible a majúscules i minúscules pròpia dels tokens HTTP, però no són equivalents a les variants integrades.
- `parse_content_encoding_buf` analitza en una única passada la llista de `Content-Encoding` i emmagatzema els resultats en un búfer proporcionat pel cridador (n'hi ha prou amb un búfer de pila, sense cap assignació); rebutja els valors que no són tokens, els codificadors desconeguts i els nivells que superin la capacitat restant. `parse_content_encoding_li` ofereix el mateix funcionament, però afegint els resultats a una `Vec`.
- `negotiate_accept_encoding` implementa l'RFC 9110 §12.5.3, mantenint tot l'estat a la pila. Les codificacions exactes cobreixen `*`, `q=0` es rebutja explícitament, els valors `q` no vàlids es salten, i en cas de pesos iguals guanya l'element que apareix primer a `pref_li` del servidor; `*` només rep autorització i el resultat sempre és un element de la llista de preferències.
- `Codec`, `OneShotEncoder`, `StreamEncoder` i `StreamDecoder` es despaturen tots de manera estàtica. `CodecChain` combina qualsevol nombre de nivells amb `NoCodec` com a unitat terminal, sense necessitat de `Box<dyn ...>`.
- `DecodeLimit` restringeix la finestra lliscant, la sortida acumulada i el nombre de nivells anidats abans que els bytes no fiables entrin al codificador o al descodificador.
- Zstandard utilitza `mzstd` i estableix explícitament `window_log <= 23` (el límit de 8 MiB de l'RFC 9659, obligatori a Chrome 123+ i Firefox 126+), i `ZSTD_e_flush` gestiona l'escriba síncrona.
- Brotli utilitza `brotli`, amb un rang de qualitat de `0..=11` i `lgwin <= 22`; gzip i zlib (RFC 1950) (és a dir, `deflate`) comparteixen el backend `zlib-rs` de Rust pur de `flate2`. La codificació i la descodificació escriuen directament a la capacitat de destinació per evitar còpies innecessàries; gzip admet múltiples membres i tots comparteixen el mateix pressupost de sortida.
- `default-features = false` no enllaça cap backend de compressió. `zstd` i `br` es poden compilar sense `std`; `gzip` i `deflate` requereixen `std`, perquè `flate2` no disposa de mode `no_std`.

## Ús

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

## Interfícies

- Tokens de codificació: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` i `parse_content_encoding_field_li` (fusiona successivament cada valor de cap repetit en el mateix búfer).
- Negociació: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned` i `NEGOTIATE_MAX_PREF`.
- Traits de codificació/descodificació: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` i `DecodeStep`.
- Combinació estàtica: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder` i `PassDecoder`.
- Límits: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE` i `DEFAULT_MAX_LAYER_CNT`.
- Algoritmes integrats (segons els flags de funcions): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (cal activar la funció `deflate`; no s'afegeix a la llista de negociació predeterminada).
- Errors: `CompressError`.
