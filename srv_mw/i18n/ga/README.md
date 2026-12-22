[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Béarla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Cínise Shimplí](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Meánbhogearra ginearálta HTTP do [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP an chliaint iontaofa, CORS, teorainn mhéid choirp iarratais agus logáil ama iarratais。

Ní lúnn an meánchearnál ach ceannta iarrata, túsáin an naisc agus airíonna iarrata; ní aithníonn sé fhrámiú RPC, biaicíní gléas ná códanna dearbhaithe, mar sin is féidir le feidhmeacha féadán ginearálta agus croí RPC na céanna sraitheanna a roinnt.

## Gnéithe

- Parsaíonn `RealIp` seansuíomh an ghléasóra, in ord, ó `CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For` (an t-earaíon), agus tacaíonn sé le `ip:port` agus `[ipv6]:port`. Ní lúntar ceannta an chomhlacht ach nuair a bhíonn inbhraiteacht curtha i bhfeidhm go sonraitheach; ní mór ceann luach-amháin a bheith i láthair go díreach uair amháin agus an luach iomlán a pharsáil, agus díbhraítear é má dhúblaítear nó má tá comairne ann. Parsaíonn an chéad cheann a bhíonn i láthair de réir an ord thuas go neamhspleách, agus má níl ceann i gcúis ná má shéanmhaireann sé, titeann sé ar an túsáil an naisc. Nuair a theastaíonn ceann a pharsáil go neamhspleách, glaoch ar `RealIp::parse_head`.
- Scríobhann `set_real_ip` `IpAddr` parsaite chun airíonna an iarrata, agus léann `real_ip_of` / `real_ip_of_attr` agus titeann ar an túsáil. Fascann `Ip` an seansuíomh ina luach iarrata.
- A fhreagraíonn `Cors` le `204` ar `OPTIONS` réamhcheiste a bhaineann le `Access-Control-Request-Method` agus osclaíonn sé na modhanna agus na ceannta ceadaithe; téann `OPTIONS` ginearálta isteach sa rúta de ghaith. De ghnáth, cheadaíonn `Cors::new` aon fhoinse gan creidmheas, mar sin iolraíonn an freagra `*` gan réimse creidmheas; cuireann `with_credential(true)` creidmheas i bhfeidhm go sonraitheach, agus ó shin iolraíonn an polasaic na hfhoinsí iarrata seachas `*`. I gcás polasaic a bhíonn ag brath ar fhoinse an iarrata, sheolann sí `Vary: Origin` i gcónaí fiú má níl foinse ag an n-iarrat. Díbhraítear `Origin` dhúbailte: ní ghlacann sé le réamhcheist ná ní iolraíonn sé. Tacaíonn `CorsOrigin` le aon fhoinse, iolrú foinsí agus liosta seasta. De ghnáth, cheadaíonn an ceann iarrata `content-type` amháin, agus cuitear ceannta eile go sonraitheach trí `allow_header`.
- Díbhraíonn `BodyLimit` le `413` nuair a sháraíonn fad léirithe nó an coirp iarrata fágtach an teorainn.
- `TraceLog` scriobhann modh, bealach, cód stádais deiridh, seoladh an chliaint a tionscnaíodh agus an t-am a thóg sé ar sprioc `hio_srv_mw::trace` trí `log`, le méid baitheanna an fhreagartha `byte` agus deireadh neamhghnácha an tsrutha `outcome` mar kv struchtúrtha。I gcás freagraí i mbuffar gan sruthú, tugtar `byte` de réir `Response::body_len` nuair a thugann an meánbhogearra ar ais, roimh chomhbhrú ionsuite an fhreastalaí agus códú `CompressLayer::new` / `with_cfg` sa chéim scríbhneoireachta；má úsáidtear slat saincheaptha `CompressLayer::with_stack` agus más mian fad an fhreagra i mbuffar tar éis códaithe a chur san áireamh, ba chóir `CompressLayer::with_stack` a chur sa tslat istigh de `TraceLog`。I gcás freagraí sruthaithe gnátha agus freagraí le ceannteideal á gscríobh go moill, déantar an logáil a chur siar go dtí deireadh nó stop an tsrutha；taifeadtar an t-am, an cód stádais agus `byte` go léir de réir na mbaitheanna iarbhír a scríobhadh ar líne tar éis comhbhrú；roghnaítear leibhéal an logáil go huathoibríoch de réir an chód stádais agus deireadh an tsrutha：`Info`, `Warn`（4xx nó `aborted`）nó `Error`（5xx nó `io_err`）；mura bhfuil `Error` casta don sprioc, ní thomhaistear an t-am。

## Úsáid

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Tá gá le foinsí le creidmheas agus ceannta cód dearbhaithe a chheadú go sonraitheach
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Tá na sraitheanna a chláraítear níos déanaí sa tslat amuigh；déanann RealIp an seoladh a tionscnú ar dtús ionas gur féidir le TraceLog IP fíor an chliaint a thaifeadadh
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Is féidir na sraitheanna seo a chur go díreach ar rúthaí `hio_srv`.

Téann `Ip` isteach sa chroí RPC trí thógadóra:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Idirlíne

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, cuimsíonn `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: feidhmeanna scríofa agus léamha cáithéadaithe; is tairisigh inmheánacha iad na heochracha airí, ní féidir ach `IpAddr` a chur isteach.
- `Ip`：`get`, chomh maith leis na réimsí seolta poiblí；feidhmíonn `hix::Extract`, agus ghlacann feidhmeanna gnó leis mar `Ext<Ip>`。
- `Cors` agus `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
