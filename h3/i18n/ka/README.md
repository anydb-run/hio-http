# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) გადაცემის ფენაზე დაფუძნებული HTTP/3 და QPACK განხორციელება.

crate-ში განხორციელებულია RFC 9114-ის ჩარჩოები, კონტროლის ნაკადები და ორმხრივი მოთხოვნის ნაკადები, და RFC 9204 QPACK-ის სტატიკური ცხრილი და იმავე კავშირის ყველა მოთხოვნისთვის საერთო შეზღუდული დინამიკური ცხრილი. თითოეული კავშირი იყენებს მხოლოდ ერთ QUIC კავშირს, ყველა ნაკადი რჩება თავის ბირთვზე, ხოლო მოთხოვნის გზაში არ არის `Arc`, საკეტები, `dyn` ობიექტები ან დაფასებული future.

## წარმადობის შეფასება

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md)-ის ორსტეკიანი სერვერით სრულ-ეშელონიანი შედარება. ტესტი ჩატარდა ადგილობრივად; ტერმინალში მოცემული მნიშვნელობები ყველა პირდაპირი გაზომვის შედეგია:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## ძირითადი მახასიათებლები

- განხორციელებულია RFC 9114-ის `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` და `MAX_PUSH_ID` ჩარჩოები.
- კონტროლის ნაკადის პირველი ჩარჩო აუცილებლად უნდა იყოს `SETTINGS`; უარყოფილია განმეორებადი საკვანძო ერთმხრივი ნაკადები და ახალი მოთხოვნები უარყოფილია `GOAWAY`-ში მითითებული ნაკადის ნომრის მიხედვით.
- კლიენტი არასოდეს აცხადებს `MAX_PUSH_ID`-ს; `PUSH_PROMISE`-ის მიღებისას ან სარეკომენდაციო ნაკადის გამოჩენისას კავშირი `H3_ID_ERROR`-ით წყდება; სერვერი კი `PUSH_PROMISE`-ის მიღებისას მას `H3_FRAME_UNEXPECTED`-ით უარყოფს.
- უცნობი ტიპის ჩარჩოები, GREASE ტიპის ჩარჩოები და უცნობი სეტინგები უსაფრთხოდ უგულებელყოფილია; HTTP/2-ისთვის დატოვებული ჩარჩოს ნომრები უარყოფილია `H3_FRAME_UNEXPECTED`-ით.
- QPACK-ის სტატიკური ცხრილი, პრეფიქსის მთელი რიცხვები, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-ის საშუალებით საერთო Huffman-ის სტრიქონები, კოდირებისა და დეკოდირების ერთმხრივი ნაკადები, დინამიკურ ცხრილში ჩასმა, კოპირება, წრიული ჩანაცვლება, მონაკვეთის დადასტურება, ნაკადის გაუქმება და ჩასმების რაოდენობის ზრდა. Huffman-ის გარეშე გრძელი სახელისა და მნიშვნელობის ველები პირდაპირ მიუთითებს HEADERS ჩარჩოს ბუფერზე და აღარ კოპირდება ცალ-ცალკე ველად.
- როდესაც ველის მონაკვეთისთვის საჭირო ჩასმების რაოდენობა ჯერ არ არის მიღწეული, ელოდება მოპირდაპირე მხარის კოდირების ნაკადს; ჩანართის მიღებისთანავე იგი დეკოდირდება და მისი შესრულება შეზღუდულია უკვე გამოცხადებული დაბლოკილი ნაკადების ზედა ზღვრით.
- კოდირების მოწყობილობა მონაკვეთების დადასტურებისას წინ აწევს მიღებული ჩასმების რაოდენობას და, როდესაც ამ რაოდენობაში დამატებული დინამიკური ცხრილის ჩანართების ფანჯარა ამოიწურება, დინამიკურ ცხრილში ჩასმებს აღარ აწვდის; Required Insert Count მეორე მხარის მიერ არ წაიკითხება როგორც გადატრიალებული მნიშვნელობა.
- სერვერისა და კლიენტის კავშირის ტიპები უზრუნველყოფს მოთხოვნის თავსართებს, ნაკადიან მოთხოვნის სხეულს, trailer-ებს, ნაკადიან პასუხსა და `GOAWAY`-ს.
- სერვერი თითოეული მოთხოვნის ნაკადისთვის ცალკე აანალიზებს მოთხოვნის თავსართებს, ამიტომ ნელი თავსართები არ აფერხებს შემდეგ მიღებულ ნაკადებს.
- როდესაც წამოუკითხავი მოთხოვნის ან პასუხის სხეული იგება, მოპირდაპირე მხარეს ეგზავნება `STOP_SENDING` და თავისუფლდება ნაკადისა და კავშირის ნაკადის კონტროლის კვოტა.
- `read_timeout` მხოლოდ ერთმხრივი ნაკადის ხელშეკრულებასა და მოთხოვნის ან პასუხის ნაკადის ერთჯერად წაკითხვას უწესებს შეზღუდვას; უკვე დაარსებული კონტროლისა და QPACK ნაკადები შეიძლება დიდხანს იყოს უმოქმედო, ამიტომ ის არ არის კავშირის უმოქმედობის დროის ზღვარი.
- `head_timeout` უწესებს შეზღუდვას მთლიანი თავსართის წაკითხვის დაწყებიდან (პირველი ბაიტის მოლოდინის ჩათვლით) მისი ველების დეკოდირების დასრულებამდე გასულ საერთო დროს; მოიცავს QPACK-ის დაბლოკვის მოლოდინსაც, ამიტომ ნელი ან დაბლოკილი თავსართი დიდხანს არ დაიკავებს თავსართის დავალებას; სხეულის წაკითხვა კვლავ მხოლოდ `read_timeout`-ით არის შეზღუდული.
- პასუხის დაწერისას, შემდეგი ბლოკის მოლოდინის დროს, ერთდროულად მეთვალყურეობს მოპირდაპირე მხარის `STOP_SENDING`-ს; ნაკადის გაუქმებისას პროდიუსერი დაუყოვნებლივ გამოიღვიძებს და გადის.
- მოთხოვნის თავსართები შეამოწმდება RFC 9114-ის შესაბამისად: თავსართის სახელი უნდა იყოს პატარა ასოებით, ველების მნიშვნელობები არ უნდა იწყებოდეს ან სრულდებოდეს SP-ით ან HTAB-ით, პსევდო-თავსართები უნდა იყოს ჩვეულებრივ ველებამდე, პსევდო-თავსართები არ უნდა განმეორდეს, ზედიზედ გადაცემის ველები აკრძალულია და შემოწმდება `content-length`-იც.

## გამოყენება

სრული, საშვებელი მაგალითი მოცემულია `examples/echo.rs`-ში: იგი აწყობს თვითმოწერილ QUIC წერტილს, ამუშავებს ერთ მოთხოვნას და ბეჭდავს პასუხს.

სერვერი QUIC-ის ხელშეკრულების დასრულების შემდეგ:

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

კლიენტი:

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

QUIC-ის TLS კონფიგურაცია `alpn_protocols`-ში აუცილებლად უნდა მოიცავდეს `hio_h3::ALPN_H3`-ს.

## ინტერფეისები

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: მოპირდაპირე მხარის `SETTINGS` ჩარჩოში მოცემული სეტინგები.
- `QpackEncoder` და `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` და `static_entry`: დინამიკური ცხრილი და RFC-ის სტატიკური ჩანართები.
- `HeaderField`, `RequestHead`, `ResponseHead` და `validate_field`: დეკოდირებული თავსართის ტიპები და ველების სინტაქსის შემოწმება.
- `response_from_field` და `trailer_from_field`: რეაგირების თავსართისა და trailer-ის მონაკვეთების გაშლა; თითოეული ველისთვის სინტაქსური სკანირება მხოლოდ ერთხელ მიმდინარეობს, `content-length` იმავე სკანირების დროს იშლება.
- `Error`, `Result`, `code` და `ALPN_H3`: შეცდომის ტიპები და პროტოკოლის მუდმივები.
