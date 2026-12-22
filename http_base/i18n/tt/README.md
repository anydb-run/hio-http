# hio_http_base

HTTP/1.1, HTTP/2 һәм HTTP/3 өчен уртак байт дәрәҗәсендәге грамматика.

Өч протокол да кыр исемнәрен, идарә байтларын, Huffman кодлау таблицаларын һәм сканерларын уртак куллана; алар монда тупланган, шуның белән һәр протокол катламы аермача язу һәм акрынлап таралу куркынычы бетерелә.

Кыр кыйммәтләренең башындагы һәм ахырындагы бушлыклар (OWS) — протоколлар аермасының урыны: HTTP/2 һәм HTTP/3, RFC 9113 §8.2.1 һәм RFC 9114 §4.1.2 буенча, аларны кабул итми, ә HTTP/1.1 кыр юлларында аларга рөхсәт ителә һәм киселә.

## Төп үзенчәлекләр

- RFC 9110-ның token таблицасы компиляция вакытында төзелә, идарә байтларын сканерлау эш вакытында иң киң SIMD дәрәҗәсен сайлый, ә кыр кыйммәтләренең UTF-8 тикшерүе шул ук бер үтешкә берләштерелә.
- RFC 7541 Appendix B-ның Huffman таблицасы, кодлаучысы һәм чикле декодлаучысы — һәркайсы бер генә.
- RFC 7541 §5.1 һәм RFC 9204 §4.1-дәге префикслы бөтен саннар бер үк кодлау-декодлау системасын уртак куллана.
- HTTP/2 кырларын тикшерү һәм псевдо-башлыкларны сканерлау бер үк вакытта клиентка да, серверга да хезмәт итә.
- Тулыландырусыз base64url кодлау-декодлау һәм `Method`/`StatusCode` сүзлекләре дә бу crate тарафыннан бердәм тәкъдим ителә.
- Тик `hio_buf`-ка гына таяна, бернинди протокол стекасын яки вакыйгалар циклын кертми.
- Cookie кыйммәтләренең грамматикасы, гомер чиге һәм хата белдерүләре бу crate тарафыннан бердәм тәкъдим ителә, RPC төше һәм җайланма cookie катламы өчен кабат куллануга бирелә.

## Куллану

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

## Интерфейслар

- Грамматика: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Префикслы бөтен саннар: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Сүзлек (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Псевдо-башлыклар: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
