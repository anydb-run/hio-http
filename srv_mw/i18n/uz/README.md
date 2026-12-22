[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglizcha](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Soddalashtirilgan xitoycha](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) ning umumiy HTTP middleware'i: ishonchli mijoz IP, CORS, so'rov tanasi hajmi cheklovi va so'rov bajarilish vaqti jurnali.

Middleware faqat soʻrov boshqalari, ulanishdagi qarshi tomon va soʻrov xususiyatlarini oʻqiydi; RPC fragmentlarini, qurilma Cookieʻlarini hamda tasdiqlash kodlarini taniymaydi, shu sababli oddiy server ilovalari va RPC yadrosi bir xil qatlam toʻplamidan foydalanishi mumkin.

## Xususiyatlar

- `RealIp` mijoz manzilini navbatma-navbat `CF-Connecting-IP`, `X-Real-IP` va `X-Forwarded-For` boshqalarining soʻnggi elementidan ajratib oladi; `ip:port` hamda `[ipv6]:port` formatlarini qoʻllab-quvvatlaydi. Proksi boshqalari faqat ishonch aniq yoqilganda oʻqiladi; yagona qiymatli boshqa aniq bir marta uchramali va butun qiymat sifatida ajratilishi kerak, takrorlanishi yoki vergul oʻz ichiga olishi esa rad etiladi. Yuqoridagi tartibda mavjud boʻlgan birinchi boshqa ajratishda yagona asos boʻladi; agar mos boshqa boʻlmasa yoki uni ajratib boʻlmasa, ulanishdagi qarshi tomon manziliga oʻtiladi. Boshqani alohida ajratish kerak boʻlsa, `RealIp::parse_head` chaqiriladi.
- `set_real_ip` ajratilgan `IpAddr` ni soʻrov xususiyatlariga yozadi, `real_ip_of` / `real_ip_of_attr` esa uni oʻqiydi va mavjud boʻlmasa qarshi tomon manziliga oʻtadi. `Ip` manzilni soʻrov qiymati sifatida oʻrab oladi.
- `Cors` `Access-Control-Request-Method` boshqasini oʻz ichiga olgan oldindan tekshiruv `OPTIONS` soʻroviga `204` javob beradi hamda ruxsat etilgan usullar va soʻrov boshqalarini eʼlon qiladi; oddiy `OPTIONS` soʻrovi esa odatdagidek marshrutga oʻtadi; `Cors::new` default ravishda istalgan manbani ruxsat etadi va tasdiqlash maʼlumotlarini yubormaydi, shu sababli javobda `*` koʻrsatiladi va tasdiqlash maydoni boʻlmaydi; tasdiqlash `with_credential(true)` orqali aniq yoqiladi, undan keyin umumiy strategiya `*` oʻrniga soʻrov manbasini aks ettiradi. Soʻrov manbasiga bogʻliq strategiyalar soʻrovda manba boʻlmasa ham doimo `Vary: Origin` boshqasini yuboradi. Takrorlanuvchi `Origin` rad etiladi: u na oldindan tekshiruvda ishtirok etadi, na aks ettiriladi. `CorsOrigin` istalgan manba, manbani aks ettirish va belgilangan roʻyxatni qoʻllab-quvvatlaydi. Default soʻrov boshqalarida faqat `content-type` ruxsat etiladi, boshqalar `allow_header` orqali aniq qoʻshiladi.
- `BodyLimit` belgilangan uzunlik yoki qabul qilingan soʻrov tanasi hajmi cheklovdan oshsa, `413` bilan rad etadi.
- `TraceLog` `log` orqali `hio_srv_mw::trace` nishonida usul, yo'l, yakuniy holat kodi, tahlil qilingan mijoz manzili va bajarilish vaqtini chiqaradi; shuningdek, tuzilgan kv ko'rinishida javob baytlari soni `byte` hamda g'ayrioddiy oqim yakuni `outcome` ni qo'shyor qiladi. Oqimsiz buferlangan javoblar uchun `byte` middleware qaytarganda `Response::body_len` qiymatini oladi; bu serverning ichki siqishidan hamda `CompressLayer::new` / `with_cfg` yozish bosqichidagi kodlashdan oldin keladi. Maxsus yig'ma `CompressLayer::with_stack` ishlatilib buferlangan javobning kodlangan uzunligi ham hisobga olinmoqchi bo'lsa, `CompressLayer::with_stack` ni `TraceLog` ichki qismiga joylash kerak. Oddiy oqimli va boshliqi kechiktirib yoziladigan javoblar uchun jurnal oqim tugashi yoki uzilishidan keyin yoziladi; bajarilish vaqti, holat kodi va `byte` siqilgandan keyingi chindan tarmoqqa yozilgan baytlar bo'yicha qayd etiladi. Jurnal darajasi holat kodi va oqim yakuniga qarab avtomatik `Info`, `Warn` (4xx yoki `aborted`) yoki `Error` (5xx yoki `io_err`) sifatida belgilanadi; nishonda `Error` yoqilmagan bo'lsa, bajarilish vaqti o'lchanmaydi.

## Foydalanish

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Tasdiqlash maʼlumotlariga ega manbalar va tasdiqlash kodi boshqalari aniq ruxsat etilishi kerak
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Keyin ro'yxatdan o'tkazilgan qatlam tashqi tomonda joylashadi: RealIp avval manzilni tahlil qiladi, shundan keyin TraceLog haqiqiy mijoz IP manzilini yozib olishi mumkin.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Ushbu qatlamalarni `hio_srv` marshrutizatoriga ham bevosita ulash mumkin.

`Ip` ekstraktor orqali RPC yadrosiga ulanadi:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfeyslar

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` ni amalga oshiradi.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tiplangan yozish va oʻqish funksiyalari; xususiyat kaliti ichki konstanta boʻlib, unga faqat `IpAddr` saqlanishi mumkin.
- `Ip`: `get` hamda ochiq manzil maydonlari; `hix::Extract` ni amalga oshiradi, biznes funksiyalar uni `Ext<Ip>` orqali qabul qiladi.
- `Cors` va `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
