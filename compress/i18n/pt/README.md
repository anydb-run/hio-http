[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglês](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chinês Simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contrato de codificação de conteúdo HTTP compartilhado entre o cliente e o servidor hio.

Este pacote se responsabiliza apenas por três tarefas que todo endpoint HTTP precisa, mas que um pacote de protocolo de linha pura não deveria assumir: tokens de codificação do RFC 9110, um negociador de `Accept-Encoding` e traits de codificação/descodificação sem `dyn`, além de implementações para Zstandard, Brotli e gzip. Ele fica acima dos pacotes puramente gramaticais e abaixo de `hio_srv` e `hio_req`, de modo que o parsing apenas de fatias de campos não força a introdução de codificação/descodificação de frames nem do tempo de execução.

## Principais recursos

- `Encoding` representa os tokens `identity`, `zstd`, `br`, `gzip` e quaisquer `Custom(&'static str)`. A igualdade entre tokens personalizados é comparada de forma insensível a maiúsculas e minúsculas, conforme a regra de tokens HTTP, mas eles nunca serão considerados iguais às variantes integradas.
- `parse_content_encoding_buf` analisa a lista de `Content-Encoding` em uma única passagem, armazenando os resultados no buffer fornecido pelo chamador (pode ser na pilha, sem alocações), e rejeita valores que não sejam tokens, codificações desconhecidas e camadas que excedam a capacidade restante; `parse_content_encoding_li` oferece a mesma funcionalidade, mas adiciona os resultados a um `Vec`.
- `negotiate_accept_encoding` implementa a seção 12.5.3 do RFC 9110, mantendo todo o estado na pilha. A correspondência exata de codificações cobre `*`, `q=0` rejeita explicitamente, `q` inválido ignora o item, e em pesos iguais a ordem de `pref_li` do servidor decide; `*` apenas recebe permissão, e o resultado é sempre um elemento da lista de preferências.
- `Codec`, `OneShotEncoder`, `StreamEncoder` e `StreamDecoder` são todos encaminhados de forma estática. `CodecChain` combina camadas arbitrárias usando `NoCodec` como unidade final, sem necessidade de `Box<dyn ...>`.
- `DecodeLimit` restringe a janela deslizante, a saída acumulada e o número de camadas aninhadas antes que bytes não confiáveis entrem no codificador/descodificador.
- O Zstandard utiliza `mzstd`, com `window_log <= 23` especificado explicitamente (o limite de 8 MiB do RFC 9659, obrigatório no Chrome 123+ e no Firefox 126+), e aciona atualizações síncronas por meio de `ZSTD_e_flush`.
- O Brotli utiliza `brotli`, com faixa de qualidade de `0..=11` e `lgwin <= 22`; o gzip e o zlib do RFC 1950 (`deflate`) compartilham o backend `zlib-rs` em Rust puro do `flate2`. A codificação e a descodificação escrevem diretamente na capacidade do destino para evitar cópias desnecessárias; o gzip suporta múltiplos membros e permite que todos compartilhem o mesmo orçamento de saída.
- `default-features = false` não vincula nenhum backend de compressão. `zstd` e `br` podem ser compilados sem `std`; `gzip` e `deflate` implicam `std`, pois `flate2` não possui modo `no_std`.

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

- Tokens de codificação: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (que mescla sequencialmente cada valor de cabeçalho repetido no mesmo buffer).
- Negociação: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits de codificação/descodificação: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Combinações estáticas: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limites: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritmos integrados (ativados por recursos): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (requer a ativação do recurso `deflate` e não é incluído na lista de negociação padrão).
- Erros: `CompressError`.
