[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Deutsch](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Gemeinsamer HTTP-Inhaltscodierungsvertrag zwischen hio-Client und hio-Server.

Dieses Paket ist ausschließlich für drei Dinge zuständig, die jeder HTTP-Endpunkt benötigt, ein reines Zeilenprotokoll-Paket sie aber nicht tragen sollte: RFC-9110-Codetokens, den `Accept-Encoding`-Negoziator sowie dyn-freie Kodier-/Dekodier-Traits mit Zstandard-, Brotli- und gzip-Implementierungen. Es befindet sich über dem reinen Grammatikpaket und unter `hio_srv` und `hio_req`, sodass Slices, die lediglich Felder parsen, nicht gezwungen sind, Frame-Kodierer oder Laufzeitumgebungen einzubinden.

## Kernfeatures

- `Encoding` repräsentiert `identity`, `zstd`, `br`, `gzip` sowie beliebiges `Custom(&'static str)`-Token. Die Gleichheit benutzerdefinierter Tokens wird case-insensitive (gemäß HTTP-Token-Regeln) verglichen, steht aber niemals mit eingebauten Varianten im Gleichheitsverhältnis.
- `parse_content_encoding_buf` parst die `Content-Encoding`-Liste in einem einzigen Durchlauf in einen vom Aufrufer bereitgestellten Puffer (stackbasiert, null Allokationen) und lehnt nicht-Token-Werte, unbekannte Codierungen sowie eine Schichtanzahl ab, die die Restkapazität überschreitet; `parse_content_encoding_li` ist der äquivalente Einstiegspunkt zum Anhängen an einen `Vec`.
- `negotiate_accept_encoding` implementiert RFC 9110 §12.5.3; der gesamte Zustand bleibt auf dem Stack. Exakte Codierungen haben Vorrang vor `*`, `q=0` lehnt explizit ab, ungültige `q`-Werte führen zum Überspringen des Eintrags; bei gleicher Gewichtung gewinnt die Reihenfolge der Server-`pref_li`. `*` weist lediglich Gewichtung zu – das Ergebnis ist stets ein Element der Präferenzliste.
- `Codec`, `OneShotEncoder`, `StreamEncoder` und `StreamDecoder` nutzen durchgängig statische Dispatch. `CodecChain` komponiert beliebige Schichten mit `NoCodec` als Terminierungseinheit, ohne `Box<dyn ...>`.
- `DecodeLimit` beschränkt Gleitfenster, kumulatives Output und verschachtelte Schichtanzahl, bevor nicht vertrauenswürdige Byte in den Codec einfließen.
- Zstandard nutzt `mzstd` mit explizit gesetztem `window_log <= 23` (Obergrenze von 8 MiB gemäß RFC 9659, erzwungen in Chrome 123+ und Firefox 126+) und treibt Synchron-Flush über `ZSTD_e_flush`.
- Brotli verwendet `brotli`, Quality-Bereich `0..=11`, `lgwin <= 22`; gzip und RFC 1950 zlib (`deflate`) teilen sich das rein-Rust-`zlib-rs`-Backend von `flate2`. Kodierung und Dekodierung schreiben direkt in die Zielkapazität, um überflüssige Kopien zu vermeiden. Dabei unterstützt gzip mehrere Mitglieder und lässt alle Mitglieder dasselbe Ausgabebudget teilen.
- `default-features = false` verknüpft kein Kompressions-Backend. `zstd` und `br` lassen sich ohne `std` bauen; `gzip` und `deflate` setzen `std` voraus, da `flate2` keinen `no_std`-Modus bietet.

## Verwendung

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

## Schnittstellen

- Kodierungs-Tokens: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (fügt jedes wiederkehrende Kopf-Feld-Wert nacheinander in denselben Puffer ein).
- Negotiation: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Kodier-/Dekodier-Traits: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statische Komposition: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Begrenzungen: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Eingebaute Algorithmen (nach Feature-Schaltern): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (Feature `deflate` muss aktiviert sein; diese Algorithmen werden nicht in die Standardverhandlungsliste aufgenommen).
- Fehler: `CompressError`.
