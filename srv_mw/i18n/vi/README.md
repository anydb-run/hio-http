[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Tiếng Anh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Tiếng Trung giản thể](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Các middleware HTTP đa dụng của [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP client đáng tin cậy, CORS, giới hạn kích thước thân yêu cầu và nhật ký thời gian xử lý yêu cầu.

Middleware chỉ đọc tiêu đề yêu cầu, đầu cuối kết nối và thuộc tính yêu cầu, không nhận dạng phân mảnh RPC, cookie thiết bị và mã xác minh, do đó ứng dụng máy chủ thông thường và nhân RPC có thể dùng chung cùng một bộ lớp.

## Tính năng

- `RealIp` lần lượt phân tích địa chỉ máy khách từ `CF-Connecting-IP`, `X-Real-IP` và mục cuối của `X-Forwarded-For`, hỗ trợ `ip:port` và `[ipv6]:port`. Chỉ đọc tiêu đề proxy khi bật tin cậy một cách rõ ràng; tiêu đề đơn giá trị phải xuất hiện đúng một lần và được phân tích nguyên vẹn, nếu lặp lại hoặc chứa dấu phẩy sẽ bị từ chối. Tiêu đề đầu tiên tồn tại theo thứ tự trên được ưu tiên phân tích độc quyền; nếu không có tiêu đề ứng viên hoặc không thể phân tích thì chuyển về sử dụng đầu cuối kết nối. Khi cần phân tích riêng một tiêu đề, gọi `RealIp::parse_head`.
- `set_real_ip` ghi `IpAddr` đã phân tích vào thuộc tính yêu cầu, `real_ip_of` / `real_ip_of_attr` đọc giá trị này và chuyển về sử dụng đầu cuối kết nối nếu không có. `Ip` đóng gói địa chỉ thành một giá trị yêu cầu.
- `Cors` trả lời `204` cho yêu cầu `OPTIONS` kiểm tra trước chứa `Access-Control-Request-Method` và công bố các phương thức cùng tiêu đề yêu cầu được phép; `OPTIONS` thông thường vẫn đi vào định tuyến bình thường. `Cors::new` mặc định cho phép mọi nguồn và không kèm thông tin xác thực, do đó phản hồi mang `*` và không có trường xác thực; thông tin xác thực được bật rõ ràng bằng `with_credential(true)`, sau đó chính sách ký hiệu đại diện sẽ phản hồi lại nguồn yêu cầu thay vì `*`. Chính sách dựa trên nguồn yêu cầu luôn gửi `Vary: Origin` ngay cả khi yêu cầu không có nguồn. `Origin` bị lặp sẽ bị từ chối: không tham gia kiểm tra trước và cũng không được phản hồi lại. `CorsOrigin` hỗ trợ mọi nguồn, phản hồi lại nguồn và danh sách nguồn cố định. Tiêu đề yêu cầu mặc định chỉ cho phép `content-type`; các tiêu đề khác phải thêm rõ ràng qua `allow_header`.
- `BodyLimit` từ chối bằng mã `413` khi độ dài khai báo hoặc thân yêu cầu đã nhận vượt quá giới hạn.
- `TraceLog` thông qua `log` xuất ra trên target `hio_srv_mw::trace` phương thức, đường dẫn, mã trạng thái cuối cùng, địa chỉ client đã phân giải và thời gian xử lý, kèm dạng kv có cấu trúc số byte phản hồi `byte` và kết cục luồng bất thường `outcome`. Đối với phản hồi đệm không phải luồng, `byte` lấy từ `Response::body_len` khi middleware trả về, tức trước khi nén tích hợp phía máy chủ và quá trình mã hóa của `CompressLayer::new` / `with_cfg` ở giai đoạn ghi ra; nếu dùng ngăn xếp tùy chỉnh `CompressLayer::with_stack` và muốn tính cả độ dài sau mã hóa của phản hồi đệm, cần đặt `CompressLayer::with_stack` vào lớp trong của `TraceLog`. Đối với phản hồi luồng thông thường và phản hồi ghi tiêu đề trễ, nhật ký được gửi sau khi luồng kết thúc hoặc bị hủy, thời gian xử lý, mã trạng thái và `byte` đều ghi nhận theo số byte thực tế đã ghi ra sau khi nén; mức nhật ký tự động chọn `Info`, `Warn` (4xx hoặc `aborted`) hoặc `Error` (5xx hoặc `io_err`) theo mã trạng thái và kết cục luồng, nếu target chưa bật `Error` thì không đo thời gian xử lý.

## Sử dụng

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Nguồn kèm thông tin xác thực và tiêu đề mã xác minh cần cho phép rõ ràng
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Lớp đăng ký sau nằm ở lớp ngoài, RealIp phân giải địa chỉ trước để TraceLog ghi nhận được IP client thực
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Các lớp này cũng có thể gắn trực tiếp vào bộ định tuyến của `hio_srv`.

`Ip` được tích hợp vào nhân RPC qua bộ trích xuất:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Giao diện

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, triển khai `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: hàm ghi và đọc có kiểu; khóa thuộc tính là hằng nội bộ, chỉ có thể lưu `IpAddr`.
- `Ip`: `get`, cùng các trường địa chỉ công khai; triển khai `hix::Extract`, các hàm nghiệp vụ nhận qua `Ext<Ip>`.
- `Cors` và `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
