# hio_h3

[hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) သွယ်တန်းအလွှာအပေါ် အခြေခံ၍ အကောင်အထည်ဖော်ထားသော HTTP/3 နှင့် QPACK။

crate သည် RFC 9114 ၏ ဖရိမ်များ၊ ထိန်းချုပ်မှုစီးဆင်းမှုနှင့် နှစ်ဖက်စလိုက် တောင်းဆိုမှုစီးဆင်းမှုများကို အကောင်အထည်ဖော်ထားသည့်အပြင် RFC 9204 QPACK ၏ တည်ငြိမ်သောဇယားနှင့် ချိတ်ဆက်မှုတစ်ခုတည်းအတွင်း တောင်းဆိုမှုအားလုံး အတူတကွအသုံးပြုသည့် အကန့်အသတ်ရှိသော ဒိုင်းနမစ်ဇယားတို့ကိုလည်း အကောင်အထည်ဖော်ထားသည်။ ချိတ်ဆက်မှုတစ်ခုစီသည် QUIC ချိတ်ဆက်မှုတစ်ခုတည်းကိုသာ သုံးစွဲပြီး စီးဆင်းမှုအားလုံးသည် ၎င်းတို့၏ ကိုယ်ပိုင် core များပေါ်တွင်ပင် ဆက်လက်ရှိနေသည်။ တောင်းဆိုမှုလမ်းကြောင်းတွင် `Arc`၊ lock၊ `dyn` object သို့မဟုတ် box လုပ်ထားသော future များ မရှိပေ။

## စွမ်းဆောင်ရည်အကဲဖြတ်မှု

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) ၏ dual-stack ဆာဗာကို အသုံးပြု၍ အစမှအဆုံး နှိုင်းယှဉ်မှုပြုလုပ်ထားသည်။ ကိုယ်ပိုင်ကွန်ပျူတာပေါ်တွင် လည်ပတ်ထားပြီး terminal အတွင်းရှိ ကိန်းဂဏန်းအားလုံးမှာ တိုင်းတာမှုအတိအကျများဖြစ်သည်—

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## အဓိကလက္ခဏာများ

- RFC 9114 ၏ `DATA`၊ `HEADERS`၊ `CANCEL_PUSH`၊ `SETTINGS`၊ `PUSH_PROMISE`၊ `GOAWAY` နှင့် `MAX_PUSH_ID` ဖရိမ်များကို အကောင်အထည်ဖော်ထားသည်။
- ထိန်းချုပ်မှုစီးဆင်းမှု၏ ပထမဆုံးဖရိမ်မှာ `SETTINGS` ဖြစ်ရမည်။ ထပ်တလဲလဲရှိသော အဓိက တစ်ဖက်သတ်စီးဆင်းမှုများကို ငြင်းပယ်ပြီး `GOAWAY` အတွင်းရှိ စီးဆင်းမှုနံပါတ်အရ တောင်းဆိုမှုအသစ်များကို ငြင်းပယ်သည်။
- ကလိုင်းန့်ဘက်က `MAX_PUSH_ID` ကို မည်သည့်အခါမျှ ကြေညာခြင်းမရှိဘဲ `PUSH_PROMISE` ကို ရရှိပါက သို့မဟုတ် push စီးဆင်းမှုက `H3_ID_ERROR` ဖင့် ချိတ်ဆက်မှုကို ပိတ်ပါက ချိတ်ဆက်မှုကို ပိတ်သည်။ ဆာဗာဘက်က `PUSH_PROMISE` ကို ရရှိပါက `H3_FRAME_UNEXPECTED` ဖင့် ငြင်းပယ်သည်။
- မသိသော ဖရိမ်အမျိုးအစားများ၊ GREASE ဖရိမ်အမျိုးအစားများနှင့် မသိသော setting များကို ဘေးကင်းစွာ လျစ်လျူရှုသည်။ HTTP/2 တွင် သတ်မှတ်ထားသော ဖရိမ်နံပါတ်များကို `H3_FRAME_UNEXPECTED` ဖင့် ငြင်းပယ်သည်။
- QPACK ၏ တည်ငြိမ်သောဇယား၊ prefix ကိန်းပြည့်များ၊ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ဖင့် အတူတကွအသုံးပြုသော Huffman string များ၊ encoder နှင့် decoder တို့၏ တစ်ဖက်သတ်စီးဆင်းမှုများ၊ ဒိုင်းနမစ်ဇယားထဲသို့ ထည့်သွင်းမှု၊ ကူးယူမှု၊ circular eviction၊ segment confirmation၊ စီးဆင်းမှုဖျက်သိမ်းမှုနှင့် ထည့်သွင်းမှုအရေအတွက် တိုးမြှင့်မှုတို့ကို အကောင်အထည်ဖော်ထားသည်။ Huffman မဟုတ်သော ရှည်လျားသော field name များနှင့် field value များကို HEADERS ဖရိမ် buffer တွင် တိုက်ရိုက်ညွှန်းဆိုအသုံးပြုပြီး field တစ်ခုချင်းစီကို ထပ်မံကူးယူခြင်း မရှိတော့ပေ။
- field segment အတွက် လိုအပ်သော ထည့်သွင်းမှုအရေအတွက် မပြည့်သေးသည့်အခါ တစ်ဖက်ရှိ encoder စီးဆင်းမှုကို စောင့်ဆိုင်းသည်။ entry ရောက်ရှိလာသည်နှင့်တစ်ပြေးညီ ဖတ်ဖွင့်ပြီး ကြိုတင်ကြေညာထားသော blocked stream အများဆုံးအရေအတွက်၏ ကန့်သတ်ချက်အောက်တွင် ဆောင်ရွက်သည်။
- အင်ကုဒါသည် section အတည်ပြုချက်များ ရရှိသည်နှင့်အမျှ လက်ခံရရှိထားသည့် insert count ကို ရှေ့တိုးပေးပြီး၊ ထို count ပေါင်း dynamic table entry window ကုန်သွားပြီးနောက် dynamic table ထဲသို့ ထည့်သွင်းတော့မည် မဟုတ်ပါ။ ထို့ကြောင့် Required Insert Count ကို peer ဘက်က ပြန်လည်ပတ်သွားသည့်တန်ဖိုးအဖြစ် ဖတ်ရှုမိမည် မဟုတ်ပါ။
- ဆာဗာနှင့် ကလိုင်းန့်ဘက် ချိတ်ဆက်မှုအမျိုးအစားများက တောင်းဆိုမှု header၊ stream လုပ်သော request body၊ trailer၊ stream လုပ်သော response နှင့် `GOAWAY` တို့ကို ပံ့ပိုးသည်။
- ဆာဗာသည် တောင်းဆိုမှုစီးဆင်းမှုတစ်ခုစီအတွက် တောင်းဆိုမှု header ကို သီးခြား parse လုပ်သဖြင့် နှေးကွေးသော header သည် နောက်တွင် လက်ခံရရှိသော စီးဆင်းမှုများကို မတားဆီးပေ။
- မဖတ်ရသေးသော request body သို့မဟုတ် response body ကို ပစ်ချလိုက်သည့်အခါ တစ်ဖက်သို့ `STOP_SENDING` ပို့၍ စီးဆင်းမှုနှင့် ချိတ်ဆက်မှု၏ flow control quota ကို ပြန်လည်လွတ်ပေးသည်။
- `read_timeout` သည် တစ်ဖက်သတ်စီးဆင်းမှု handshake နှင့် တောင်းဆိုမှု သို့မဟုတ် response စီးဆင်းမှု၏ တစ်ကြိမ်ဖတ်ရယူမှုကိုသာ ကန့်သတ်သည်။ တည်ဆောက်ပြီးသော ထိန်းချုပ်မှုစီးဆင်းမှုများနှင့် QPACK စီးဆင်းမှုများသည် အချိန်ကြာမြင့်စွာ တိတ်ဆိတ်နေနိုင်သဖြင့် ယင်းသည် ချိတ်ဆက်မှု idle timeout မဟုတ်ပေ။
- `head_timeout` သည် header တစ်ခုလုံးကို ဖတ်ရယူမှုစတင်ချိန် (ပထမ byte ကို စောင့်ဆိုင်းချိန်အပါအဝင်) မှ field များကို ဖတ်ဖွင့်ပြီးချိန်အထိ စုစုပေါင်းကြာချိန်ကို ကန့်သတ်သည်။ QPACK blocked စောင့်ဆိုင်းချိန်လည်း ပါဝင်သဖြင့် နှေးကွေးသော သို့မဟုတ် blocked ဖြစ်နေသော header သည် header task ကို အချိန်ကြာမြင့်စွာ သိမ်းဆည်းထားခြင်းမရှိပေ။ body ဖတ်ရယူမှုမှာမူ `read_timeout` ဖင့်သာ ကန့်သတ်ဆဲဖြစ်သည်။
- response ရေးသားနေစဉ် နောက်တစ်တုံးကို စောင့်ဆိုင်းနေချိန်တွင် တစ်ဖက်၏ `STOP_SENDING` ကိုလည်း တစ်ပြိုင်နက်စောင့်ကြည့်သည်။ စီးဆင်းမှုကို ဖျက်သိမ်းလိုက်သည်နှင့် producer ကို ချက်ချင်း waking ပြုလုပ်၍ exit လုပ်စေသည်။
- တောင်းဆိုမှု header ကို RFC 9114 အတိုင်း စစ်ဆေးသည်။ header name သည် lowercase ဖြစ်ရမည်၊ field value သည် SP သို့မဟုတ် HTAB ဖင့် စတင် သို့မဟုတ် အဆုံးသတ်၍မရ၊ pseudo-header များသည် ပုံမှန် field များအရှေ့တွင် ရှိရမည်၊ pseudo-header များကို ထပ်တလဲလဲထား၍မရ၊ hop-by-hop field များကို ခွင့်မပြုဘဲ `content-length` ကိုလည်း စစ်ဆေးသည်။

## အသုံးပြုနည်း

အပြည့်အစုံ လည်ပတ်နိုင်သော ဥပမာကို `examples/echo.rs` တွင် တွေ့မြင်နိုင်သည်။ ယင်းသည် self-signed QUIC endpoint ကို စတင်ပြီး တောင်းဆိုမှုတစ်ခုကို ကိုင်တွယ်ကာ response ကို ပြသသည်။

ဆာဗာသည် QUIC handshake ပြီးစီးပြီးနောက်—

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

ကလိုင်းန့်ဘက်—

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

QUIC ၏ TLS configuration တွင် `alpn_protocols` အတွင်း `hio_h3::ALPN_H3` ကို ထည့်သွင်းထားရမည်။

## interface များ

- `H3ServerConn`: `accept`၊ `accept_request`၊ `take_request`၊ `goaway`၊ `goaway_with`၊ `accepted_max`၊ `stop`၊ `finish`၊ `close`၊ `peer_setting`၊ `peer_addr`၊ `fail`။
- `H3ClientConn`: `connect`၊ `request`၊ `open_request`၊ `goaway_id`၊ `peer_setting`၊ `conn`။
- `H3Request`: `peer`၊ `head`၊ `body`၊ `send`၊ `into_part`။
- `RequestBody`: `next_chunk`၊ `read_all`၊ `trailer_li`၊ `content_length`။
- `ResponseWriter`: `write_head`၊ `write_data`၊ `write_chunk`၊ `finish`၊ `reset`၊ `stopped`၊ `fail`။
- `H3ResponseReader`: `recv_head`၊ `next_chunk`၊ `read_all`၊ `cancel`၊ `trailer_li`။
- `H3Response`: `status`၊ `header_li`၊ `body`၊ `trailer_li`။
- `H3ConnCfg`: `max_head_len`၊ `max_header_cnt`၊ `max_body_len`၊ `read_timeout`၊ `head_timeout`၊ `qpack_max_table_capacity`၊ `qpack_blocked_stream`။
- `H3Setting`: တစ်ဖက်၏ `SETTINGS` ဖရိမ်အတွင်းရှိ setting များ။
- `QpackEncoder` နှင့် `QpackDecoder`: `new`၊ `encode`၊ `decode`၊ `feed_encoder`၊ `feed_decoder`၊ `take_pending`။
- `DynTable`၊ `STATIC_TABLE` နှင့် `static_entry`: ဒိုင်းနမစ်ဇယားနှင့် RFC တည်ငြိမ်သော entry များ။
- `HeaderField`、`RequestHead`、`ResponseHead` နှင့် `validate_field`：ဒစ်ကုဒ်ဖြေရှင်းပြီးနောက် header အမျိုးအစားများနှင့် ဖီးလ်ဒ် syntax စစ်ဆေးခြင်း။
- `response_from_field` နှင့် `trailer_from_field` — response header section နှင့် trailer section တို့ကို ဖတ်ရှုခွဲခြားပြီး၊ field တစ်ခုချင်းစီအတွက် grammar scanning ကို တစ်ပတ်တည်းသာ လုပ်ဆောင်ကာ `content-length` ကိုလည်း ထို scanning တစ်ပတ်အတွင်းမှာပင် ဖတ်ရှုခွဲခြားသည်။
- `Error`、`Result`、`code` နှင့် `ALPN_H3`：error အမျိုးအစားများနှင့် protocol ကိန်းသေများ။
