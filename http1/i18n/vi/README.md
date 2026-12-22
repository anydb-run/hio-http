[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Tiếng Trung giản thể](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Phân tách khung ở tầng byte HTTP/1.1 dùng chung cho client và server của hio.

Cả hai hướng đều phân tích cùng một định dạng dòng, do đó nhân phân tích nhạy cảm về bảo mật chỉ giữ lại một bản duy nhất: tách dòng trường, cửa sổ đọc trước, giải mã truyền chunked và gộp các trường kết nối/phân tách khung. Bảng token và quét byte điều khiển theo RFC 9110 được lấy từ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), dùng chung với HTTP/2 và HTTP/3. Mỗi lớp giao thức chỉ giữ lại dòng khởi tạo, chính sách hướng và ánh xạ lỗi riêng.

## Đặc điểm cốt lõi

- Quét byte điều khiển dùng chung kiểm tra tám byte cùng lúc theo kích thước từ máy, bảng token được tạo trong giai đoạn biên dịch.
- Cả tên trường và giá trị trường đều là các khoảng byte trên cửa sổ đọc; việc tách trường không sao chép nội dung.
- Cửa sổ đọc chỉ đẩy vị trí đã tiêu thụ về phía trước mà không di chuyển byte, toàn bộ tiêu đề được tách trực tiếp thành các chế độ xem không sao chép trên cùng một khối.
- Bộ quét tiêu đề tăng dần duy nhất giữ con trỏ dòng, cơ chế xác định CRLF và dòng trống, bộ đếm trường cùng hai giới hạn trên; client và server chỉ cung cấp dòng khởi tạo, chính sách hướng và cấu trúc lỗi.
- Việc gộp các trường `Connection`, `Content-Length` và `Transfer-Encoding` được thực hiện một lần trong crate này; hai phía chỉ chọn chính sách về độ dài trùng lặp và mã hóa không xác định.
- Bộ giải mã chunked chỉ lưu trữ máy trạng thái; cửa sổ đọc, truyền và thời gian chờ đều do kết nối cung cấp.
- Một kiểu lỗi duy nhất phân biệt smuggling, lỗi giao thức, lỗi trường, vượt giới hạn, EOF, hết thời gian chờ và lỗi truyền; hai phía tự ánh xạ sang lỗi tương ứng của mình.
- Chỉ phụ thuộc vào `hio_buf`, `hio_exec` và `hio_trait`, không ràng buộc với bất kỳ phương thức truyền hay vòng lặp sự kiện cụ thể nào.

## Cách sử dụng

Tách một dòng trường:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name và field.val mượn byte từ đầu vào.
```

Đọc tiêu đề trên bất kỳ phương thức truyền `AsyncReadRent` nào, sau đó đọc thân chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Tiếp tục nạp cửa sổ đọc cho đến khi chứa toàn bộ tiêu đề, rồi tách tiêu đề ra.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Giao byte cho bên gọi, sau đó tiêu thụ chúng.
  body.consume(cnt);
}
```

## Giao diện

- Cú pháp: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Khoảng: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Gộp phân tách khung: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Cửa sổ đọc: `Recv`.
- Quét tiêu đề: `HeadScan`, `HeadLine`.
- Thân dữ liệu: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Lỗi: `FrameErr`, `TXT_BARE_LF`, cùng với các chuỗi văn bản `text` dùng chung cho client và server.
