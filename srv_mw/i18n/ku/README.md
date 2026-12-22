[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Îngilîzî](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Çînîya sade](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Mîdyenwerê HTTP-a giştî yê [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP-ya xerîdarê pêbawer, CORS, sînordarkirina mezinahiya laşê daxwazê û tomarkirina dema daxwazê.

Middleware tenê sernavên daxwazê, aliyê din ê girêdanê û taybetmendiyên daxwazê dixwîne; ew çarçovekirina RPC, Cookie-ya amûrê û kodên piştrastkirinê nas nake, ji ber vê yekê sepanên asayî yên aliyê serverê û navoka RPC dikarin heman qatê bi hev re bişopînin.

## Taybetmendî

- `RealIp` bi rêzê ji hêmanê dawî yê `CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For` navnîşana xerîdar analîz dike, piştgirî dide `ip:port` û `[ipv6]:port`. Tenê dema pêbawerî bi awayekî eşkere were çalakkirin sernavên proksî tên xwendin; sernavek bi nirxekî yekane divê tam carekê derkeve û bi tevahî were analîzkirin, heke dubare be an komadayî be tê redkirin. Li gorî rêza jorîn tenê sernava yekem a heye tê analîzkirin; heke tu sernava namzed tune be an jî neyê analîzkirin, vegere aliyê din ê girêdanê. Dema pêdivî bi analîzkirina sernavekê bi awayekî cuda hebe, `RealIp::parse_head` bi kar bînin.
- `set_real_ip` `IpAddr`-a analîzkirî dinivîse nav taybetmendiyên daxwazê; `real_ip_of` / `real_ip_of_attr` wê dixwînin û heke tune be vegere aliyê din. `Ip` navnîşanê dike nirxekî daxwazê.
- `Cors` ji bo daxwazên pêşkontrolê yên `OPTIONS` ku `Access-Control-Request-Method` dihewînin bi `204` bersiv dide û rêbaz û sernavên destûrdayî eşkere dike; daxwazên asayî yên `OPTIONS` wekî normal diçin rêçê. `Cors::new` bi xwerûyî destûrê dide her çavkaniyê û bê kredîyalan e, ji ber vê yekê bersiv `*` dihewîne û qada krediyalanan tune ye; kredîyalan bi `with_credential(true)` bi awayekî eşkere tên çalakkirin, piştî wê siyaseta herî berfireh çavkaniya daxwazê nîşan dide, ne `*`. Siyaseta ku bi çavkaniya daxwazê ve girêdayî ye, heta dema daxwaz bê çavkanî be jî her tim `Vary: Origin` dişîne. `Origin`-a dubare tê redkirin: ne beşdarî pêşkontrolê dibe û ne jî tê nîşandan. `CorsOrigin` piştgirî dide çavkaniya herî berfireh, nîşandana çavkaniyê û lîsteya sabît. Bi xwerûyî tenê `content-type` di nav sernavên daxwazê de destûrdayî ye; sernavên din bi `allow_header` bi awayekî eşkere tên zêdekirin.
- `BodyLimit` dema dirêjahiya ragihandî an laşê daxwazê yê hatî wergirtin ji sînorê derbas bibe, bi `413` red dike.
- `TraceLog` bi rêya `log` li ser armancê `hio_srv_mw::trace` rêbaz, rê, koda rewşa dawî, navnîşana xerîdar a analîzkirî û dema pêkanînê derdixe, û bi awayekî avahîdar bi kv hejmara baytan a bersivê `byte` û encama neasayî ya herikînê `outcome` zêde dike. Ji bo bersivên neherikînî yên bi buffer, `byte` dema ku mîdyenwer vedigere, `Response::body_len` digire, ev berî kompresyona hundurîn a serverê û şîfrekirina `CompressLayer::new` / `with_cfg` di qonaxa nivîsandinê de ye; heke `CompressLayer::with_stack` ya xwerû were bikaranîn û tu dixwazî mezinahiya piştî şîfrekirina bersiva bufferkirî jî bihesibînî, divê `CompressLayer::with_stack` di nav `TraceLog` de were danîn. Ji bo herikînên asayî û bersivên ku sernavên wan bi derengî tên nivîsandin, tomarkirin heta dawî an jî rawestandina herikînê paş de tê dayîn; dema pêkanînê, koda rewşê û `byte` hemû li gorî hejmara rastîn a baytan a piştî kompresyonê ya li ser xetê hatine nivîsandin tên tomarkirin. Asta tomarkirinê li gorî koda rewşê û encama herikînê bi xweber wekî `Info`, `Warn` (4xx an `aborted`) an `Error` (5xx an `io_err`) tê hilbijartin; heke li armancê `Error` nehatibe çalak kirin, dema pêkanînê nayê pîvandin.

## Bikaranîn

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Çavkaniyên bi krediyalan û sernavên kodê piştrastkirinê divê bi awayekî eşkere bên derbaskirin
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Qatên ku paşê tên qeydkirin li aliyê derve ne; RealIp pêşî navnîşanê analîz dike, da ku TraceLog bikaribe IP-ya rastîn a xerîdar tomar bike
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Ev qat dikarin rasterast li ser routerê `hio_srv` jî bên danîn.

`Ip` bi rêya derxînerê tê girêdan nav navoka RPC:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Navgîn

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` pêk tîne.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: fonksiyonên nivîsandina xwedî-tîp û xwendinê; mifteya taybetmendiyê konstanteke hundirîn e û tenê `IpAddr` dikare tê de were hilanîn.
- `Ip`: `get`, û qada navnîşanê ya giştî; `hix::Extract` pêk tîne, fonksiyonên karûbarî bi `Ext<Ip>` wê werdigirin.
- `Cors` û `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
