# hio_h3

HTTP/3 և QPACK իրականացում [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) փոխանցման մակարդակի հիման վրա։

crate-ը իրականացնում է RFC 9114-ի ֆրեյմերը, կարգավորման հոսքերը և երկուսժեղ անձնագրի հոսքերը, ինչպես նաև RFC 9204 QPACK-ի ստատիկ աղյուսակը և սահմանափակված ատեստային աղյուսակը, որը բաժանված է նույն միացման բոլոր անձնագրերի միջև։ Յուրաքանչյուր միացում զբաղեցնում է միայն մեկ QUIC միացում, բոլոր հոսքերը մնում են իրենց պատկանելի ծնցի վրա, և անձնագրի ճանապարհում չկա `Arc`, փական, `dyn` օբյեկտ կամ ամփոփված future։

## Կատարելու գնահատական

[hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) կրկնակի ստակային սերվերի միջոցով ծայրից-ծայր համեմատություն։ Գործարկված տեղում, տերմինալում թվային արժեքները բոլորը իրական չափումներն են՝

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Հիմնական հատկանիշներ

- Իրականացնում է RFC 9114-ի `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` և `MAX_PUSH_ID` ֆրեյմերը։
- Կարգավորման հոսքի առաջին ֆրեյմը պետք է լինի `SETTINGS`, կրկնված էական միուղղանելի հոսքերը զրկվում են, և նոր անձնագրերը զրկվում են `GOAWAY`-ում նշված հոսքի համարով։
- Գործիքը երբեք չի հայտարարում `MAX_PUSH_ID`, `PUSH_PROMISE`-ի կամ ուղարկված հոսքի ստացման դեպքում միացումը փակվում է `H3_ID_ERROR`-ով, իսկ սերվերը `PUSH_PROMISE` ստանալիս նույնպես զրկում է `H3_FRAME_UNEXPECTED`-ով։
- Անհայտ ֆրեյմի տիպերը, GREASE ֆրեյմի տիպերը և անհայտ կարգավորումների դրվագները անվտանգ կերպով անտեսվում են. HTTP/2-ի համար ապահովված ֆրեյմի համարները զրկվում են `H3_FRAME_UNEXPECTED`-ով։
- QPACK ստատիկ աղյուսակ, նախագծված ամբողջ թվեր, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) միջոցով կիսվող Huffman հաշվարկներ, համակարգչի և անհամարի միուղղանելի հոսքեր, ատեստային աղյուսակի ընդհանուր, պատճենում, ցիկլական զրկում, հատվածի հաստատում, հոսքի զրկում և ընդհանուր հաշվի ավելացում։ Ոչ Huffman երկար դրվագների անունները և արժեքները ուղղակի հղում են HEADERS ֆրեյմի բուֆերին, այլևս դրվագ առ դրվագ պատճեն չեն արվում։
- Երբ դրվագի հատվածի համար անհրաժեշտ ընդհանուր հաշիչը դեռ չի հասել, սպասում է հակապետական համակարգչի հոսքին, թեսիսը հասնելու հետ անմիջապես անհամարում է և սահմանափակված է հայտարարված զրկված հոսքերի վերին սահմանով։
- Կոդավորիչը հատվածի հաստատմանը համապատասխան առաջ է մղում ընդունված ներդրումների հաշվիչը, և այդ հաշվիչին ավելացված դինամիկ աղյուսակի տողերի պատուհանը լիանալուց հետո դինամիկ աղյուսակում ներդրումներ չի կատարում, իսկ Required Insert Count-ը հակառակ կողմի կողմից չի կարդացվի որպես շրջապտույտի արժեք։
- Սերվերի և գործիքի միացման տեսակները մատակարարում են անձնագրի գլուխ, հոսուն անձնագրի մարմին, trailer, հոսուն պատասխան և `GOAWAY`։
- Սերվերը յուրաքանչյուր անձնագրի հոսքի համար առանձին վերլուծում է անձնագրի գլուխը, դանդաղ անձնագրի գլուխը չի զրկում հետագա ընդունված հոսքերը։
- Երբ չպարտադիր անձնագրի մարմինը կամ պատասխանի մարմինը զրկվում է, հակապետական միացմանը ուղարկվում է `STOP_SENDING`, ապազատվում է հոսքը և միացման հոսքերի կարգավորման քվոտան։
- `read_timeout` սահմանափակում է միայն միուղղանելի հոսքի ձեռքի բռնումը և անձնագրի կամ պատասխանի հոսքի մեկ հանգույցի մեկնումը, քանի որ ստեղծված կարգավորման հոսքերը և QPACK հոսքերը կարող են երկար լուռ մնալ, հետևաբար դա միացման անժամանակ անփոփոխության timeout չէ։
- `head_timeout` սահմանափակում է ամբողջական գլխի ընթերքի ընդհանուր տևողությունը, սկսած ընթերքի սկսելուց (ներառյալ առաջին բայթի սպասումը) մինչև դրվագի անհամարման ավարտը, ներառյալ QPACK զրկման սպասումը, դանդաղ կամ զրկված գլուխը չի զբաղեցնում գլխի անձը երկար ժամանակ. body-ի ընթերքը դեռ սահմանափակվում է միայն `read_timeout`-ով։
- Պատասխանի գրումը մեկ այլ բլոկի սպասելիս միաժամանակ հսկում է հակապետական `STOP_SENDING`, հոսքը զրկվելիս անմիջապես արթնացնում է արտադրողին դուրս գալու համար։
- Անձնագրի գլուխը ստուգվում է RFC 9114-ով. գլխի անունը պետք է լինի ցածրագրությամբ, դրվագի արժեքը չի կարող սկսվել SP-ով կամ HTAB-ով, կեղծ գլուխները պետք է լինեն սովորական դրվագներից առաջ, կեղծ գլուխները չեն կարող կրկնվել, արգելված են թռչող դրվագները, և ստուգվում է `content-length`։

## Օգտագործում

Ամբողջական գործող օրինակը տեսեք `examples/echo.rs`-ում. այն արթևարկում է ինքնագրված QUIC կետ, մշակում է մեկ անձնագիր և ցուցադրում պատասխանը։

Սերվերը QUIC ձեռքի բռնումից հետո՝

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

Գործիք՝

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

QUIC-ի TLS կարգավորումը պետք է ներառի `hio_h3::ALPN_H3` `alpn_protocols`-ում։

## Ինտերֆեյս

- `H3ServerConn`՝ `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`։
- `H3ClientConn`՝ `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`։
- `H3Request`՝ `peer`, `head`, `body`, `send`, `into_part`։
- `RequestBody`՝ `next_chunk`, `read_all`, `trailer_li`, `content_length`։
- `ResponseWriter`՝ `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`։
- `H3ResponseReader`՝ `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`։
- `H3Response`՝ `status`, `header_li`, `body`, `trailer_li`։
- `H3ConnCfg`՝ `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`։
- `H3Setting`՝ հակապետական `SETTINGS` ֆրեյմի կարգավորումներ։
- `QpackEncoder` և `QpackDecoder`՝ `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`։
- `DynTable`, `STATIC_TABLE` և `static_entry`՝ ատեստային աղյուսակ և RFC ստատիկ թեսիսներ։
- `HeaderField`、`RequestHead`、`ResponseHead` և `validate_field`՝ վերացոդավորված վերնագրի տեսակների և դաշտերի սինտաքսիսի ստուգում։
- `response_from_field` և `trailer_from_field`․ վերլուծում են արձագանքի գլխագրերի հատվածը և trailer հատվածը, յուրաքանչյուր դաշտի համար կատարվում է ընդամենը մեկ շարահյուսական սկանավորում, իսկ `content-length`-ը վերլուծվում է նույն սկանավորման ընթացքում։
- `Error`、`Result`、`code` և `ALPN_H3`՝ սխալների տեսակներ և պրոտոկոլի հաստատուններ։
