# hio_http_base

HTTP/1.1, HTTP/2 და HTTP/3-ისთვის საერთო ბაიტურ დონის გრამატიკა.

სამივე პროტოკოლი იზიარებს ველის სახელებს, მართვას ბაიტებს, Huffman-კოდირების ცხრილებსა და სკანერს; ყველა თავმოყრილია აქ, რათა პროტოკოლის თითო ფენამ ცალკე ვერსია არ დაწეროს, რომლებიც შემდეგ თანდათან დაიშლება.

ველის მნიშვნელობის დასაწყისსა და ბოლოს არსებული ცარიელი სივრცეები (OWS) არის პროტოკოლებს შორის განსხვავება: HTTP/2 და HTTP/3 უარყოფს მათ RFC 9113 §8.2.1 და RFC 9114 §4.1.2-ის შესაბამისად, HTTP/1.1-ის ველის სტრიქონები კი ნებადართულებს და იჭრება მათ.

## ძირითადი მახასიათებლები

- RFC 9110-ის token-ების ცხრილი კომპილაციის დროს გენერირდება, მართვას ბაიტების სკანირება შესრულების დროს ირჩევს ყველაზე ფართო SIMD დონეს, ველის მნიშვნელობის UTF-8 შემოწმება კი მასთან ერთად ერთსა და იმავე გავლად იწვება.
- RFC 7541-ის B დანართის Huffman-ცხრილს, კოდირებელსა და შეზღუდული ზომის დეკოდირებელს თითოეულს მხოლოდ ერთი ვერსია აქვს.
- RFC 7541 §5.1-ისა და RFC 9204 §4.1-ის პრეფიქსური მთელი რიცხვებისთვის ერთი საერთო კოდირება-დეკოდირება გამოიყენება.
- HTTP/2-ის ველის შემოწმება და პსევდოთავსების სკანირება ერთდროულად ემსახურება როგორც კლიენტს, ისე სერვერს.
- შევსების გარეშე base64url კოდირება-დეკოდირება და `Method`/`StatusCode` ლექსიკონებიც ამ crate-ის მიერაა ერთიანად უზრუნველყოფილი.
- მხოლოდ `hio_buf`-ზეა დამოკიდებული და არცერთ პროტოკოლურ სტეკს ან მოვლენათა ციკლს არ იზიდავს.
- Cookie-ის მნიშვნელობის გრამატიკა, მოქმედების ვადის ზედა ზღვარი და შეცდომის ტექსტები ამ crate-ის მიერაა ერთიანად უზრუნველყოფილი, რათა RPC-ის ბირთვმა და მოწყობილობის cookie-ის ფენამ ისინი გააზიარონ.

## გამოყენება

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

let len = parse_decimal_u64(b"123");
assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## ინტერფეისი

- გრამატიკა: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- პრეფიქსური მთელი რიცხვები: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- ლექსიკონი (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- პსევდოთავსები: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
