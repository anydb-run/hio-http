[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![енглески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![поједностављени кинески](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) — општи HTTP посредници: веродостојна IP адреса клијента, CORS, ограничење величине тела захтева и бележење трајања захтева.

Посредник само чита заглавља захтева, крајњу тачку везе и атрибуте захтева; не препознаје RPC фрагментацију, уређајске колачиће ни кодове потврде, па обичне серверске апликације и RPC језгро могу заједно да користе исти сет слојева.

## Карактеристике

- `RealIp` редом из `CF-Connecting-IP`, `X-Real-IP` и последњег елемента `X-Forwarded-For` издваја адресу клијента, уз подршку формата `ip:port` и `[ipv6]:port`. Заглавља проксира се читају само када је поверење изричито омогућено; једнозначно заглавље мора се појавити тачно једном и бити потпуно парсирано, док се дуплирати или заглавља са зарезима одбацују. Прво постојеће заглавље из наведеног реда парсира се искључиво; ако ниједно није доступно или није могуће парсирати, враћа се крајња тачка везе. Када је потребно појединачно парсирање заглавља, позвати `RealIp::parse_head`.
- `set_real_ip` уписује већ парсирану `IpAddr` у атрибуте захтева, док `real_ip_of` / `real_ip_of_attr` читају вредност и враћају крајњу тачку везе ако она није доступна. `Ip` обавијава адресу у вредност захтева.
- `Cors` на `204` одговара на претходне `OPTIONS` захтеве који садрже `Access-Control-Request-Method` и објављује дозвољене методе и заглавља захтева, док обични `OPTIONS` захтеви нормално пролазе до рутирања; `Cors::new` подразумевано дозвољава све изворе и не шаље акредитиве, па одговор садржи `*` и нема поља за акредитиве. Акредитиви се изричито омогућавају помоћу `with_credential(true)`, након чега политика са дивљим знаком враћа извор захтева уместо `*`. Политике које зависе од извора захтева увек шаљу `Vary: Origin`, чак и када захтев нема извор. Дуплирани `Origin` одбацују се: не учествују у претходној провери нити се враћају у одговор. `CorsOrigin` подржава произвољне изворе, враћање извора и фиксне листе. Подразумева се да су дозвољено само заглавље `content-type`; остала заглавља морају се изричито додати помоћу `allow_header`.
- `BodyLimit` одбацује захтев са кодом `413` када наведена дужина или већ примљено тело захтева пређе ограничење.
- `TraceLog` путем `log` на циљу `hio_srv_mw::trace` исписује метод, путању, коначни код стања, обрадјену адресу клијента и трајање, а као структурисане кључ–вредност парове додаје број бајтова одговора `byte` и исход нетипичног тока `outcome`. Код нестримованих баферисаних одговора, `byte` се узима из `Response::body_len` при повратку посредника, односно пре уграђене компресије сервера и кодирања које обављају `CompressLayer::new` / `with_cfg` у фази исписивања; ако се користи прилагођена ставка `CompressLayer::with_stack` и жели се урачунати дужина баферисаног одговора након кодирања, `CompressLayer::with_stack` треба поставити унутрашње у односу на `TraceLog`. Код обичних стримованих и одговора са одложеном исписом заглавља, логови се шаљу тек по завршетку или прекиду тока; трајање, код стања и `byte` се бележе према стварном броју бајтова исписаних на мрежи након компресије; ниво лога аутоматски се одређује на основу кода стања и исхода тока: `Info`, `Warn` (4xx или `aborted`) или `Error` (5xx или `io_err`); ако на циљу није укључен `Error`, трајање се не мери.

## Коришћење

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Изворе са акредитивима и заглавља кодова потврде треба изричито омогућити
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Касније регистровани слојеви налазе се споља; RealIp прво обрађује адресу да би TraceLog могао да бележи стварну IP адресу клијента
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Ови слојеви могу се директно прикључити и на рутирач `hio_srv`.

`Ip` се преко екстрактора прикључује на RPC језгро:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Интерфејси

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; реализује `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: функције за типизовано уписивање и читање; кључ атрибута је интерна константа и може да садржи само `IpAddr`.
- `Ip`: `get`, као и јавна поља адресе; реализује `hix::Extract`, тако да пословне функције примају аргумент преко `Ext<Ip>`.
- `Cors` и `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
