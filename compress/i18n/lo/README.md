[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ອັງກິດ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![ຈີນແບບຫຍໍ້](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

ຂໍ້ເຫັນພ້ອມກັນດ້ານການເຂົ້າລະຫັດເນື້ອຫາ HTTP ທີ່ລູກຄ້າ ແລະ ເຊີບເວີຂອງ hio ໃຊ້ຮ່ວມກັນ.

ແພັກເກດນີ້ຮັບຜິດຊອບພຽງສາມຢ່າງທີ່ທຸກຈຸດເຂົ້າ HTTP ຕ້ອງການ ແຕ່ແພັກເກດໂປຣໂຕຄອລແບບບໍ່ມີຊັ້ນເສີມບໍ່ຄວນຮອງຮັບ: ໂທເຄັນການເຂົ້າລະຫັດຕາມ RFC 9110, ເຄື່ອງເຈລະຈາ `Accept-Encoding`, ແລະ Trait ສຳລັບການເຂົ້າ/ແຍກລະຫັດທີ່ບໍ່ໃຊ້ `dyn` ໃດໆ ພ້ອມການຈັດການ Zstandard, Brotli ແລະ gzip. ມັນຢູ່ເທິງແພັກເກດไวยากรณ์ລ້ວນ ແລະ ຢູ່ລຸ່ມ `hio_srv` ກັບ `hio_req`, ດັ່ງນັ້ນການແຍກສ່ວນຂໍ້ມູນຂອງຟິລด์ເທົ່ານັ້ນຈຶ່ງບໍ່ຈຳເປັນຕ້ອງນຳເອົາການເຂົ້າ/ແຍກຟຣຳ ຫຼື ເວລາເຮັດວຽກເຂົ້າມາ.

## ຈຸດເດັ່ນຫຼັກ

- `Encoding` ສະແດງ `identity`, `zstd`, `br`, `gzip` ແລະ ໂທເຄັນ `Custom(&'static str)` ໃດໆ. ການທຽບຄວາມເທົ່າກັນຂອງໂທເຄັນທີ່ກຳນົດເອງຈະທຽບແບບບໍ່ສຳຄັນຕົວພິມຕ່ຳ/ເທິງຕາມໂປຣໂຕຄອລ HTTP, ແຕ່ຈະບໍ່ເທົ່າກັບຮູບແບບທີ່ມີມາໃຫ້ແຕ່ກ່ອນ.
- `parse_content_encoding_buf` ຈະແຍກລາຍການ `Content-Encoding` ໃນການທ່ອງຜ່ານພຽງຄັ້ງດຽວ ແລະ ບັນທຶກຜົນລົງບັບເຟີຂອງຜູ້ເອີ້ນໃຊ້ (ໃຊ້ສະເຕັກກໍ່ໄດ້, ນ້ອມແບບ zero-allocation) ໂດຍຈະປະຕິເສດໂທເຄັນທີ່ບໍ່ຖືກຕ້ອງ, ການເຂົ້າລະຫັດທີ່ບໍ່ຮູ້ຈັກ ແລະ ຈຳນວນຊັ້ນທີ່ເກີນຂີດຈຳທີ່ເຫຼືອ; `parse_content_encoding_li` ເປັນຈຸດເຂົ້າໃຊ້ຮູບແບບດຽວກັນແຕ່ຈະເພີ່ມຂໍ້ມູນລົງໃນ `Vec`.
- `negotiate_accept_encoding` ຈັດຕາມ RFC 9110 §12.5.3, ສະຖານະທັງໝົດຢູ່ໃນສະເຕັກ. ການເຂົ້າລະຫັດທີ່ແນ່ນອນຈະທົດແທນ `*`, `q=0` ຈະຖືກປະຕິເສດຢ່າງຊັດເຈນ, `q` ທີ່ບໍ່ຖືກຕ້ອງຈະຖືກຂ້າມ, ແລະ ເມື່ອນ້ຳໜັກເທົ່າກັນຈະໃຊ້ລຳດັບ `pref_li` ຂອງເຊີບເວີຕັດສິນ; `*` ຈະມອບສິດພຽງຢ່າງດຽວ ແລະ ຜົນທີ່ໄດ້ຈະເປັນອົງປະກອບໃນລາຍການທີ່ມັກກ່ອນສະເໝີ.
- `Codec`, `OneShotEncoder`, `StreamEncoder` ແລະ `StreamDecoder` ທັງໝົດຈະຖືກຈັດສັນແບບສະຖິດ. `CodecChain` ໃຊ້ `NoCodec` ເປັນໜ່ວຍສິ້ນສຸດເພື່ອລວມຊັ້ນໃດໆເຂົ້າກັນ ໂດຍບໍ່ຈຳເປັນຕ້ອງໃຊ້ `Box<dyn ...>`.
- `DecodeLimit` ຈະຈຳກັດແວ່ນໜ່ວຍຍ້ອນຍ້າຍ, ຂໍ້ມູນຜົນລວມ ແລະ ຈຳນວນຊັ້ນແຊກຊ້ອນ ກ່ອນທີ່ບາຍທີ່ບໍ່ໜ້າເຊື່ອຖືຈະເຂົ້າສູ່ຕົວເຂົ້າ/ແຍກລະຫັດ.
- Zstandard ໃຊ້ `mzstd`, ຂຽນ `window_log <= 23` ຢ່າງຊັດເຈນ (ຂີດສູງສຸດ 8 MiB ຕາມ RFC 9659, ເຊິ່ງ Chrome 123+ ແລະ Firefox 126+ ບັງຄັບໃຊ້) ແລະ ໃຊ້ `ZSTD_e_flush` ເພື່ອບັນທຶກຂໍ້ມູນແບບສູນກາງ.
- Brotli ໃຊ້ `brotli`, ຂອບເຂດ quality ແມ່ນ `0..=11`, `lgwin <= 22`; gzip ແລະ RFC 1950 zlib (`deflate`) ໃຊ້ຮ່ວມ backend ສະເພາະ Rust ຂອງ `zlib-rs` ຈາກ `flate2`, ການ encode ແລະ decode ຂຽນລົງຄວາມຈຸເປົ້າໝາຍໂດຍກົງເພື່ອຫຼີກລ່ຽງການກ໊ອບປີ້ນເກີນ, ໃນນັ້ນ gzip ສະໜັບສະໜູນຫຼາຍສະມາຊິກ ແລະ ໃຫ້ທຸກສະມາຊິກແບ່ງປັນງົບປະມານຜົນລັບດຽວກັນ.
- `default-features = false` ຈະບໍ່ link backend ການບີບອັດໃດໆ. `zstd` ແລະ `br` ສາມາດ build ໄດ້ໂດຍບໍ່ມີ `std`; `gzip` ແລະ `deflate` ຕ້ອງມີ `std` ເພາະ `flate2` ບໍ່ມີໂໝດ `no_std`.

## ການໃຊ້ງານ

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

## ເອກເປີ

- ໂທເຄັນການເຂົ້າລະຫັດ: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ລວມຄ່າຫົວຂໍ້ທີ່ເກີດຂຶ້ນຊ້ຳກັນແຕ່ລະຄ່າລົງໃນບັບເຟີດຽວກັນ).
- ການເຈລະຈາ: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait ສຳລັບການເຂົ້າ/ແຍກລະຫັດ: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- ການລວມແບບສະຖິດ: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- ຂໍ້ຈຳກັດ: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- ອັນກໍຣິທຶມສະແດງໃສ່ໃນຕົວ (ອາໄສ feature flag): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (ຕ້ອງເປີດ feature `deflate`, ບໍ່ຖືກເພີ່ມໃນລາຍການ negotiate ໂດຍປົກກະຕິ).
- ຂໍ້ຜິດພາດ: `CompressError`.
