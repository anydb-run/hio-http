[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglais](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chinois simplifié](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contrat de codage de contenu HTTP partagé entre le client et le serveur hio.

Ce package ne prend en charge que trois aspects nécessaires à chaque point de terminaison HTTP, mais qui ne relèvent pas d'un package purement axé sur le protocole de ligne : les jetons de codage de la RFC 9110, le négociateur `Accept-Encoding`, ainsi que les traits de codage/décodage sans aucun `dyn` et leurs implémentations pour Zstandard, Brotli et gzip. Il se situe au-dessus des packages purement grammaticaux et en dessous de `hio_srv` et `hio_req` ; de ce fait, une tranche ne faisant qu'analyser des champs ne se voit pas imposer le codage/décodage de trames ni un temps d'exécution.

## Caractéristiques principales

- `Encoding` représente `identity`, `zstd`, `br`, `gzip` ainsi que tout jeton personnalisé `Custom(&'static str)`. L'égalité des jetons personnalisés suit la comparaison insensible à la casse des jetons HTTP, mais ne les rend jamais égaux aux variantes intégrées.
- `parse_content_encoding_buf` analyse en un seul passage la liste `Content-Encoding` dans un tampon fourni par l'appelant (la pile suffit, zéro allocation) et rejette les éléments non constitués de jetons, les codages inconnus ainsi que les niveaux dépassant la capacité restante ; `parse_content_encoding_li` est le même point d'entrée, mais ajoute les résultats à un `Vec`.
- `negotiate_accept_encoding` implémente la section 12.5.3 de la RFC 9110, l'ensemble de l'état étant conservé dans la pile. Les codages précis couvrent `*`, `q=0` effectue un rejet explicite, un `q` invalide entraîne le saut de l'élément concerné, et en cas de poids identiques l'ordre de `pref_li` côté serveur prévaut ; `*` n'attribue qu'un poids, et le résultat est toujours un élément de la liste de préférences.
- `Codec`, `OneShotEncoder`, `StreamEncoder` et `StreamDecoder` sont tous dispatchés statiquement. `CodecChain` combine un nombre arbitraire de couches en utilisant `NoCodec` comme unité terminale, sans nécessiter de `Box<dyn ...>`.
- `DecodeLimit` limite la fenêtre glissante, la sortie cumulée et le nombre de couches imbriquées avant que des octets non fiables n'entrent dans le codeur ou le décodeur.
- Zstandard utilise `mzstd`, avec `window_log <= 23` écrit explicitement (la limite de 8 MiB de la RFC 9659, désormais imposée par Chrome 123+ et Firefox 126+), et les vidanges synchronisées sont pilotées par `ZSTD_e_flush`.
- Brotli utilise `brotli`, avec une plage de qualité `0..=11` et `lgwin <= 22` ; gzip et le format zlib de la RFC 1950 (`deflate`) partagent le backend Rust pur `zlib-rs` de `flate2`. Le codage et le décodage s'effectuent directement dans la capacité cible afin d'éviter des copies superflues ; gzip prend en charge plusieurs membres et fait en sorte que tous les membres partagent le même budget de sortie.
- `default-features = false` ne lie aucun backend de compression. `zstd` et `br` peuvent être compilés sans `std` ; `gzip` et `deflate` dépendent de `std`, car `flate2` ne dispose pas de mode `no_std`.

## Utilisation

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

- Jetons de codage : `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (fusionne successivement chaque valeur de champ récurrente dans le même tampon).
- Négociation : `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traits de codage/décodage : `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Combinaisons statiques : `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limites : `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algorithmes intégrés (selon les fonctionnalités) : `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (nécessite l'activation de la fonctionnalité `deflate` et n'est pas inclus dans la liste de négociation par défaut).
- Erreurs : `CompressError`.
