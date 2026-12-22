[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angļu valoda](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Vienkāršotā ķīniešu valoda](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) vispārīgie HTTP starpārpakalpojumi: uzticamu klientu IP, CORS, pieprasījuma ķermeņa lieluma ierobežojums un pieprasījuma izpildlaika žurnāls.

Starpārsteklis nolas tikai pieprasījuma virsrakstus, savienošanās galapunktu un pieprasījuma atribūtus; tas neizprot RPC kadru sadalījumu, ierīču sīkfailus un verifikācijas kodus, tāpēc parastās servera lietojumprogrammas un RPC kodols var izmantot vienu un to pašu slāni.

## Iespējas

- `RealIp` secīgi analizē klienta adresi no `CF-Connecting-IP`, `X-Real-IP` un pēdējā `X-Forwarded-For` ieraksta; atbalsta formātus `ip:port` un `[ipv6]:port`. Prokstu virsraksti tiek nolasīti tikai tad, ja uzticamība ir skaidri aktivizēta; vienas vērtības virsrakstam jāparādās tieši vienreiz un tas jāizanalizē kā vesela vērtība — atkārtošanās vai komas klātbūtne izraisa atteikumu. Pēc iepriekš minētās secības tiek analizēts tikai pirmais esošais virsraksts; ja nav neviena kandidāta vai to nav iespējams izanalizēt, tiek izmantots savienošanās galapunkts. Ja nepieciešams atsevišķi analizēt virsrakstu, izsauciet `RealIp::parse_head`.
- `set_real_ip` ieraksta jau analizēto `IpAddr` pieprasījuma atribūtā, bet `real_ip_of` / `real_ip_of_attr` to lasa un atgriež galapunktu, ja tas nav pieejams. `Ip` ietina adresi pieprasījuma vērtībā.
- `Cors` ar `204` atbildi apstrādā priekšpārbaudes `OPTIONS` pieprasījumus, kuros ir `Access-Control-Request-Method`, un paziņo atļautās metodes un pieprasījuma virsrakstus; parastie `OPTIONS` pieprasījumi tiek tālāk nodoti maršrutam; `Cors::new` pēc noklusējuma ļauj jebkuru avotu un neizmanto autentifikācijas datus, tāpēc atbildē tiek norādīts `*` un nav autentifikācijas datu lauku; autentifikācijas datus skaidri aktivizē ar `with_credential(true)`, un pēc tam vispārējā politika atgriež pieprasījuma avotu, nevis `*`. Politika, kas balstīta uz pieprasījuma avotu, vienmēr nosūta `Vary: Origin`, pat ja pieprasījumā avots nav norādīts. Atkārtoti `Origin` tiek noraidīti: tie neiesaistās priekšpārbaudē un netiek atgriezti. `CorsOrigin` atbalsta jebkuru avotu, avota atgriešanu un fiksētu sarakstu. Pēc noklusējuma pieprasījuma virsrakstos ir atļauts tikai `content-type`; citus virsrakstus skaidri pievieno ar `allow_header`.
- `BodyLimit` ar `413` atteikumu bloķē pieprasījumu, ja deklarētais garums vai jau saņemtais pieprasījuma ķermenis pārsniedz ierobežojumu.
- `TraceLog` izmanto `log`, lai mērķa `hio_srv_mw::trace` līmenī izvadītu metodi, ceļu, galīgo statusa kodu, parsekto klienta adresi un izpildlaiku, kā arī strukturētos kv parādītu atbildes baitu skaitu `byte` un nenormālu plūsmas iznākumu `outcome`. Neplūsmas buferētajām atbildēm `byte` starpārpakalpojuma atgriešanās brīdī tiek ņemts no `Response::body_len` — pirms servera iebūvētās saspiešanas un `CompressLayer::new` / `with_cfg` kodēšanas rakstīšanas posmā; ja tiek izmantots pielāgots steks `CompressLayer::with_stack` un vēlas iekļaut buferētās atbildes garumu pēc kodēšanas, `CompressLayer::with_stack` jānovieto dziļāk nekā `TraceLog`. Parastām plūsmas un aizkavētas galvenes rakstīšanas atbildēm žurnāls tiek izdots tikai pabeidzoties vai pārtraucoties plūsmai; izpildlaiks, statusa kods un `byte` tiek reģistrēti pēc saspiešanas, pamatojoties uz faktiskajiem pa līnijai uzrakstītajiem baitiem; žurnāla līmenis tiek automātiski izvēlēts atbilstoši statusa kodam un plūsmas iznākumam: `Info`, `Warn` (4xx vai `aborted`) vai `Error` (5xx vai `io_err`). Ja mērķī nav iespējots `Error`, izpildlaiks netiek mērīts.

## Izmantošana

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Avoti ar autentifikācijas datiem un verifikācijas kodu virsraksti jāatļauj skaidri
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Vēlāk reģistrētie slāņi atrodas ārējā pusē; RealIp vispirms parseko adresi, lai TraceLog varētu reģistrēt patieso klienta IP.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Šos slāņus var arī tieši pievienot `hio_srv` maršrutētājam.

`Ip` tiek integrēts RPC kodolā, izmantojot ekstraktoru:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Saskarnes

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; īsteno `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tipizētas ierakstīšanas un lasīšanas funkcijas; atribūta atslēga ir iekšējs konstants, un tajā var glabāt tikai `IpAddr`.
- `Ip`: `get`, kā arī publiskais adreses lauks; īsteno `hix::Extract`, un biznesa funkcijas to saņem kā `Ext<Ip>`.
- `Cors` un `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
