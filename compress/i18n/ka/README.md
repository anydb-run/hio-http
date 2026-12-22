[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ინგლისური](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![მარტივი ჩინური](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

hio-ის კლიენტისა და სერვერისთვის საერთო HTTP შინაარსის კოდირების კონტრაქტი.

ეს პაკეტი მხოლოდ სამ ამოცანას ასრულებს, რომლებიც ყველა HTTP წერტილს სჭირდება, მაგრამ სუფთა ონლაინ-პროტოკოლის პაკეტს არ უნდა ეკისრებოდეს: RFC 9110-ის კოდირების ტოკენები, `Accept-Encoding`-ის მოლაპარაკების მენეჯერი და ნულოვანი `dyn` კოდირებისა და დეკოდირების Trait-ები Zstandard, Brotli და gzip განხორციელებებით. იგი მდებარეობს სუფთა გრამატიკის პაკეტის ზემოთ და `hio_srv`-ისა და `hio_req`-ის ქვემოთ, ამიტომ მხოლოდ ველების სლაისები არ იძულებულები არიან ჩარჩოს კოდირებისა და დეკოდირების ან რუნტაიმის ჩართვა.

## ძირითადი მახასიათებლები

- `Encoding` აღნიშნავს `identity`-ს, `zstd`-ს, `br`-ს, `gzip`-სა და ნებისმიერ `Custom(&'static str)` ტოკენს. მორგებული ტოკენების თანაბრობა შეფასდება HTTP ტოკენებისთვის დამახასიათებელი რეგისტრის მიმართ არამგრძნობიარე შედარებით, მაგრამ ისინი არ იქნებიან თანაბრები შიდა ვარიანტებთან.
- `parse_content_encoding_buf` ერთი გავლით ანალიზებს `Content-Encoding`-ის სიას და შედეგს მომხმარებლის საკუთარ ბუფერში ინახავს (შეიძლება სტეკზე, ნულოვანი ალოკაციით); უარყოფს არატოკენურ მნიშვნელობებს, უცნობ კოდირებებსა და დარჩენილ სივრცეზე მეტ ფენებს; `parse_content_encoding_li` კი იგივე შესასვლელია, რომელიც შედეგს `Vec`-ში ამატებს.
- `negotiate_accept_encoding` ახორციელებს RFC 9110 §12.5.3-ს; მთელი მდგომარეობა სტეკზე ინახება. ზუსტი კოდირებები ფარავს `*`-ს, `q=0` ნაჩვენები უარყოფაა, არამართებული `q` კი ამოჭრის შესაბამის ელემენტს; ერთნაირი წონის შემთხვევაში გამარჯვებულია სერვერის `pref_li`-ის მიხედვით პირველი ელემენტი; `*` მხოლოდ უფლებას ანიჭებს და შედეგი ყოველთვის პრიორიტეტების სიაში არსებული ელემენტია.
- `Codec`, `OneShotEncoder`, `StreamEncoder` და `StreamDecoder` ყველა სტატიკურად განაწილდება. `CodecChain` ნებისმიერ ფენებს აერთიანებს `NoCodec`-ით დასასრულად და არ საჭიროებს `Box<dyn ...>`-ს.
- `DecodeLimit` აზღუდავს სრიალ ფანჯარას, დაგროვილ გამომავალ მონაცემებსა და ჩაშენებულ ფენების რაოდენობას, სანამ არასანდო ბაიტები კოდირებისა და დეკოდირების მოდულში შევა.
- Zstandard-ისთვის გამოიყენება `mzstd`; მკაფიოდ დაისახება `window_log <= 23` (RFC 9659-ის 8 MiB ზედა ზღვარი, რომელიც Chrome 123+-სა და Firefox 126+-ში სავალდებულოა) და სინქრონული განახლება ხორციელდება `ZSTD_e_flush`-ით.
- Brotli-ისთვის გამოიყენება `brotli`, ხარისხის დიაპაზონით `0..=11` და `lgwin <= 22`; gzip და RFC 1950 zlib (`deflate`) ერთად იყენებენ `flate2`-ის სუფთა Rust-ის `zlib-rs` ბექენდს. კოდირება და დეკოდირება პირდაპირ სამიზნე სივრცეში ხდება ზედმეტი კოპირების თავიდან ასაცილებლად; gzip მხარს უჭერს მრავალ წევრს და ყველა წევრს ერთსა და იმავე გამომავალი მონაცემების ბიუჯეტს აძლევს.
- `default-features = false` არ აკავშირებს არცერთ კომპრესიის ბექენდს. `zstd` და `br` შეიძლება აიგოს `std`-ის გარეშე; `gzip` და `deflate` მოითხოვს `std`-ს, რადგან `flate2`-ს `no_std` რეჟიმი არ აქვს.

## გამოყენება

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

## ინტერფეისები

- კოდირების ტოკენები: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (გამეორებული თითოეული თავსართის მნიშვნელობას თანმიმდევრულად აერთიანებს იმავე ბუფერში).
- მოლაპარაკება: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- კოდირებისა და დეკოდირების Trait-ები: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- სტატიკური კომბინირება: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- შეზღუდვები: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- შიდა ალგორითმები (ფუნქციის ჩართვის მიხედვით): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (საჭიროებს `deflate` ფუნქციის ჩართვას და არ შედის მოლაპარაკების ნაგულისხმევ სიაში).
- შეცდომები: `CompressError`.
