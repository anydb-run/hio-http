[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Tiếng Anh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Tiếng Trung giản thể](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Khế ước mã hóa nội dung HTTP dùng chung cho client và server của hio.

Gói này chỉ phụ trách ba việc mà mỗi endpoint HTTP đều cần nhưng các gói giao thức thuần không nên đảm nhận: token mã hóa theo RFC 9110, bộ đàm phán `Accept-Encoding`, cùng các Trait giải mã/mã hóa không dùng `dyn` và các triển khai Zstandard, Brotli, gzip. Gói nằm trên các gói ngữ pháp thuần và dưới `hio_srv` cùng `hio_req`, do đó việc chỉ phân tích slice của trường sẽ không buộc phải đưa vào bộ giải mã/mã hóa frame hay runtime.

## Các tính năng cốt lõi

- `Encoding` biểu thị `identity`, `zstd`, `br`, `gzip` và bất kỳ token `Custom(&'static str)` nào. Tính bằng nhau của token tùy chỉnh được so sánh theo quy tắc không phân biệt hoa/thường của token HTTP, nhưng sẽ không bằng với các biến thể tích hợp sẵn.
- `parse_content_encoding_buf` phân tích danh sách `Content-Encoding` trong một lần duyệt duy nhất vào bộ đệm do bên gọi sở hữu (dùng stack được, không cấp phát), đồng thời từ chối các phần tử không phải token, mã hóa không xác định và số lớp vượt quá dung lượng còn lại; `parse_content_encoding_li` là điểm vào tương tự nhưng ghi bổ sung vào `Vec`.
- `negotiate_accept_encoding` triển khai RFC 9110 §12.5.3, toàn bộ trạng thái được giữ trên stack. Mã hóa chính xác bao phủ `*`, `q=0` bị từ chối rõ ràng, `q` không hợp lệ sẽ bỏ qua mục đó, các mục cùng trọng số sẽ thắng theo thứ tự `pref_li` của server; `*` chỉ được cấp quyền, kết quả luôn là một phần tử trong danh sách ưu tiên.
- `Codec`, `OneShotEncoder`, `StreamEncoder` và `StreamDecoder` đều được phân tán tĩnh. `CodecChain` kết hợp bất kỳ lớp nào với `NoCodec` làm đơn vị kết thúc, không cần `Box<dyn ...>`.
- `DecodeLimit` giới hạn cửa sổ trượt, đầu ra tích lũy và số lớp lồng nhau trước khi các byte không đáng tin cậy đi vào bộ giải mã/mã hóa.
- Zstandard sử dụng `mzstd`, ghi rõ `window_log <= 23` (giới hạn 8 MiB của RFC 9659, bắt buộc đối với Chrome 123+ và Firefox 126+), đồng thời dùng `ZSTD_e_flush` để điều khiển làm mới đồng bộ.
- Brotli sử dụng `brotli`, với phạm vi chất lượng `0..=11` và `lgwin <= 22`; gzip và zlib theo RFC 1950 (`deflate`) dùng chung backend `zlib-rs` thuần Rust của `flate2`, quá trình nén/giải nén ghi trực tiếp vào dung lượng mục tiêu để tránh sao chép thừa, trong đó gzip hỗ trợ nhiều thành viên và cho phép tất cả các thành viên chia sẻ cùng một ngân sách đầu ra.
- `default-features = false` không liên kết bất kỳ backend nén nào. `zstd` và `br` có thể được xây dựng mà không cần `std`; `gzip` và `deflate` yêu cầu `std` vì `flate2` không có chế độ `no_std`.

## Cách sử dụng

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

## Giao diện

- Token mã hóa: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (gộp lần lượt từng giá trị đầu vào lặp lại vào cùng một bộ đệm).
- Đàm phán: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait giải mã/mã hóa: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Kết hợp tĩnh: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Giới hạn: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Các thuật toán tích hợp (bật/tắt theo tính năng): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (cần bật tính năng `deflate`, không được thêm vào danh sách đàm phán mặc định).
- Lỗi: `CompressError`.
