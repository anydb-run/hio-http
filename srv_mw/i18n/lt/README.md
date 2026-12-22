[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglų](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Paprastinta kinų](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Bendrieji [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) HTTP tarpiniai sluoksniai: patikimi kliento IP adresai, CORS, užklausos kūno dydžio apribojimai ir užklausos trukmės žurnalas.

Tarpinis modulis skaito tik užklausos antraštes, ryšio galinę pusę ir užklausos atributus; jis neatpažįsta RPC kadravimo, įrenginių slapukų ir patvirtinimo kodų, todėl paprastos serverio programos ir RPC branduolys gali naudoti tą pačią sluoksnių grandinę.

## Savybės

- `RealIp` nuosekliai analizuoja kliento adresą iš `CF-Connecting-IP`, `X-Real-IP` ir paskutinės `X-Forwarded-For` reikšmės; palaiko formatus `ip:port` ir `[ipv6]:port`. Proksinės antraštės skaitomos tik aiškiai įjungus patikimumą; vienos reikšmės antraštė turi pasirodyti tiksliai vieną kartą ir būti visiškai analizuojama – pasikartojimas ar kableliai atmetami. Pirmoji iš pirmiau nurodytų, egzistuojančių antraštų naudojama analizei; jei kandidatės nėra arba jos negalima išanalizuoti, grįžtama prie ryšio galinės pusės. Kai antraštę reikia analizuoti atskirai, kviečiama `RealIp::parse_head`.
- `set_real_ip` įrašo jau išanalizuotą `IpAddr` į užklausos atributus, o `real_ip_of` / `real_ip_of_attr` juos nuskaito ir, jei reikia, grįžta prie ryšio galinės pusės. `Ip` supakuoja adresą į užklausos reikšmę.
- `Cors` į `OPTIONS` išankstinės patikros užklausas, turinčias `Access-Control-Request-Method`, atsako kodu `204` ir paskelbia leidžiamus metodus bei užklausos antraštes; paprastos `OPTIONS` užklausos, kaip įprasta, perduodamos maršrutizatoriui. `Cors::new` pagal nutylėjimą leidžia bet kurį šaltinį ir nenaudoja kredencialų, todėl atsakyme nurodomas `*` ir nėra kredencialų laukų. Kredencialai aiškiai įjungiami naudojant `with_credential(true)`; nuo to momento universalioji strategija atkartos užklausos šaltinį, o ne `*`. Strategijos, grindžiamos užklausos šaltiniu, visada siunčia `Vary: Origin`, net jei užklausa šaltinio nenurodo. Pasikartojantys `Origin` yra atmetami: jie nedalyvauja nei išankstinėje patikroje, nei atkartojami. `CorsOrigin` palaiko bet kurį šaltinį, šaltinio atkartojimą ir fiksuotą sąrašą. Pagal nutylėjimą leidžiamos tik `content-type` antraštės; kitos antraštės aiškiai pridedamos naudojant `allow_header`.
- `BodyLimit` atmeta užklausą kodu `413`, jei deklaruotas dydis arba jau guto užklausos kūno dydis viršija ribą.
- `TraceLog` per `log` `hio_srv_mw::trace` taikinyje išveda metodą, kelią, galutinį būsenos kodą, išskirtą kliento adresą ir trukmę, o struktūrizuotais kv raktų poromis prideda atsako baitų skaičių `byte` bei nenormalios srauto baigties reikšmę `outcome`. Kai atsakas nėra srautinis, o buferiuojamas, `byte` tarpinio sluoksnio grąžinus imamas iš `Response::body_len`, dar prieš serverio integruotą suspaudimą ir `CompressLayer::new` / `with_cfg` kodavimą rašymo etape. Jei naudojamas pasirinktinis `CompressLayer::with_stack` krūva ir norima įtraukti buferiuojamo atsako ilgį po kodavimo, `CompressLayer::with_stack` reikia įdėti į vidinį `TraceLog` sluoksnį. Įprastų srautinių atsakų ir atsakų su atidėliotomis antraštėmis atveju žurnalas išrašomas baigiantis srautui arba jį nutraukus; trukmė, būsenos kodas ir `byte` registruojami pagal faktiškai suspaustais ir išsiųstais baitais. Žurnalo lygis automatiškai pasirenkamas pagal būsenos kodą ir srauto baigtį: `Info`, `Warn` (4xx arba `aborted`) arba `Error` (5xx arba `io_err`); jei taikinyje neįjungtas `Error`, trukmė nematuojama.

## Naudojimas

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Kredencialus turinčius šaltinius ir patvirtinimo kodų antraštes reikia aiškiai leisti
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Vėliau registruojami sluoksniai yra išoriniame sluoksnyje; RealIp pirmiausia išskiria adresą, kad TraceLog galėtų užregistruoti tikrąjį kliento IP
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Šiuos sluoksnius taip pat galima tiesiogiai prijungti prie `hio_srv` maršrutizatoriaus.

`Ip` integruojamas į RPC branduolį naudojant ištraukiklį:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Sąsajos

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; įgyvendina `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tipizuotos įrašymo ir skaitymo funkcijos; atributo raktas yra vidinė konstanta, o į jį galima įrašyti tik `IpAddr`.
- `Ip`: `get` bei viešai prieinami adreso laukai; implementuoja `hix::Extract`, todėl verslo funkcijos jį priima kaip `Ext<Ip>`.
- `Cors` ir `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
