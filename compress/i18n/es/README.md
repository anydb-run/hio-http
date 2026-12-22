[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chino simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contrato de codificación de contenido HTTP compartido entre el cliente y el servidor de hio.

Este paquete solo se encarga de tres tareas que todo punto final HTTP necesita pero que un paquete de protocolo puramente textual no debería asumir: los tokens de codificación de RFC 9110, el negociador de `Accept-Encoding` y los traits de codificación/decodificación sin `dyn`, junto con las implementaciones de Zstandard, Brotli y gzip. Se sitúa por encima de los paquetes de gramática pura y por debajo de `hio_srv` y `hio_req`, de modo que el análisis de fragmentos de campos no obliga a introducir la codificación y decodificación de tramas ni el tiempo de ejecución.

## Características principales

- `Encoding` representa `identity`, `zstd`, `br`, `gzip` y cualquier token personalizado mediante `Custom(&'static str)`. La igualdad entre tokens personalizados se resuelve según la comparación insensible a mayúsculas y minúsculas de los tokens HTTP, pero no será igual a las variantes integradas.
- `parse_content_encoding_buf` analiza en una única pasada la lista de `Content-Encoding` y la escribe en un búfer propio del llamador (suficiente en pila, sin asignaciones), rechazando valores que no sean tokens, codificaciones desconocidas y niveles que excedan la capacidad restante; `parse_content_encoding_li` ofrece el mismo punto de entrada, pero añade los resultados a una `Vec`.
- `negotiate_accept_encoding` implementa la sección 12.5.3 de RFC 9110, manteniendo todo el estado en la pila. Las codificaciones exactas cubren `*`, `q=0` se rechaza explícitamente, los valores de `q` no válidos omiten el elemento y, ante pesos iguales, gana el que aparezca antes en `pref_li` del servidor; `*` solo otorga prioridad y el resultado siempre es un elemento de la lista de preferencias.
- `Codec`, `OneShotEncoder`, `StreamEncoder` y `StreamDecoder` emplean todos despacho estático. `CodecChain` combina cualquier número de capas con `NoCodec` como unidad terminal, sin necesidad de `Box<dyn ...>`.
- `DecodeLimit` restringe la ventana deslizante, la salida acumulada y el número de capas anidadas antes de que los bytes no fiables lleguen al codificador o decodificador.
- Zstandard utiliza `mzstd` y establece explícitamente `window_log <= 23` (límite de 8 MiB de RFC 9659, obligatorio en Chrome 123+ y Firefox 126+), e impulsa las actualizaciones síncronas mediante `ZSTD_e_flush`.
- Brotli utiliza `brotli`, con un rango de calidad de `0..=11` y `lgwin <= 22`; gzip y zlib (RFC 1950) mediante `deflate` comparten el backend `zlib-rs` de Rust puro de `flate2`. La codificación y decodificación se escriben directamente en la capacidad objetivo para evitar copias innecesarias; gzip, además, admite múltiples miembros y hace que todos compartan el mismo presupuesto de salida.
- `default-features = false` no enlaza ningún backend de compresión. `zstd` y `br` pueden compilarse sin `std`; `gzip` y `deflate` requieren `std`, ya que `flate2` no dispone de un modo `no_std`.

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

## Interfaz

- Tokens de codificación: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (fusiona sucesivamente cada valor de cabecera que aparezca de forma repetida en el mismo búfer).
- Negociación: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits de codificación/decodificación: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Combinación estática: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Límites: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritmos integrados (según las características activadas): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (requiere activar la característica `deflate`; no se incluye en la lista de negociación por defecto).
- Errores: `CompressError`.
