# hio_http_base

HTTP/1.1၊ HTTP/2 နှင့် HTTP/3 တို့တွင် အတူအသုံးပြုသော ဘိုက်အဆင့် ဝါကျစည်းမျဉ်း။

ပရိုတိုကောသုံးမျိုးသည် ဖီးလ်းအမည်များ၊ ထိန်းချုပ်ဘိုက်များနှင့် Huffman ကုဒ်သွင်းအစဉ်များ၊ စကင်နာများကို အတူတကွ အသုံးပြုကြပြီး ဤနေရာတွင် တစ်စုတည်း စုစည်းထားခြင်းဖြင့် ပရိုတိုကောအလွှာတစ်ခုစီတွင် သီးခြားရေးသားပြီး အချိန်နှင့်အမျှ ကွဲပြားသွားသည့် အခြေအနေကို ရှောင်ရှားသည်။

ဖီးလ်းတန်ဖိုး၏ အစနှင့်အဆုံးရှိ ဟာကွက်များ (OWS) သည် ပရိုတိုကောများကြား ကွာခြားမှုရှိသည့်အချက်ဖြစ်သည်။ HTTP/2 နှင့် HTTP/3 သည် RFC 9113 §8.2.1၊ RFC 9114 §4.1.2 အရ ငြင်းပယ်ပြီး၊ HTTP/1.1 ၏ ဖီးလ်းစာကြောင်းများတွင် ခွင့်ပြုကာ ဖြတ်တောက်ပေးသည်။

## အဓိကလက္ခဏာများ

- RFC 9110 ၏ token ပြခန်းကို ကုဒ်ဖွဲ့စည်းချိန်တွင် ဖန်တီးထားပြီး၊ ထိန်းချုပ်ဘိုက် စကင်နာသည် အလုပ်လုပ်နေချိန်တွင် အကျယ်ဆုံး SIMD အဆင့်ကို ရွေးချယ်သည်။ ဖီးလ်းတန်ဖိုး၏ UTF-8 စစ်ဆေးမှုကိုလည်း ထိုစကင်နာနှင့် ပေါင်းစပ်၍ တစ်ကြိမ်တည်း ဖတ်ရှုစစ်ဆေးမှုအဖြစ် ဆောင်ရွက်သည်။
- RFC 7541 Appendix B ၏ Huffman ပြခန်း၊ ကုဒ်သွင်းကိရိယာနှင့် အမြင့်ဆုံးတန်ဖိုးကန့်သတ်ထားသော ကုဒ်ဖြေကိရိယာတို့သည် တစ်စုံစီသာ ရှိသည်။
- RFC 7541 §5.1 နှင့် RFC 9204 §4.1 တို့၏ အရှေ့ဆက်ကိန်းများသည် တစ်စုံတည်းသော ကုဒ်သွင်း/ကုဒ်ဖြေစနစ်ကို အတူအသုံးပြုသည်။
- HTTP/2 ဖီးလ်းစစ်ဆေးမှုနှင့် pseudo-header စကင်နာတို့သည် client နှင့် server နှစ်ဖက်စလုံးအတွက် တစ်ပြိုင်နက် ဝန်ဆောင်မှုပေးသည်။
- padding မပါသော base64url ကုဒ်သွင်း/ကုဒ်ဖြေစနစ်နှင့် `Method`/`StatusCode` စကားလုံးစာရင်းများကိုလည်း ဤ crate မှ တစ်စည်းတည်း ပံ့ပိုးပေးသည်။
- `hio_buf` ကိုသာ မှီခိုပြီး protocol stack သို့မဟုတ် event loop တစ်ခုမျှ မထည့်သွင်းထားပါ။
- Cookie တန်ဖိုးဝါကျ၊ အသက်တမ်းအထိအမားနှင့် အမှားအယွင်းဖော်ပြချက်များကို ဤ crate မှ တစ်စည်းတည်း ပံ့ပိုးပေးပြီး RPC kernel နှင့် device cookie layer တို့တွင် ပြန်လည်အသုံးပြုနိုင်သည်။

## အသုံးပြုပုံ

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

## အင်တာဖေ့စ်များ

- ဝါကျစည်းမျဉ်းများ: `is_tchar`၊ `is_token`၊ `has_bad_ctl`၊ `has_bad_field_ctl`၊ `validate_field_value`၊ `FieldValErr`၊ `trim_ows`၊ `is_hop_field`၊ `H2FieldErr`၊ `h2_field_err`၊ `h2_field_str_err`၊ `h2_response_name_ok`၊ `h2_response_field_ok`၊ `h2_trailer_field_ok`၊ `is_host_byte`၊ `valid_authority`၊ `valid_path`၊ `parse_decimal_u64`၊ `scheme_prefix_len`၊ `DEFAULT_MAX_FIELD_CNT`၊ `is_forbidden_trailer`၊ `te_trailers`၊ `h2_request_field_ok`၊ `parse_status_code`။
- Huffman: `huffman_len`၊ `huffman_encode`၊ `huffman_encode_into`၊ `huffman_decode`၊ `HuffmanError`။
- အရှေ့ဆက်ကိန်းများ: `ByteSink`၊ `encode`၊ `decode`၊ `PrefixIntErr`။
- Base64url (`b64`): `encoded_len`၊ `encode`၊ `decode`၊ `decode_exact`။
- စကားလုံးစာရင်း (`vocab`): `Method` (`from_bytes`၊ `as_str`၊ `is_head`၊ `is_idempotent`)၊ `StatusCode` (`from_u16`၊ `as_u16`၊ `is_success`၊ `is_bodyless`၊ `reason`)။
- Pseudo-header များ: `Pseudo`၊ `FieldErr`၊ `scan_pseudo`၊ `PseudoReqErr`၊ `validate_request_pseudo`။
- Cookie (`cookie`): `MAX_AGE_SEC`၊ `ERR_NAME`၊ `ERR_VALUE`၊ `value_ok`။
