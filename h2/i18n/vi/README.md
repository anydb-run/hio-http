[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Tiếng Anh](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Tiếng Trung giản thể](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Các nguyên ngữ định dạng luồng HTTP/2 dùng chung cho client và server của hio.

Nó gom lại những phần mà cả hai bên phải giữ nhất quán: HPACK theo RFC 7541, mã hóa/giải mã khung theo RFC 9113, và cổng phát sóng theo thế hệ trên một lõi duy nhất. Vùng đệm thống nhất sử dụng `hio_buf::LocalBuf`, các trường đã giải mã và vùng tải của khung đều trỏ đến cửa sổ đọc truyền, không sao chép nữa. Các mô-đun độc lập với nhau, bên gọi chỉ cần nhập những phần cần thiết.

## Các đặc điểm cốt lõi

- Bảng tĩnh HPACK được tạo ở giai đoạn biên dịch, việc mã hóa các trường thường dùng chỉ cần tra bảng khớp một lần, không quét, không cấp phát.
- Bảng Huffman lấy từ `hio_http_base`; khi giải mã, bảng nhanh 12 bit giải được một đến hai ký hiệu trong một lần, mã dài sẽ chuyển về giải mã từng bit theo quy chuẩn; các bit đệm, EOS nhúng và giới hạn mở rộng đều được kiểm tra.
- Bảng động tập trung các byte mục vào một `LocalBufMut` duy nhất, chỉ duy trì chỉ số vòng cho các bộ mô tả; chuỗi băm tên giúp cả khớp chính xác và khớp chỉ theo tên đều chỉ cần duyệt qua một lần.
- Dù vượt quá giới hạn của bên gọi, bộ giải mã vẫn tiêu thụ toàn bộ khối tiêu đề để đảm bảo bảng động dùng chung đồng bộ với bên đối tác; việc vượt giới hạn chỉ làm cho luồng tương ứng thất bại.
- Bộ đọc khung tái sử dụng cùng một cửa sổ đọc, khung hoàn chỉnh được cắt trực tiếp thành các chế độ xem cửa sổ, khung nhỏ không làm tăng số lần đọc và cũng không cấp phát riêng.
- Cổng phát sóng theo thế hệ dùng `Cell<u64>` để ghi lại thế hệ; bên chờ thay thế thế hệ trước rồi mới đăng ký, các thay đổi trạng thái xảy ra giữa lúc kiểm tra và đăng ký sẽ không làm mất tín hiệu đánh thức.
- Mỗi lần chờ đều giữ một nút độc lập, nhiều bên chờ cùng dùng một bộ đánh thức tác vụ sẽ không đánh thức hoặc hủy lẫn nhau.
- Chỉ phụ thuộc vào `hio_buf`, `hio_sync` và `hio_trait`, không ràng buộc với bất kỳ phương thức truyền hay vòng lặp sự kiện cụ thể nào.

## Cách sử dụng

Cả ba mô-đun đều có thể được nhập riêng lẻ. Đọc một khung:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx là bất kỳ phương thức truyền AsyncReadRent nào.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id và frame.payload
}
```

Giải mã khối tiêu đề yêu cầu:

```rust
use hio_h2::hpack::HpackDecoder;

// raw là LocalBuf chứa toàn bộ khối tiêu đề.
let mut dec = HpackDecoder::new();
// max_list_size chính là header list size trong RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name và field.val là các chế độ xem LocalBuf.
  }
}
```

Mã hóa một trường:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Chờ trạng thái dùng chung thay đổi:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Giao diện

- `frame`: `Frame` và `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, cùng các hằng số về loại khung, cờ, mã lỗi, định danh thiết lập và kích thước.
- `head`: `PendingHead`, `HeadFragErr` và `MAX_EMPTY_FRAG`, ghép tăng dần các khối đầu vượt `CONTINUATION` theo giới hạn byte và ngân sách khung rỗng.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` và `ENTRY_OVERHEAD`, kiểm tra phần đuôi bằng `trailer_ok`, mã hóa/giải mã Huffman được tái xuất từ `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` và `wait`.
- `mux`: máy trạng thái đa hợp kết nối dùng chung giữa máy khách và máy chủ (`conn::{Conn, Slot, Role, Fail}`), cửa sổ nhận và đo lường tín dụng (`flow::{ConnFlow, StreamFlow}`), không gian định danh luồng (`id::StreamId`), hàng đợi khung xuất (`out::{Out, MAX_PENDING_CTRL}`), tác vụ ghi hàng loạt (`pump::{Writer, write_pump}`, hỗ trợ tự động lùi tuần tự khi gặp `Unsupported`) và gửi thân điều khiển luồng (`send::{Env, SendSlot, SendEnd, send_body}`).
