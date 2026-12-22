[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Kiingereza](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Kichina cha Kisasa](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware ya jumla ya HTTP ya [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP za wateja wanotemkezwa, CORS, mipaka ya ukubwa wa mwili wa ombi, na kumbukumbu za muda wa ombi.

Middleware husoma vichwa vya ombi, mbele ya muunganisho na sifa za ombi pekee; haielewi utenganishaji wa RPC, Cookie za kifaa wala misimbo ya uthibitisho, hivyo programu za kawaida za seva na kiini cha RPC zinaweza kushiriki seti moja ya safu.

## Sifa

- `RealIp` huchanganua anwani ya mteja kwa mpangilio kutoka `CF-Connecting-IP`, `X-Real-IP` na sehemu ya mwisho ya `X-Forwarded-For`; inaruhusu `ip:port` na `[ipv6]:port`. Vichwa vya proksi hujifunuliwa tu uaminifu umewashwa wazi; kichwa cha thamani moja lazima jitoke mara moja hasa na kichanganuliwe kama thamani nzima, ukurupuka au kuwa na alama ya mwingiliano hukataliwa. Kichwa cha kwanza kilichopo katika mpangilio huo ndicho pekee kinachopata haki ya kuchanganuliwa; ikiwa hakuna kichwa kinachodhibikika au hakiwezi kuchanganuliwa, inarudi kwenye mbele ya muunganisho. Ikiwa unahitaji kuchanganua kichwa kando, ita `RealIp::parse_head`.
- `set_real_ip` huandika `IpAddr` iliyochanganuliwa katika sifa za ombi; `real_ip_of` / `real_ip_of_attr` husoma na kurudi kwenye mbele ya muunganisho ikiwa haijapatikana. `Ip` hufunga anwani kuwa thamani ya ombi.
- `Cors` hujibu `OPTIONS` ya awali yenye `Access-Control-Request-Method` kwa `204` na kutangaza mbinu pamoja na vichwa vya ombi vinavyoruhusiwa; `OPTIONS` za kawaida huanza kufika kwenye njia kwa kawaida. `Cors::new` huruhusu chanzo chochote bila taarifa za ukaribu kwa chaguo-msingi, hivyo jibu huwa na `*` na haina uga wa taarifa za ukaribu; taarifa za ukaribu huwashwa wazi kwa `with_credential(true)`, na baada ya hapo sera ya alama ya jumla hurejesha chanzo cha ombi badala ya `*`. Sera zinazotegemea chanzo cha ombi zinapeleka `Vary: Origin` daima hata ikiwa ombi halina chanzo. `Origin` zinazorudiwa hukataliwa: hazishiriki katika uchunguzi wa awali wala hazirejeshwi. `CorsOrigin` inaruhusu chanzo chochote, kurejesha chanzo na orodha thabiti. Kwa chaguo-msingi, vichwa vya ombi vinavyoruhusiwa ni `content-type` pekee; vichwa vingine huzidishwa wazi kwa `allow_header`.
- `BodyLimit` hukataa kwa `413` ikiwa urefu uliotangazwa au mwili wa ombi uliokusanywa unazidi kikomo.
- `TraceLog` hutumia `log` kutoa kwenye lengo la `hio_srv_mw::trace` mbinu, njia, msimbo wa mwisho wa hali, anwani ya mteja iliyochanganuliwa na muda uliotumika, hikiiongeza kwa muundo wa kv idadi ya baiti za jibu `byte` na matokeo yasiyo ya kawaida ya mtiririko `outcome`. Kwa majibu yasiyo ya mtiririko yaliyohifadhiwa, `byte` huchukuliwa `Response::body_len` wakati middleware inaporudisha, kabla ya ukandamizaji uliojengwa ndani ya seva na ukandamizaji wa `CompressLayer::new` / `with_cfg` katika hatua ya uandikaji; ikiwa unatumia safu iliyobinafsishwa `CompressLayer::with_stack` na unataka kuhesabu urefu wa jibu lililohifadhiwa baada ya ukandamizaji, weka `CompressLayer::with_stack` ndani ya `TraceLog`. Kwa majibu ya mtiririko wa kawaida na yale yenye vichwa vinavyoandikwa baadaye, kumbukumbu hutolewa baada ya mtiririko kukamilika au kukatizwa; muda uliotumika, msimbo wa hali na `byte` vinarekodiwa kulingana na baiti halisi zilizowekwa mtandaoni baada ya ukandamizaji; kiwango cha kumbukumbu huchaguliwa kiotomatiki kama `Info`, `Warn` (4xx au `aborted`) au `Error` (5xx au `io_err`) kulingana na msimbo wa hali na matokeo ya mtiririko; ikiwa lengo halijawashwa kwa `Error`, muda uliotumika haupimwi.

## Matumizi

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // vichwa vya taarifa za ukaribu na misimbo ya uthibitisho vinahitaji kuruhusiwa wazi
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Safu zilizosajiliwa baadaye huwekwa nje; RealIp huchanganua anwani kwanza, ndipo TraceLog inaweza kurekodi IP halisi ya mteja
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Safu hizi pia zinaweza kuunganishwa moja kwa moja kwenye router ya `hio_srv`.

`Ip` huingia kwenye kiini cha RPC kupitia kivunja:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interface

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, na inatekeleza `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: vitendaji vya kuandika na kusoma vinavyoainishwa kwa aina; ufunguo wa sifa ni kizima cha ndani na unahifadhi `IpAddr` pekee.
- `Ip`: `get`, pamoja na uga wa anwani uliowekwa wazi; hutekeleza `hix::Extract`, na fanksheni za huduma huzipokea kwa kutumia `Ext<Ip>`.
- `Cors` na `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
