# hio_http_base

HTTP/1.1, HTTP/2 և HTTP/3 արձանագրությունների ընդհանուր բայթային քերականությունը։

Երեք արձանագրություններն օգտագործում են միևնույն դաշտերի անվանումները, կառավարման բայթերը, Huffman-կոդավորման աղյուսակներն ու սկաներները, որոնք կենտրոնացված են այստեղ՝ խուսափելու համար, որ յուրաքանչյուր արձանագրության շերտն իր անհատուկ տարբերակը գրի և աստիճանաբար տարանջատվի։

Դաշտի արժեքի սկզբն ու վերջին դատարկ տառերը (OWS) արձանագրությունների տարբերությունն են․ HTTP/2-ն ու HTTP/3-ը դրանք մերժում են՝ համաձայն RFC 9113 §8.2.1-ի և RFC 9114 §4.1.2-ի, իսկ HTTP/1.1-ի դաշտային տողերում թույլատրվում են ու կրճատվում։

## Հիմնական առանձնահատկությունները

- RFC 9110-ի token-ների աղյուսակը կազմվում է կոդավորման փուլում, կառավարման բայթերի սկանավորման ժամանակ ընտրվում է առավելագույն SIMD մակարդակը, իսկ դաշտի արժեքի UTF-8-ստուգումը միաձուլվում է նույն անցման հետ։
- RFC 7541-ի B հավելվածի Huffman-աղյուսակը, կոդավորիչը և սահմանափակված ապակոդավորիչը կան միայն մեկ օրինակով։
- RFC 7541 §5.1-ի և RFC 9204 §4.1-ի նախածանցային ամբողջ թվերն օգտագործում են մեկ ընդհանուր կոդավորման ու ապակոդավորման համակարգ։
- HTTP/2-ի դաշտերի ստուգումն ու կեղծ գլխավորների սկանավորումը միաժամանակ ծառայում են և՛ հաճախորդին, և՛ սերվերին։
- Առանց լրացումի base64url-ի կոդավորման ու ապակոդավորման համակարգը, ինչպես նաև `Method`/`StatusCode` բառապաշարները նույնպես միասնականորեն տրամադրվում են այս crate-ի կողմից։
- Այն կախված է միայն `hio_buf`-ից՝ չներդնելով որևէ արձանագրության կույտ կամ իրադարձությունների օղակ։
- Cookie-ի արժեքի քերականությունը, առավելագույն գոյատևման ժամկետը և սխալների հաղորդագրությունները միասնականորեն տրամադրվում են այս crate-ի կողմից՝ RPC-ի միջուկի և սարքերի cookie-շերտի կրկնակի օգտագործման համար։

## Օգտագործում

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

## Հարակցություններ

- Քերականություն՝ `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`։
- Huffman՝ `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`։
- Նախածանցային ամբողջ թվեր՝ `ByteSink`, `encode`, `decode`, `PrefixIntErr`։
- Base64url (`b64`)՝ `encoded_len`, `encode`, `decode`, `decode_exact`։
- Բառապաշար (`vocab`)՝ `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`)։
- Կեղծ գլխավորներ՝ `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`։
- Cookie (`cookie`)՝ `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`։
