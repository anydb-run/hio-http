[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ອັງກິດ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![ຈີນແບບງ່າຍ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

ໂຕກາງ HTTP ແບບທົ່ວໄປຂອງ [hio_srv](https://atomgit.com/anydb/hio/tree/main/srv): IP ລູກຄ້າທີ່ໄວ້ວາງໃຈໄດ້, CORS, ການຈຳກັດຂະໜາດສ່ວນກາງຂໍ້ ແລະ ບັນທຶກເວລາການຮັບສົ່ງຄຳຮ້ອງຂໍ.

ໂຕກາງຈະອ່ານພຽງຫົວຂໍ້ຄຳຮ້ອງຂໍ, ຝ່າຍກົງຂ້າມຂອງການເຊື່ອມຕໍ່ ແລະ ຄຸນສົມບັດຂອງຄຳຮ້ອງຂໍເທົ່ານັ້ນ; ມັນບໍ່ຮູ້ຈັກການແບ່ງຊຸດຂໍ້ມູນ RPC, Cookie ຂອງອຸປະກອນ ແລະ ລະຫັດຢັ້ງຢືນ, ດັ່ງນັ້ນແອັບພລິເຄຊັນເຊີບເວີທົ່ວໄປ ແລະ ແກນ RPC ຈຶ່ງສາມາດໃຊ້ຊັ້ນດຽວກັນໄດ້.

## ຄຸນສົມບັດ

- `RealIp` ວິເຄາະທີ່ຢູ່ຂອງລູກຄ້າຕາມລຳດັບຈາກ `CF-Connecting-IP`, `X-Real-IP` ແລະ ຄ່າສຸດທ້າຍຂອງ `X-Forwarded-For`, ຮອງຮັບ `ip:port` ແລະ `[ipv6]:port`. ຈະອ່ານຫົວຂໍ້ໂຕແທນກໍ່ຕໍ່ເມື່ອໄດ້ເປີດໃຊ້ການໄວ້ວາງໃຈຢ່າງຊັດເຈນເທົ່ານັ້ນ; ຫົວຂໍ້ຄ່າດຽວຕ້ອງປາກົດພຽງຄັ້ງດຽວ ແລະ ຕ້ອງວິເຄາະເປັນຄ່າເຕັມ, ຄ່າຊ້ຳ ຫຼື ມີໝາຍຈຸດແຖວຈະຖືກປະຕິເສດ. ຫົວຂໍ້ທຳອິດທີ່ມີຢູ່ຕາມລຳດັບດ່ານເທິງຈະໄດ້ຮັບການວິເຄາະເປັນເອກະລາດ; ຫາກບໍ່ມີຫົວຂໍ້ເປັນຕົວເລືອກ ຫຼື ວິເຄາະບໍ່ໄດ້, ຈະຫັນໄປໃຊ້ທີ່ຢູ່ຂອງຝ່າຍກົງຂ້າມ. ຫາກຕ້ອງການວິເຄາະຫົວຂໍ້ແຍກຕ່າງຫາກ ໃຫ້ເອີ້ນ `RealIp::parse_head`.
- `set_real_ip` ຂຽນ `IpAddr` ທີ່ວິເຄາະແລ້ວລົງໃນຄຸນສົມບັດຂອງຄຳຮ້ອງຂໍ, `real_ip_of` / `real_ip_of_attr` ອ່ານຄ່າ ແລະ ຫັນໄປໃຊ້ຝ່າຍກົງຂ້າມ. `Ip` ຫໍ່ທີ່ຢູ່ໃຫ້ເປັນຄ່າຂອງຄຳຮ້ອງຂໍ.
- `Cors` ຕອບກັບ `204` ສຳລັບຄຳຮ້ອງຂໍ `OPTIONS` ເພື່ອກ່ອນກວດທີ່ມີ `Access-Control-Request-Method` ແລະ ເປີດເຜີຍວິທີການ ແລະ ຫົວຂໍ້ຄຳຮ້ອງຂໍທີ່ໄດ້ຮັບອະນຸຍາດ; ສ່ວນ `OPTIONS` ທົ່ວໄປຈະຖືກສົ່ງຕໍ່ໄປຍັງເສັ້ນທາງຕາມປົກກະຕິ. `Cors::new` ໃນຄ່າເລີ່ມຕົ້ນຈະອະນຸຍາດທຸກແຫຼ່ງທີ່ມາ ແລະ ບໍ່ລວມຂໍ້ມູນຢັ້ງຢືນ, ດັ່ງນັ້ນການຕອບກັບຈຶ່ງມີ `*` ແລະ ບໍ່ມີຟີລດຂໍ້ມູນຢັ້ງຢືນ. ຂໍ້ມູນຢັ້ງຢືນຈະຖືກເປີດໃຊ້ຢ່າງຊັດເຈນດ້ວຍ `with_credential(true)`; ຫຼັງຈາກນັ້ນ ນະໂຍບາຍ wildcard ຈະສະແດງແຫຼ່ງທີ່ມາຂອງຄຳຮ້ອງຂໍກັບຄືນແທນ `*`. ນະໂຍບາຍທີ່ອີງໃສ່ແຫຼ່ງທີ່ມາຂອງຄຳຮ້ອງຂໍຈະສົ່ງ `Vary: Origin` ຕະຫຼອດເວລາ ເຖິງແມ່ນວ່າຄຳຮ້ອງຂໍຈະບໍ່ມີແຫຼ່ງທີ່ມາກໍຕາມ. `Origin` ທີ່ຊ້ຳກັນຈະຖືກປະຕິເສດ: ບໍ່ຖືກນຳໄປພິຈາລະນາໃນການກ່ອນກວດ ແລະ ກໍບໍ່ຖືກສະແດງກັບຄືນ. `CorsOrigin` ຮອງຮັບທຸກແຫຼ່ງທີ່ມາ, ການສະແດງແຫຼ່ງທີ່ມາຄືນ ແລະ ລາຍການແຫຼ່ງທີ່ມາທີ່ກຳນົດໄວ້. ຫົວຂໍ້ຄຳຮ້ອງຂໍເລີ່ມຕົ້ນອະນຸຍາດພຽງ `content-type` ເທົ່ານັ້ນ; ຫົວຂໍ້ອື່ນໆຕ້ອງຖືກເພີ່ມເຂົ້າຢ່າງຊັດເຈນດ້ວຍ `allow_header`.
- `BodyLimit` ຈະປະຕິເສດດ້ວຍ `413` ຫາກຄວາມຍາວທີ່ກຳນົດໄວ້ ຫຼື ຂໍ້ມູນສ່ວນກາງຂໍ້ທີ່ໄດ້ຮັບແລ້ວເກີນຂີດຈຳກັດ.
- `TraceLog` ຈະບັນທຶກວິທີການ, ເສັ້ນທາງ, ສະຖານະ, ຝ່າຍກົງຂ້າມ ແລະ ເວລາທີ່ໃຊ້ຜ່ານ `log` ໃນເປົ້າໝາຍ `hio_srv_mw::trace`. ຫາກເປົ້າໝາຍບໍ່ໄດ້ເປີດໃຊ້ `Info`, ຈະບໍ່ມີການວັດແທກຫຍັງເລີຍ.

## ການນຳໃຊ້

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      .layer(RealIp::new().trusted())
      // ແຫຼ່ງທີ່ມາທີ່ມີຂໍ້ມູນຢັ້ງຢືນ ແລະ ຫົວຂໍ້ລະຫັດຢັ້ງຢືນ ຕ້ອງຖືກອະນຸຍາດຢ່າງຊັດເຈນ
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

ຊັ້ນເຫຼົ່ານີ້ຍັງສາມາດເຊື່ອມຕໍ່ໂດຍກົງກັບໂຕຈັດສັນເສັ້ນທາງຂອງ `hio_srv` ໄດ້.

`Ip` ເຊື່ອມຕໍ່ເຂົ້າກັບແກນ RPC ຜ່ານຕົວດຶງຂໍ້ມູນ:

```rust
use hio_api_core::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## ໜ້າທີ່

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`, ແລະ ປະຕິບັດ `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: ໜ້າທີ່ຂຽນ ແລະ ອ່ານທີ່ກຳນົດປະເພດ; ກີ່ຄຸນສົມບັດເປັນຄ່າຄົງທີ່ພາຍໃນ ແລະ ສາມາດເກັບໄດ້ພຽງ `IpAddr` ເທົ່ານັ້ນ.
- `Ip`: `get` ແລະ ຟີລດທີ່ຢູ່ທີ່ເປີດສາຍ; ປະຕິບັດ `hio_api_core::Extract`, ເຊິ່ງຟັງຊັນທາງທຸລະກິດຈະຮັບຂໍ້ມູນໃນຮູບ `Ext<Ip>`.
- `Cors` ແລະ `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
