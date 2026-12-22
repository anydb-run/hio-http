[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Sad Çin dili](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) üçün ümumi HTTP vasitəçisi: etibarlı müştəri IP, CORS, sorğu gövdəsinin ölçü məhdudiyyəti və sorğu müddətinin loqlanması.

Vasitəçi yalnız sorğu başlıqlarını, əlaqənin qarşı tərəfini və sorğu xüsusiyyətlərini oxuyur; RPC çərçivələnməsini, cihaz Cookie-lərini və doğrulama kodlarını tanımır. Buna görə adi server tətbiqləri ilə RPC nüvəsi eyni qat paketindən istifadə edə bilər.

## Xüsusiyyətlər

- `RealIp` müştəri ünvanını ardıcıl olaraq `CF-Connecting-IP`, `X-Real-IP` və `X-Forwarded-For` başlıqlarının son elementindən ayırır; `ip:port` və `[ipv6]:port` formatlarını dəstəkləyir. Proksi başlıqları yalnız etibarlılıq açıq şəkildə aktivləşdirildikdə oxunur; bir dəyərli başlıq dəqiq bir dəfə görünməli və bütöv dəyər kimi emal olunmalıdır — təkrarlanma və ya vergül olması halında rədd edilir. Yuxarıdakı ardıcıllıqla mövcud olan ilk başlıq təkbaşına emal olunur; heç bir namizəd başlıq yoxdursa və ya emal edilə bilmirsə, əlaqənin qarşı tərəfinə keçilir. Başlığı ayrıca emal etmək üçün `RealIp::parse_head` çağırılır.
- `set_real_ip` emal olunmuş `IpAddr`-ı sorğu xüsusiyyətlərinə yazır; `real_ip_of` / `real_ip_of_attr` isə onu oxuyub, mövcud deyilsə, qarşı tərəfə keçir. `Ip` ünvanı sorğu dəyəri kimi bükür.
- `Cors`, `Access-Control-Request-Method` başlığı olan əvvəlcədən yoxlama `OPTIONS` sorğusuna `204` cavabı ilə cavab verir, icazə verilən metodları və sorğu başlıqlarını açıqlayır; adi `OPTIONS` sorğuları isə adi qaydada marşruta ötürülür. `Cors::new` default olaraq istənilən mənbəyə icazə verir və etimadnamə daşımır; buna görə cavabda `*` göstərilir və etimadnamə sahələri olmur. Etimadnamə `with_credential(true)` ilə açıq şəkildə aktivləşdirilir; bundan sonra ümumi siyasət `*` əvəzinə sorğu mənbəyini əks etdirir. Sorğu mənbəyindən asılı siyasət, sorğuda mənbə olmasa belə, həmişə `Vary: Origin` göndərir. Təkrarlanan `Origin` rədd edilir: nə əvvəlcədən yoxlamada iştirak edir, nə də əks etdirilir. `CorsOrigin` istənilən mənbəni, mənbəni əks etdirməyi və sabit siyahını dəstəkləyir. Default sorğu başlıqları yalnız `content-type`-ə icazə verir; digər başlıqlar `allow_header` vasitəsilə açıq şəkildə əlavə olunur.
- `BodyLimit` göstərilən uzunluq və ya artıq qəbul edilmiş sorğu gövdəsi məhdudiyyəti aşdıqda `413` ilə rədd edir.
- `TraceLog` `log` vasitəsilə `hio_srv_mw::trace` hədəfində metodu, yolu, son status kodunu, təhlil edilmiş müştəri ünvanını və müddəti çıxarır; strukturlaşdırılmış kv formatında cavabın bayt sayı `byte` və qeyri-adi axın nəticəsi `outcome` əlavə olunur. Axınsız buferlənmiş cavablar üçün `byte` vasitəçi qayıdarkən `Response::body_len` qiymətini götürür; bu, serverin daxili sıxışdırmasından və `CompressLayer::new` / `with_cfg`-in yazma mərhələsindəki kodlaşdırmadan əvvəl baş verir. Xüsusi yığın `CompressLayer::with_stack` istifadə edildikdə və buferlənmiş cavabın kodlaşdırılmış uzunluğunun da hesaba qatılması tələb olunduqda, `CompressLayer::with_stack`-ı `TraceLog`-in daxili səviyyəsində yerləştirmək lazımdır. Adi axınlı və başlıqları gecikdirilən yazı cavabları üçün loq axın sona çatdıqdan və ya kəsildikdən sonra yazılır; müddət, status kodu və `byte` sıxılmış halda faktiki xətt üzərində yazılan baytlara görə qeydə alınır. Loq səviyyəsi status koduna və axın nəticəsinə görə avtomatik olaraq `Info`, `Warn` (4xx və ya `aborted`) və ya `Error` (5xx və ya `io_err`) seçilir; hədəf `Error` səviyyəsini aktivləşdirmədikdə müddət ölçülmür.

## İstifadə

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Etimadnaməli mənbələr və doğrulama kodu başlıqları açıq şəkildə icazə verilməlidir
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Sonradan qeydiyyatdan keçirilən qatlar xarici səviyyədə yerləşir; RealIp əvvəl ünvanı təhlil edir ki, TraceLog real müştəri IP-sini qeydə ala bilsin.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Bu qatlar birbaşa `hio_srv` marşrutlayıcısına da əlavə edilə bilər.

`Ip` ekstraktor vasitəsilə RPC nüvəsinə qoşulur:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Arayüz

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer`-i həyata keçirir.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: tipləşdirilmiş yazma və oxu funksiyaları; xüsusiyyət açarı daxili sabitdir və yalnız `IpAddr` saxlaya bilər.
- `Ip`: `get` və açıq ünvan sahələri; `hix::Extract` interfeysini həyata keçirir, biznes funksiyaları onu `Ext<Ip>` kimi qəbul edir.
- `Cors` və `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
