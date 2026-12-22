[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingelesa](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Txineraz sinplifikatua](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio bezeroaren eta zerbitzariaren artean partekatutako HTTP eduki-kodetzearen hitzarmena.

Pakete honek hiru arazori baino ez die arrenitzen: HTTP mutur guztiek behar dituztenak, baina protokolo hutseko paketeek ez dute kargatu beharrekoak. Hauek dira: RFC 9110 eduki-kodetze-tokenak, `Accept-Encoding` negoziatzailea, eta `dyn` erabilizik gabeko kodetze-deskodetze Trait-a, baita Zstandard, Brotli eta gzip-en implementazioak ere. Gramatika hutseko paketearen gainean eta `hio_srv` zein `hio_req`-en azpitik kokatzen da; beraz, atalak soilik analizatzeak ez du behartzen frameen kodetzea edo deskodetzea, ezta runtime-a sartzea ere.

## Ezaugarri nagusiak

- `Encoding`-ek `identity`, `zstd`, `br`, `gzip` eta edozein `Custom(&'static str)` token adierazten ditu. Token pertsonalizatuen berdintasuna HTTP tokenek berez dakarten moduan, maiuskulak eta minuskulak bereizten ez direla kontuan hartuta, kalkulatzen da; baina ez dira barneko bariantzekin berdinak izango.
- `parse_content_encoding_buf`-ek behin igarotzen du `Content-Encoding` zerrenda deitzailearen bufer propio batera (pila gainean nahikoa, esleitzerik gabe), eta baztertzen ditu token ez diren balioak, ezagutzen ez diren kodetzeak eta gainerako edukieraren gainditzen duten geruza kopuruak; `parse_content_encoding_li`-k `Vec`-ra gehitzeko sarrera bera eskaintzen du.
- `negotiate_accept_encoding`-ek RFC 9110 §12.5.3 gauzatzen du, egoera guztiak pilan mantenduz. Kodetze zehatzak `*` estaltzen du, `q=0` argi eta garbi baztertzen du, `q` baliogabeek elementua saltatzen dute, eta pisu bera dutenek zerbitzariaren `pref_li` ordenaren arabera irabazten dute; `*`-k baimena bakarrik ematen du, eta emaitza beti da lehentasu-zerrendako elementu bat.
- `Codec`, `OneShotEncoder`, `StreamEncoder` eta `StreamDecoder` guztiak estatikoki banatzen dira. `CodecChain`-ek `NoCodec` amaiera-unitatearekin edozein geruzatako konbinazioa eratzen du, `Box<dyn ...>` behar gabe.
- `DecodeLimit`-ek leiho irristagarria, metatutako irteera eta geruzen sakonera mugatzen ditu, ez-sinesgarriak diren byteak kodetze-deskodetzailean sartu aurretik.
- Zstandard-ek `mzstd` erabiltzen du, `window_log <= 23` argi idazten duela (RFC 9659-ko 8 MiB-ko muga, Chrome 123+ eta Firefox 126+-ek derrigorrez ezartzen dutena), eta `ZSTD_e_flush` bidez freskatze sinkronoak bultzatzen ditu.
- Brotli-k `brotli` erabiltzen du, kalitate-tarteak `0..=11` eta `lgwin <= 22`; gzip-ek eta RFC 1950 zlib-ek (`deflate`) `flate2`-ren Rust hutseko `zlib-rs` atzealdea partekatzen dute, kodetzea eta deskodetzea zuzenean helburuko edukieran idazten direla kopiatze alferrik saihesteko; gzip-ek hainbat kide onartzen ditu, eta kide guztiek irteerarako aurrekontu bera partekatzen dute.
- `default-features = false` ezartzeak ez du inolako konpresio-atzealderik lotzen. `zstd` eta `br` `std` gabe eraiki daitezke; `gzip` eta `deflate`-k `std` dakarte, `flate2`-k ez duelako `no_std` modurik.

## Erabilera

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

## Interfazeak

- Kodetze-tokenak: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` eta `parse_content_encoding_field_li` (atalburu-balio bakoitza, berriro agertzen bada, bufer berean metatzen du).
- Negoziazioa: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned` eta `NEGOTIATE_MAX_PREF`.
- Kodetze-deskodetze Trait-ak: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` eta `DecodeStep`.
- Konbinazio estatikoak: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder` eta `PassDecoder`.
- Mugak: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE` eta `DEFAULT_MAX_LAYER_CNT`.
- Barneko algoritmoak (ezaugarri-etenbideen arabera): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}` eta `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (`deflate` ezaugarria aktibatu behar da; ez da negoziazio-zerrenda lehenetsian sartzen).
- Erroreak: `CompressError`.
