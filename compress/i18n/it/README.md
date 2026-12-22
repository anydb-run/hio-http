[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglese](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Cinese semplificato](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Contratto di codifica del contenuto HTTP condiviso tra client e server hio.

Questo pacchetto si occupa solo di tre aspetti necessari a ogni endpoint HTTP ma che un pacchetto basato esclusivamente sul protocollo testuale non dovrebbe gestire: i token di codifica RFC 9110, il negoziatore `Accept-Encoding` e i Trait di codifica/decodifica senza alcun `dyn`, oltre alle implementazioni per Zstandard, Brotli e gzip. Si colloca al di sopra dei pacchetti puramente grammaticali e al di sotto di `hio_srv` e `hio_req`; pertanto, l'analisi di semplici slice di campi non impone l'introduzione della codifica/decodifica dei frame né del runtime.

## Caratteristiche principali

- `Encoding` rappresenta i token `identity`, `zstd`, `br`, `gzip` e qualsiasi token personalizzato `Custom(&'static str)`. L'uguaglianza tra token personalizzati viene valutata secondo la regola HTTP, che non distingue tra maiuscole e minuscole, ma tali token non saranno mai considerati uguali alle varianti integrate.
- `parse_content_encoding_buf` analizza in una singola passata la lista `Content-Encoding` e ne scrive i risultati nel buffer fornito dal chiamante (che può essere sullo stack, senza alcuna allocazione); rifiuta valori non token, codifiche sconosciute e un numero di livelli superiore alla capacità residua. `parse_content_encoding_li` offre lo stesso meccanismo, ma aggiunge i risultati a una `Vec`.
- `negotiate_accept_encoding` implementa la sezione 12.5.3 di RFC 9110, mantenendo tutto lo stato sullo stack. Le codifiche precise coprono `*`, quelle con `q=0` vengono esplicitamente rifiutate, i valori `q` non validi fanno saltare la relativa voce e, a parità di peso, prevale l'elemento che compare prima nella lista `pref_li` del server; `*` riceve solo una priorità e il risultato è sempre un elemento presente nella lista delle preferenze.
- `Codec`, `OneShotEncoder`, `StreamEncoder` e `StreamDecoder` sono tutti dispatchati staticamente. `CodecChain` combina qualsiasi numero di livelli utilizzando `NoCodec` come terminatore, senza necessità di `Box<dyn ...>`.
- `DecodeLimit` limita la finestra scorrevole, l'output accumulato e il numero di livelli annidati prima che i byte non attendibili entrino nel codificatore o nel decodificatore.
- Per Zstandard si utilizza `mzstd`, con `window_log <= 23` esplicitamente impostato (il limite di 8 MiB previsto da RFC 9659, obbligatorio per Chrome 123+ e Firefox 126+), e i flush sincroni sono gestiti tramite `ZSTD_e_flush`.
- Per Brotli si utilizza `brotli`, con un intervallo di qualità da `0..=11` e `lgwin <= 22`; gzip e zlib (RFC 1950, `deflate`) condividono il backend `zlib-rs` in Rust puro di `flate2`. La codifica e la decodifica scrivono direttamente nella capacità del buffer di destinazione per evitare copie superflue; gzip supporta inoltre più membri, facendo condividere a tutti lo stesso budget di output.
- `default-features = false` non collega alcun backend di compressione. `zstd` e `br` possono essere compilati senza `std`; `gzip` e `deflate` richiedono `std`, poiché `flate2` non dispone di una modalità `no_std`.

## Utilizzo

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

## Interfacce

- Token di codifica: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (unisce in sequenza ogni valore di campo ripetuto nello stesso buffer).
- Negoziazione: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait di codifica/decodifica: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Combinazioni statiche: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Limiti: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Algoritmi integrati (in base alle feature abilitate): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (richiede la feature `deflate` e non viene incluso nella lista di negoziazione predefinita).
- Errori: `CompressError`.
