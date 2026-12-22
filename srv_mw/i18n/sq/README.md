[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglisht](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Kinezisht e thjeshtuar](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware i përgjithshëm HTTP i [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP-ja e besueshme e klientit, CORS, kufizimi i madhësisë së trupit të kërkesës dhe regjistrimi i kohëzgjatjes së kërkesës.

Middleware-i lexon vetëm kryesat e kërkesës, skajin e kundërt të lidhjes dhe atributet e kërkesës; ai nuk i njeh fragmentet e RPC-së, Cookie-t e pajisjes dhe kodet e verifikimit, prandaj aplikacionet e zakonshme të serverit dhe bërthama e RPC-së mund të përdorin të njëjtën shtresë.

## Karakteristikat

- `RealIp` i analizon radhazi `CF-Connecting-IP`, `X-Real-IP` dhe elementin e fundit të `X-Forwarded-For` për të përcaktuar adresën e klientit; mbështet `ip:port` dhe `[ipv6]:port`. Kryesat e proksisë lexohen vetëm kur besueshmëria aktivizohet shprehimisht; një kryes me një vlerë duhet të shfaqet saktësisht një herë dhe të analizohet si vlerë e plotë, ndërsa vlerat e përsëritura ose ato që përmbajnë presje refuzohen. Kryesa e parë që ekziston sipas rendit të mësipërm e merr analizimin në mënyrë ekskluzive; nëse nuk ka kryesa kandidate ose ajo nuk mund të analizohet, rikthehet te skaji i kundërt i lidhjes. Kur nevojitet analiza e veçantë e një kryese, thirret `RealIp::parse_head`.
- `set_real_ip` e shkruan `IpAddr`-in e analizuar në atributet e kërkesës, ndërsa `real_ip_of` / `real_ip_of_attr` e lexojnë atë dhe, në mungesë, përdorin skajin e kundërt. `Ip` e mbështjell adresën si vlerë të kërkesës.
- `Cors` përgjigjet me `204` për kërkesat paraprake `OPTIONS` që përmbajnë `Access-Control-Request-Method` dhe shpall metodat dhe kryesat e lejuara; kërkesat e zakonshme `OPTIONS` vazhdojnë normalisht drejt rrugëtimit. `Cors::new` lejon në mënyrë të parazgjedhur çdo burim pa kredenciale, prandaj përgjigjja përmban `*` dhe nuk ka fusha kredenciale; kredencialet aktivizohen shprehimisht me `with_credential(true)`, pas së cilës politika e shenjës së zëvendësimit e përcjell burimin e kërkesës në vend të `*`. Politikat që mbështeten te burimi i kërkesës e dërgojnë gjithmonë `Vary: Origin` edhe kur kërkesa nuk përmban burim. `Origin`-et e përsëritura refuzohen: as nuk marrin pjesë në kërkesën paraprake, as nuk përcillen. `CorsOrigin` mbështet çdo burim, përcjelljen e burimit dhe lista të fiksuara. Kryesat e lejuara në mënyrë të parazgjedhur janë vetëm `content-type`; kryesat e tjera shtohen shprehimisht me `allow_header`.
- `BodyLimit` refuzon kërkesën me `413` kur gjatësia e deklaruar ose trupi i pranuar i kërkesës e kalojnë kufirin.
- `TraceLog` përmes `log` nxjerr në objektin `hio_srv_mw::trace` metodën, rrugën, kodin përfundimtar të statusit, adresën e analizuar të klientit dhe kohëzgjatjen, dhe bashkëngjit në format kv të strukturuar numrin e byte-ve të përgjigjes `byte` si dhe përfundimin jostandard të rrjedhës `outcome`. Për përgjigjet e bufferizuara jo në rrjedhë, `byte` merr vlerën `Response::body_len` kur middleware-i kthehet, pra para kompresimit të integruar të serverit dhe para kodimit të `CompressLayer::new` / `with_cfg` gjatë fazës së shkruarjes; nëse përdoret një stivë e personalizuar `CompressLayer::with_stack` dhe dëshirohet të përfshihet gjatësia pas kodimit i përgjigjes së bufferizuar, `CompressLayer::with_stack` duhet të vendoset brenda `TraceLog`. Për përgjigjet e zakonshme me rrjedhë dhe ato me shkruarje të vonuar të kokës, regjistrimi shtyhet deri pas përfundimit ose ndërprerjes së rrjedhës; kohëzgjatja, kodi i statusit dhe `byte` shënohen sipas byte-ve reale të shkruara në linjë pas kompresimit; niveli i regjistrimit përcaktohet automatikisht sipas kodit të statusit dhe përfundimit të rrjedhës: `Info`, `Warn` (4xx ose `aborted`) ose `Error` (5xx ose `io_err`); kur në objektin nuk është aktivizuar `Error`, kohëzgjatja nuk matet.

## Përdorimi

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Burimet me kredenciale dhe kryesat e kodeve të verifikimit duhen të lejohen shprehimisht
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Shtresat e regjistruara më vonë vendosen në shtresën e jashtme; RealIp i analizon fillimisht adresat, që TraceLog të mund të regjistrojë IP-në e vërtetë të klientit
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Këto shtresa mund të lidhen gjithashtu drejtpërdrejt me rrugëzuesin e `hio_srv`.

`Ip` integrohet në bërthamën e RPC-së përmes nxjerrësit:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaçet

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementon `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funksione për shkrim dhe lexim të tipizuar; çelësi i atributit është një konstante e brendshme dhe mund të ruajë vetëm `IpAddr`.
- `Ip`: `get`, si dhe fusha publike e adresës; implementon `hix::Extract`, ndërsa funksionet e biznesit e marrin nëpërmjet `Ext<Ip>`.
- `Cors` dhe `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
