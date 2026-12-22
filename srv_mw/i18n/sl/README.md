[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angleščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Poenostavljena kitajščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Splošni HTTP vmesnik za [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): zaupanja vreden IP odjemalca, CORS, omejitev velikosti telesa zahtevka in beleženje časa odzivnosti zahtevkov.

Vmesnik bere samo glave zahtevka, naslov povezave nasprotnega konca in lastnosti zahtevka; ne prepozna razčlenjevanja RPC, piškotkov naprav ali verifikacijskih kod, zato lahko običajne strežniške aplikacije in jedro RPC skupno uporabljata isti nabor plasti.

## Značilnosti

- `RealIp` po vrsti analizira naslov odjemalca iz `CF-Connecting-IP`, `X-Real-IP` in zadnjega elementa `X-Forwarded-For`; podpira obliki `ip:port` in `[ipv6]:port`. Glave posrednika bere le, če je zaupanje izrecno omogočeno; enovrednostna glava se mora pojaviti natanko enkrat in jo je treba analizirati kot celotno vrednost, sicer se zavrne, če se ponovi ali vsebuje vejico. Prva glava po navedenem vrstnem redu, ki obstaja, prevzame analizo; če nobena kandidatna glava ni na voljo ali je ni mogoče analizirati, se uporabi naslov povezave nasprotnega konca. Če je glavo treba analizirati ločeno, pokličite `RealIp::parse_head`.
- `set_real_ip` shrani analizirani `IpAddr` v lastnosti zahtevka, `real_ip_of` / `real_ip_of_attr` pa ga prebereta in se v primeru neuspeha vrnejo k naslovu nasprotnega konca. `Ip` naslov ovije v vrednost zahtevka.
- `Cors` za predhodne `OPTIONS` zahtevke, ki vsebujejo `Access-Control-Request-Method`, odgovori s `204` in objavi dovoljene metode ter glave zahtevka; običajni `OPTIONS` se kot navadno predajo usmerjevalniku. `Cors::new` privzeto dovoljuje vse vire in ne pošilja poverilnic, zato odgovor vsebuje `*` in nima polj za poverilnice. Poverilnice se izrecno omogočijo z `with_credential(true)`; nato strategija z nadomestnim znakom namesto `*` odraža vir zahtevka. Strategije, ki temeljijo na viru zahtevka, vedno pošiljajo `Vary: Origin`, tudi če zahtevek vira nima. Ponavljajoči se `Origin` se zavrne: ne sodeluje v predhodni preveritvi niti se ne odraža. `CorsOrigin` podpira poljubne vire, odražanje vira in fiksne sezname. Privzeto so dovoljene samo glave `content-type`; druge glave je treba izrecno dodati z `allow_header`.
- `BodyLimit` zahtevek zavrne s `413`, če navedena dolžina ali že sprejeto zahtevkovno telo preseže omejitev.
- `TraceLog` prek modula `log` na tarči `hio_srv_mw::trace` izpiše metodo, pot, končno kodo stanja, razčlenjen naslov odjemalca in porabljeni čas, struktuiranim parom ključ–vrednost pa doda še število bajtov odziva `byte` ter razlog za nenormalno prekinitev pretoka `outcome`. Pri nepretokovnih medpomnjenih odzivih se `byte` ob vrnitvi vmesnika nastavi na `Response::body_len`, kar je prej od kodiranja, ki ga med fazo pisanja izvedeta vgrajena stiskalnica strežnika ter `CompressLayer::new` / `with_cfg`; če se uporablja prilagojena veriga `CompressLayer::with_stack` in je treba upoštevati dolžino medpomnjenega odziva po stiskanju, je treba `CompressLayer::with_stack` umestiti v notranjost `TraceLog`. Pri običajnih pretokovnih odzivih in odzivih z odloženim izpisom glave se dnevniški zapis odda šele po koncu ali prekinitvi pretoka; porabljeni čas, koda stanja in `byte` se zabeležijo glede na dejansko število bajtov, izpisanih po stiskanju; raven dnevnika se glede na kodo stanja in prekinitev pretoka samodejno nastavi na `Info`, `Warn` (4xx ali `aborted`) ali `Error` (5xx ali `io_err`), tarča pa ob neomogočeni ravni `Error` porabljenega časa ne meri.

## Uporaba

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Vire s poverilnicami in glave verifikacijskih kod je treba izrecno dovoliti
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Plast, registrirana pozneje, se nahaja zunaj; RealIp najprej razčleni naslov, da lahko TraceLog zabeleži pravi IP odjemalca
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Te plasti je mogoče neposredno priklopiti tudi na usmerjevalnik `hio_srv`.

`Ip` se prek izvlečevalnika poveže z jedrom RPC:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Vmesniki

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementira `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funkcije za tipizirano zapisovanje in branje; ključ lastnosti je notranja konstanta, vanjo pa je mogoče shraniti samo `IpAddr`.
- `Ip`: `get` ter javno dostopno polje naslova; implementira `hix::Extract`, poslovne funkcije pa prejmejo `Ext<Ip>`.
- `Cors` in `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
