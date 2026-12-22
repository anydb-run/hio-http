[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Englanti](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Yksinkertaistettu kiina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio-asiakkaan ja -palvelimen yhteinen HTTP-sisällön koodaussopimus.

Tämä paketti hoitaa vain kolme asiaa, joita jokainen HTTP-päätepiste tarvitsee mutta joita puhtaan linjaprotokollan paketin ei olisi syytä kantaa: RFC 9110:n koodaustunnukset, `Accept-Encoding`-sovittaja sekä nolla `dyn`-allokointia vaativat koodaus- ja purkuraajapinnat ja Zstandard-, Brotli- ja gzip-toteutukset. Se sijaitsee puhtaan kieliopillisen paketin yläpuolella ja `hio_srv`- sekä `hio_req`-pakettien alapuolella, joten pelkkien kenttäviipaleiden jäsennys ei pakota ottamaan käyttöön ruutujen koodausta tai ajonaikaa.

## Keskeiset ominaisuudet

- `Encoding` edustaa `identity`-, `zstd`-, `br`- ja `gzip`-tunnuksia sekä mitä tahansa `Custom(&'static str)`-tunnusta. Mukautettujen tunnusten yhtäläisyys määritetään HTTP-tunnusten isosta ja pienestä kirjaimesta riippumattomalla vertailulla, mutta ne eivät ole yhtä suuria kuin sisäänrakennetut variantit.
- `parse_content_encoding_buf` käy läpi `Content-Encoding`-luettelon yhdellä kierroksella ja purkaa sen soittajan omaan puskuriin (pinossa riittää, nolla allokointeja). Se hylkää ei-tunnuksia, tuntemattomat koodaukset ja jäljellä olevan kapasiteetin ylittävät kerrostasot; `parse_content_encoding_li` on samanlainen sisäänkäytävä, joka liittää tuloksen `Vec`-tallennukseen.
- `negotiate_accept_encoding` toteuttaa RFC 9110 §12.5.3:n, ja kaikki sen tila säilytetään pinossa. Täsmälliset koodaukset kattavat `*`-merkinnän, `q=0` hylätään nimenomaisesti, virheelliset `q`-arvot ohittavat kyseisen vaihtoehdon ja samalla painoarvolla palvelimen `pref_li`-järjestys ratkaisee voittajan; `*`-merkintä myöntää ainoastaan valtuutuksen, ja tulos on aina jokin etusijalistalle kuuluva vaihtoehto.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ja `StreamDecoder` jakautuvat kaikki staattisesti. `CodecChain` yhdistää minkä tahansa määrän kerroksia `NoCodec`-lopetusyksiköllä ilman `Box<dyn ...>`-rakennetta.
- `DecodeLimit` rajoittaa liukuvaan ikkunaan, kertyneeseen tulostukseen ja sisäkkäisten kerrosten lukumäärään ennen kuin epäluotettavat tavut pääsevät koodaus- tai purkuraajapintaan.
- Zstandard käyttää `mzstd`-kirjastoa ja kirjoittaa eksplisiittisesti `window_log <= 23` (RFC 9659:n 8 MiB:n yläraja, jota Chrome 123+ ja Firefox 126+ vaativat). Synkroninen tyhjennys ohjataan `ZSTD_e_flush`-komennolla.
- Brotli käyttää `brotli`-kirjastoa, ja sen laatualue on `0..=11` sekä `lgwin <= 22`. Gzip ja RFC 1950:n zlib (`deflate`) käyttävät yhteisesti `flate2`-kirjaston puhdasta Rust-toteutusta `zlib-rs`. Koodaus ja purkaminen kirjoitetaan suoraan kohdekapasiteettiin ylimääräisten kopioiden välttämiseksi. Gzip tukee useita jäseniä, ja ne kaikki jakavat saman tulostusbudjetin.
- `default-features = false` ei linkitä yhtäkään pakkaustakapintaa. `zstd` ja `br` voidaan koota ilman `std`-ominaisuutta. `gzip` ja `deflate` edellyttävät `std`-ominaisuutta, koska `flate2` ei tarjoa `no_std`-tilaa.

## Käyttö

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

## Rajapinnat

- Koodaustunnukset: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf` ja `parse_content_encoding_field_li` (yhdistää toistuvat otsikkokenttien arvot peräkkäin samaan puskuriin).
- Sovittaminen: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned` ja `NEGOTIATE_MAX_PREF`.
- Koodaus- ja purkuraajapinnat: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder` ja `DecodeStep`.
- Staattiset yhdistelmät: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder` ja `PassDecoder`.
- Rajoitukset: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE` ja `DEFAULT_MAX_LAYER_CNT`.
- Sisäänrakennetut algoritmit (ominaisuuksien mukaan): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}` ja `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (edellyttää `deflate`-ominaisuuden ottamista käyttöön; ei sisällytetä oletussovituslistaan).
- Virheet: `CompressError`.
