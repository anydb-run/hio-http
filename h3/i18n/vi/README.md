# hio_h3

HTTP/3 và QPACK được triển khai dựa trên lớp truyền tải [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate này triển khai các khung, luồng điều khiển và luồng yêu cầu hai chiều theo RFC 9114, cùng với bảng tĩnh và bảng động có giới hạn dùng chung cho tất cả các yêu cầu trong cùng một kết nối theo RFC 9204 QPACK. Mỗi kết nối chỉ chiếm một kết nối QUIC duy nhất, tất cả các luồng đều được giữ trên lõi tương ứng, và trong đường dẫn yêu cầu không có `Arc`, khóa, đối tượng `dyn` hay future được đóng gói.

## Đánh giá hiệu năng

So sánh đầu cuối thông qua máy chủ hai ngăn xếp của [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Chạy trên máy cục bộ, các giá trị trong terminal đều là kết quả đo thực tế:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Các tính năng cốt lõi

- Triển khai các khung `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` và `MAX_PUSH_ID` theo RFC 9114.
- Khung đầu tiên của luồng điều khiển phải là `SETTINGS`, từ chối các luồng một chiều quan trọng bị trùng lặp, và từ chối yêu cầu mới theo số luồng trong `GOAWAY`.
- Máy khách không bao giờ khai báo `MAX_PUSH_ID`; khi nhận được `PUSH_PROMISE` hoặc luồng đẩy sẽ đóng kết nối bằng `H3_ID_ERROR`; máy chủ khi nhận được `PUSH_PROMISE` vẫn từ chối bằng `H3_FRAME_UNEXPECTED`.
- Các loại khung không xác định, loại khung GREASE và các mục cài đặt không xác định đều được bỏ qua một cách an toàn; các số khung được giữ lại của HTTP/2 bị từ chối bằng `H3_FRAME_UNEXPECTED`.
- Bảng tĩnh QPACK, số nguyên tiền tố, chuỗi Huffman dùng chung qua [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), luồng một chiều của bộ mã hóa và bộ giải mã, chèn bảng động, sao chép, loại bỏ theo vòng, xác nhận phân đoạn, hủy luồng và tăng bộ đếm chèn. Các tên trường và giá trị trường dài không dùng Huffman được tham chiếu trực tiếp vào bộ đệm khung HEADERS, không còn sao chép từng trường.
- Khi bộ đếm chèn cần thiết cho phân đoạn trường chưa đạt, hệ thống chờ luồng mã hóa của bên kia; ngay khi mục được nhận sẽ giải mã và tuân theo giới hạn luồng bị chặn đã khai báo.
- Bộ mã hóa tăng số lần chèn đã nhận được theo từng đoạn đã xác nhận, và sau khi cửa sổ mục bảng động cộng với số lần chèn này bị dùng hết sẽ không chèn vào bảng động nữa, Required Insert Count sẽ không bị phía đối diện đọc thành giá trị tràn vòng.
- Loại kết nối máy chủ và máy khách cung cấp tiêu đề yêu cầu, thân yêu cầu dạng luồng, trailer, phản hồi dạng luồng và `GOAWAY`.
- Máy chủ phân tích riêng tiêu đề yêu cầu cho mỗi luồng yêu cầu; tiêu đề yêu cầu xử lý chậm sẽ không chặn các luồng được chấp nhận sau đó.
- Khi thân yêu cầu hoặc thân phản hồi chưa đọc hết bị loại bỏ, hệ thống gửi `STOP_SENDING` đến bên kia để giải phóng luồng và hạn mức kiểm soát luồng của kết nối.
- `read_timeout` chỉ giới hạn quá trình bắt tay luồng một chiều và mỗi lần đọc của luồng yêu cầu hoặc phản hồi; các luồng điều khiển và luồng QPACK đã thiết lập có thể im lặng trong thời gian dài, do đó đây không phải là thời gian chờ hết hạn khi kết nối rảnh.
- `head_timeout` giới hạn tổng thời gian để đọc hoàn chỉnh một tiêu đề (bao gồm cả việc chờ byte đầu tiên) cho đến khi các trường được giải mã xong, bao gồm cả thời gian chờ bị chặn của QPACK; tiêu đề chậm hoặc bị chặn sẽ không chiếm giữ tác vụ tiêu đề trong thời gian dài; việc đọc body vẫn chỉ bị giới hạn bởi `read_timeout`.
- Khi ghi phản hồi và chờ khối tiếp theo, hệ thống đồng thời lắng nghe `STOP_SENDING` từ bên kia; khi luồng bị hủy, nhà sản xuất sẽ được đánh thức ngay lập tức để thoát.
- Tiêu đề yêu cầu được xác minh theo RFC 9114: tên tiêu đề phải viết thường, giá trị trường không được bắt đầu hoặc kết thúc bằng SP hoặc HTAB, các tiêu đề giả phải đứng trước các trường thông thường, không được lặp lại, cấm các trường theo từng bước nhảy, và kiểm tra `content-length`.

## Sử dụng

Xem `examples/echo.rs` để biết ví dụ đầy đủ có thể chạy được: nó khởi tạo điểm cuối QUIC tự ký, xử lý một yêu cầu và in ra phản hồi.

Máy chủ sau khi quá trình bắt tay QUIC hoàn tất:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Máy khách:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

Cấu hình TLS của QUIC phải liệt kê `hio_h3::ALPN_H3` trong `alpn_protocols`.

## Giao diện

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Các cài đặt trong khung `SETTINGS` của bên kia.
- `QpackEncoder` và `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` và `static_entry`: Bảng động và các mục tĩnh theo RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` và `validate_field`: các kiểu tiêu đề đã giải mã và kiểm tra cú pháp trường.
- `response_from_field` và `trailer_from_field`: phân tích đoạn đầu phản hồi và đoạn trailer, mỗi trường chỉ được quét cú pháp một lần, `content-length` được phân tích trong cùng một lần quét.
- `Error`, `Result`, `code` và `ALPN_H3`: kiểu lỗi và hằng số giao thức.
