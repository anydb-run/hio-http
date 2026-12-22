[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angielski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Chiński uproszczony](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Wspólna umowa kodowania treści HTTP dla klienta i serwera hio.

Pakiet ten odpowiada jedynie za trzy zadania wymagane przez każdy punkt końcowy HTTP, których czysty pakiet protokołu liniowego nie powinien obsługiwać: tokeny kodowania z RFC 9110, negocjator `Accept-Encoding` oraz traity kodowania/dekodowania bez `dyn` wraz z implementacjami dla Zstandard, Brotli i gzip. Znajduje się powyżej pakietu czysto gramatycznego, a poniżej `hio_srv` i `hio_req`, dlatego parsowanie samych pól nie wymusza wprowadzania kodowania ramek ani środowiska uruchomieniowego.

## Główne cechy

- `Encoding` reprezentuje `identity`, `zstd`, `br`, `gzip` oraz dowolny token `Custom(&'static str)`. Równość niestandardowych tokenów jest sprawdzana bez uwzględniania wielkości liter zgodnie z zasadami tokenów HTTP, ale nie są one równe wbudowanym wariantom.
- `parse_content_encoding_buf` podczas pojedynczego przebiegu parsuje listę `Content-Encoding` do bufora dostarczonego przez wywołującego (wystarczy bufor na stosie, zero alokacji), odrzucając wartości niebędące tokenami, nieznane kodowania oraz liczbę warstw przekraczającą dostępną pojemność; `parse_content_encoding_li` jest analogicznym punktem wejściowym, który dopisuje wyniki do `Vec`.
- `negotiate_accept_encoding` implementuje RFC 9110 §12.5.3, a cały stan jest przechowywany na stosie. Dokładne kodowania zastępują `*`, wartość `q=0` jest jawnie odrzucana, nieprawidłowe `q` powoduje pominięcie danej pozycji, a przy tej samej wadze wygrywa element zgodny z kolejnością `pref_li` po stronie serwera; `*` przyznaje jedynie uprawnienia, a wynik zawsze jest elementem z listy preferencji.
- `Codec`, `OneShotEncoder`, `StreamEncoder` i `StreamDecoder` są w całości dystrybuowane statycznie. `CodecChain` łączy dowolną liczbę warstw, kończąc na `NoCodec`, bez potrzeby użycia `Box<dyn ...>`.
- `DecodeLimit` ogranicza okno przesuwne, skumulowaną ilość danych wyjściowych oraz liczbę zagnieżdżonych warstw, zanim niezaufane bajty trafią do dekodera.
- Zstandard wykorzystuje `mzstd` z jawnie ustawionym `window_log <= 23` (limit 8 MiB z RFC 9659, wymuszony w Chrome 123+ i Firefox 126+), a synchroniczne odświeżanie jest sterowane przez `ZSTD_e_flush`.
- Brotli wykorzystuje `brotli` z zakresem jakości `0..=11` i `lgwin <= 22`; gzip oraz zlib z RFC 1950 (`deflate`) współdzielą czysto-rustowy backend `zlib-rs` z `flate2`. Kodowanie i dekodowanie zapisują dane bezpośrednio do docelowej pojemności, unikając zbędnych kopii; gzip obsługuje wiele członów, przy czym wszyscy dzielą ten sam budżet wyjściowy.
- `default-features = false` nie łączy żadnego backendu kompresji. `zstd` i `br` można kompilować bez `std`; `gzip` i `deflate` wymagają `std`, ponieważ `flate2` nie posiada trybu `no_std`.

## Użycie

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

## Interfejs

- Tokeny kodowania: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (kolejno łączy wszystkie powtarzające się wartości nagłówków w tym samym buforze).
- Negocjacja: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Traity kodowania/dekodowania: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Statyczne kompozycje: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Ograniczenia: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Wbudowane algorytmy (włączane za pomocą cech): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (wymaga włączenia cechy `deflate`, nie jest dołączana do domyślnej listy negocjacji).
- Błędy: `CompressError`.
