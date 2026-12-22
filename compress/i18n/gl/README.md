[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chinés simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contrato de codificación de contido HTTP compartido entre o cliente e o servidor de hio.

Este paquete só se encarga de tres tarefas que todo punto final HTTP precisa, pero que un paquete de protocolo puramente textual non debería asumir: os tokens de codificación do RFC 9110, o negociador de `Accept-Encoding` e, sen ningún `dyn`, os traits de codificación/descodificación e as implementacións de Zstandard, Brotli e gzip. Sitúase por riba dos paquetes de gramática pura e por debaixo de `hio_srv` e `hio_req`, polo que analizar só os campos mediante slices non obriga a introducir a codificación/descodificación de fotogramas nin o tempo de execución.

## Características principais

- `Encoding` representa os tokens `identity`, `zstd`, `br`, `gzip` e calquera `Custom(&'static str)`. A igualdade entre tokens personalizados compárase segundo as regras case-insensitivas dos tokens HTTP, pero non será igual ás variantes integradas.
- `parse_content_encoding_buf` analiza nunha única pasada a lista de `Content-Encoding` e almacena o resultado no búfer propio do chamador (pode ser na pila, sen asignacións), rexeitando tokens non válidos, codificacións descoñecidas e máis niveis dos que permite a capacidade restante; `parse_content_encoding_li` ofrece a mesma funcionalidade, pero engadindo os resultados a unha `Vec`.
- `negotiate_accept_encoding` implementa a sección 12.5.3 do RFC 9110, mantendo todo o estado na pila. As codificacións exactas cubren `*`, `q=0` rexeita explicitamente, os valores `q` inválidos fan omitir a entrada e, ante pesos iguais, impón a orde de `pref_li` do servidor; `*` só outorga privilexios e o resultado é sempre un elemento da lista de preferencias.
- `Codec`, `OneShotEncoder`, `StreamEncoder` e `StreamDecoder` empregan todos unha selección estática. `CodecChain` encadea calquera número de niveis con `NoCodec` como unidade final, sen necesidade de `Box<dyn ...>`.
- `DecodeLimit` limita a xanela deslizante, a saída acumulada e o número de niveis anidados antes de que os bytes non fiables entren no codificador ou descodificador.
- Zstandard usa `mzstd` e establece explicitamente `window_log <= 23` (o límite de 8 MiB do RFC 9659, obrigatoria en Chrome 123+ e Firefox 126+), ademais de impulsar as actualizacións síncronas mediante `ZSTD_e_flush`.
- Brotli emprega `brotli`, cunha calidade no intervalo `0..=11` e `lgwin <= 22`; gzip e zlib (RFC 1950) (`deflate`) comparten o backend de Rust puro `zlib-rs` de `flate2`, escribindo a codificación e descodificación directamente na capacidade de destino para evitar copias innecesarias; en particular, gzip admite múltiples membros e fai que todos compartan o mesmo orzamento de saída.
- `default-features = false` non enlaza ningún backend de compresión. `zstd` e `br` poden compilarse sen `std`; `gzip` e `deflate` implican `std`, xa que `flate2` non dispón dun modo `no_std`.

## Uso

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

## Interfaces

- Tokens de codificación: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` e `parse_content_encoding_field_li` (fusiona sucesivamente cada valor de encabezado repetido no mesmo búfer).
- Negociación: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned` e `NEGOTIATE_MAX_PREF`.
- Traits de codificación/descodificación: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` e `DecodeStep`.
- Combinación estática: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder` e `PassDecoder`.
- Límites: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE` e `DEFAULT_MAX_LAYER_CNT`.
- Algoritmos integrados (según a activación das características): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (require a activación da característica `deflate`; non se inclúe na lista predeterminada de negociación).
- Errores: `CompressError`.
