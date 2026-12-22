# hio_http_base

HTTP/1.1, HTTP/2 жана HTTP/3 үчүн жалпы байт деңгээлдиндеги грамматика.

Үч протокол талаа аттарын, башкаруу байттарын жана Huffman коддоо таблицаларын сканерлөөчүлөр менен бирге колдонушат; алар бул жерде борборлоштурулуп, ар бир протокол катмары өзүнчө жазып акырында бутага бөлүнүп кетпеши үчүн камсыздалат.

Талаа маанинин башындагы жана аягындагы боштуктар (OWS) протоколдордун айырмасын аныктайт: HTTP/2 жана HTTP/3 аларды RFC 9113 §8.2.1, RFC 9114 §4.1.2 боюнча жол бербейт, ал эми HTTP/1.1 талаа саптарында уруксат этип, кыскартат.

## Негизги өзгөчөлүктөр

- RFC 9110 токендер таблицасы компиляция учурунда түзүлөт, башкаруу байттарын сканерлөө иштөө учурунда эң кең SIMD деңгээлин тандайт, талаа маанинин UTF-8 текшерүүсү ошол эле бир өтүүдө ага бириктирилет.
- RFC 7541 Appendix B бөлүмүндөгү Huffman таблицасы, коддогуч жана чектелген сыйымдуулуктагы декоддогучтун ар бири бир гана нускада берилет.
- RFC 7541 §5.1 жана RFC 9204 §4.1 бөлүмдөрүндөгү префикстүү бүтүн сандар бирдиктүү коддоо-декоддоо механизми аркылуу колдонулат.
- HTTP/2 талааларын текшерүү жана псевдо-баштамы сканерлөө кардар тарапты да, серверди да тейлейт.
- Толтуруусуз base64url коддоо-декоддоо, ошондой эле `Method`/`StatusCode` сөздүктөрү да ушул crate аркылуу бирдиктүү түрдө берилет.
- Тек `hio_buf`ке көз каранды болуп, эч кандай протоколдук стек же окуялар ийри сызыгын киргизбейт.
- Cookie маанинин грамматикасы, жашоо мөөнөтүнүн чеги жана ката билдирүүлөрү ушул crate аркылуу бирдиктүү түрдө берилип, RPC өзөгү менен түзмөктөрдүн cookie катмары тарабынан кайра колдонулат.

## Колдонуу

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

## Интерфейстер

- Грамматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префикстүү бүтүн сандар: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Сөздүк (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдо-баштамы: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
