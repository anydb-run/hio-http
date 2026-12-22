[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![အင်္ဂလိပ်](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![တရုတ်ရိုးရာ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ကလိုင်းန့်နှင့် ဆာဗာတို့ အတူအသုံးပြုသည့် HTTP/1.1 ဘိုက်အလွှာ ဖရိမ်းခွဲခြမ်းမှု။

နှစ်ဘက် ဦးတည်ချက်တို့က ပုံတူ wire ဖော်မတ်ကို ကျိုးချေသည်၊ ထို့ကြောင့် security-sensitive ကျောရိုး parser ကို တစ်ခုတည်းသာ ထိန်းသိမ်းသည် - field line ခွဲခြင်း၊ pre-read window၊ chunked transfer ဖြစ်ပေါ်ခြင်းနှင့် connection/framing field ပုံစံ။ RFC 9110 token ဇယားနှင့် control byte စိစစ်မှုသည် [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ကို ဝန်သား။ HTTP/2 နှင့် HTTP/3 ဝင်ရိုး။ protocol တစ်ခုတစ်ခုစီသည် ကိုယ်ပိုင် start line၊ direction နည်းစနစ်နှင့် error ဗျက်များကိုသာ ထိန်းသိမ်းသည်။

## အဓိက လက္ခဏာများ

- ဝင်ရိုး control byte စိစစ်မှုသည် machine word တစ်ကြိမ်ဖြင့် byte ၈ ကို အကဲဖြတ်ပြီး၊ token ဇယားကို compile-time တွင် ဖြစ်ပေါ်စေသည်။
- field နာမည်နှင့် field တန်ဖိုး နှစ်မျိုးလုံးသည် read window ပေါ်ရှိ byte ကွင်းဆက်များဖြစ်ပြီး၊ field ခွဲခြင်းတွင် content ကို ပြန်လည် မကူးယူပါ။
- read window သည် consumed နေရာကိုသာ ဦးတည်ပြီး byte မကူးလွှဲ၊ ပြည့်စုံသော header ကို တစ်ခုတည်း block တွင် zero-copy view အဖြစ် ချက် ခွဲခြင်း။
- တစ်ခုတည်းသော incremental header စိစစ်သူသည် line cursor၊ CRLF နှင့် empty line သတ်မှတ်ချက်၊ field မှတ်သားခြင်းနှင့် limit ၂ ကြိမ်ကို ဝန်သား၊ client နှင့် server သည် ကိုယ်ပိုင် start line၊ direction နည်းစနစ်နှင့် error တည်ဆောက်မှုကိုသာ ပေးသည်။
- `Connection`၊ `Content-Length` နှင့် `Transfer-Encoding` သော field ပုံစံ ကို ဤ crate တွင် တစ်ကြိမ်သာ လုပ်ဆောင်ပြီး၊ နှစ်ဘက်စလုံးသည် duplicate length နှင့် unknown coding နည်းစနစ်ကိုသာ ရွေးချယ်သည်။
- chunked ဖြစ်ပေါ်သူသည် state machine ကိုသာ ဝန်သား၊ read window၊ transfer နှင့် timeout ကို connection ကို ဝန်သား။
- error မျိုးအစား တစ်ခုတည်းသည် smuggling၊ protocol၊ field၊ limit ကျော်လွန်မှု၊ EOF၊ timeout နှင့် transfer မိတ်ဆက် အသားမပါ ကို ကွဲပြားစေပြီး၊ နှစ်ဘက်စလုံးသည် ကိုယ့်ကိုယ့် error များသို့ ဗျက်ချသည်။
- `hio_buf`၊ `hio_exec` နှင့် `hio_trait` တို့ကိုသာ မိတ်ဆက် အသားမပါ ဇယားချပြီး၊ concrete transport သို့မဟုတ် event loop နှင့် မသတ်မှတ်ပါ။

## အသုံးပြုပုံ

line တစ်ခု၏ field များကို ခွဲခြားခြင်း -

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name နှင့် field.val သည် input byte များကို ဝန်သား။
```

`AsyncReadRent` transport မည်သည့်အရာပေါ်မဆို header ကို ဖတ်ခိုးပြီး၊ ထို့နောက် chunked body ကို ဖတ်ခိုးခြင်း -

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// header ပြည့်စုံသောအထိ read window ကို ဆက်သွယ် ပြည့်စေပြီး၊ ထို့နောက် header ကို ချက် ခွဲခြင်း။
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // byte များကို caller သို့ ပေးပို့ပြီး၊ ထို့နောက် consume လုပ်သည်။
  body.consume(cnt);
}
```

## Interface

- grammar - `is_tchar`၊ `is_token`၊ `field_split`၊ `trim_ows`၊ `check_trailer`၊ `has_bad_ctl`၊ `has_bad_field_ctl`၊ `find_byte`၊ `find_lf`၊ `find_colon`။
- span - `Span`၊ `HeaderSpan`၊ `HeaderView`၊ `Field`၊ `INLINE_SPAN_CNT`။
- framing fold - `Framing`၊ `FramingErr`၊ `ContentLenPolicy`။
- read window - `Recv`။
- header စိစစ်ခြင်း - `HeadScan`၊ `HeadLine`။
- body - `BodyMode`၊ `BodyReader`၊ `H1Cfg`၊ `DEFAULT_MAX_HEAD_LEN`။
- error - `FrameErr`၊ `TXT_BARE_LF`၊ client နှင့် server ဝင်ရိုးသုံး `text` စာသားများ။
