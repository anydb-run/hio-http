# hio_srv

hio HTTP serveri standart ravishda HTTP/1.1 ni taqdim etadi, xususiyatlar orqali esa HTTP/2 va HTTP/3 ni yoqish mumkin.

So'rov sarlavhalari o'qish oynasi ichida joyida tahlil qilinadi, marshrut va vositalar kompilyatsiya davrida umumiy tur sifatida birlashtiriladi, javoblar bir martalik buferlash va oqimli yuborishni qo'llab-quvvatlaydi. Har bir ulanish uni qabul qilgan yadroda qoladi; so'rov yo'lidagi `Arc`, qulflar, `dyn` obyektlar yoki qadoqlangan future yo'q.

## Asosiy xususiyatlar

- Nollik nusxalash so'rov sarlavhasi tahlili: maydon nomlari va qiymatlari o'qish oynasi ichidagi bayt diapazonlari bo'lib, `String` ga nusxalanmaydi; SIMD skaneri, RFC 9110 tokenlar jadvali va chunked dekodlash `hio_http1` dan olingan hamda mijoz bilan bir xil xavfsizlik yadrosi ustida ishlaydi.
- Qat'iy so'rov kontrabandasi oldini olish: `Content-Length` va `Transfer-Encoding` ning birga kelishi, takroriy uzunliklar, obs
- Bo'sq so'rov tanasini, `Content-Length` va `Transfer-Encoding: chunked` orqali ko'rsatilgan so'rov tanasini qo'llab-quvvatlaydi hamda ularni yagona tarzda `LocalBuf` ga dekodlaydi.
- `H1Conn` so'rov tanasini `LocalBuf` ga o'qiydi yoki blok-blok chiqaradi; `Router` yo'li taqsimlashdan oldin to'liq so'rov tanasini to'playdi, shu sababli ishlov beruvchi funksiya doimo to'liq mazmunni oladi.
- Javob bir martalik buferlashni va blok-blok oqimli yuborishni qo'llab-quvvatlaydi; oqimli yuborish uchun desktor `ChunkTx` hisoblanadi.
- Илк бозорда жавобни сиқиш (`zstd` > `br` > `gzip`) ёқилган бўлиб, HTTP/1.1, HTTP/2 ва HTTP/3 бир хил қарор механизми ва ядрода қайта ишлатиладиган кодловчилардан фойдаланади; `Vary: Accept-Encoding` автоматик қўшилади, кучли `ETag` заифлаштирилади ва оқимли жавоблар дарҳол чиқарилади.
- Илк бозорда `Content-Encoding` бошловчисига эга сўров танаси декодланади; 8 MiB ойнаси ва `SrvCfg::max_body_len` бўйича икки карра чеклов қўлланади, хато юз берганда мос равишда `415`, `413` ёки `400` қайтарилади.
- `StreamBody::deferred` va `ChunkTx::write_head` javob boshliqlarini kechiktirib yuborishni qo'llab-quvvatlaydi; sinxron `ChunkTx::release_head` esa `Drop` himoyachisi uchun mo'ljallangan. Ikkalasi yuqori qatlamda boshliq yozish to'sig'ini amalga oshirishi mumkin.
- Боғланишга ёзиш муваффақиятсиз бўлса, канал дарҳол ёпилади ва `ChunkTx` орқали юбориш хатога учрайди; `ChunkTx::closed` ёзувчи томон ёпилиши ҳақидаги хабарни кутиб туриб, юқори оқимдаги вазифани ўз вақтида бекор қилиш имконини беради.
- `StreamBody::on_done` ва `Response::on_stream_done` орқали оқим тугашига қайтарувчи функцияларни рўйхатдан ўтказиш мумкин; оқим муваффақиятли тугаганда, қарши томон тўхтатганда ёки ёзиш хатоси юз берганда якуний ҳолат, ёзилган байтлар сони ва `StreamOutcome` қабул қилинади; бир нечта функция рўйхатдан ўтказилса, улар навбатма-навбат занжирлаб ижро этилади.
- Сервер `hio_srv::conn` лог мақсади орқали боғланиш даражасидаги қўл сиқиш, бошловчиларни таҳлил қилиш муддати ўтиши ва протокол кадрларини ажратиш хатоларини қайд этади.
- Umumiy `Router` `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` va `layer` funksiyalarini qo'llab-quvvatlaydi.
- Ixtiyoriy `tls` xususiyati `hio_tls` asosida server tomonidagi qo'l siquvni amalga oshiradi.
- Ixtiyoriy `h2` xususiyati HTTP/2 serverini taqdim etadi: HPACK, ko'p yo'nalishli oqimlar, oqimni boshqarish, `PRIORITY` tahlili, `PING`, `RST_STREAM` va `GOAWAY`.
- Ixtiyoriy `h3` xususiyati `hio_quic` asosida HTTP/3 serverini taqdim etadi: RFC 9114 kadrari, RFC 9204 QPACK, bir portda TCP va UDP ikki dastali tinglash hamda `Alt-Svc` aniqlash. Ushbu xususiyat o'chirilganda HTTP/3 yoki QUIC ga oid hech qanday kod kompilyatsiya qilinmaydi.
- TLS ulanishlari ALPN bo'yicha taqsimlanadi; shifrlanmagan ulanishlar avval h2c ulanish prefiksini tekshiradi, HTTP/1.1 so'rovlari esa prefiksni kutmasdan to'g'ridan-to'g'ri HTTP/1.1 tahlilchisiga beriladi.
- HTTP/2 oqimli javoblari `ChunkTx` va kechiktirilgan boshliq to'sig'idan foydalanishda davom etadi hamda oqimni boshqarish orqali orqa bosimni qo'llab-quvvatlaydi; qarshi tomon oqimni qayta tiklashni so'raganda biznes tomoni darhol to'xtatiladi.
- `hio_signal::ShutdownFlag` va `watch_ctrl_c` orqali taqdim etiladigan Ctrl+C/SIGTERM qulflari yordamida xizmatni xushmuomala tarzda to'xtatish mumkin; davom etayotgan ulanishlar bo'shatish oralig'ida tugashini kutiladi.

## Foydalanish

Quyidagi misol `examples/hello.rs` ga mos keladi.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Ushbu crate faqat aniq qabul qilish asosida ishlaydigan `Server::on` va `Server::with_listener` funksiyalarini taqdim etadi. Joriy ish vaqtini yashirincha oladigan `bind` va `with_ctrl_c` funksiyalari esa facade [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) tomonidan taqdim etiladi; bu protokol paketining facadega teskari bog'liqligini oldini oladi.

## Interfeyslar

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3` ning QUIC uchi va QPACK jadvali parametrlari, ulanishlar maksimal soni va kutish muddati `SrvCfg` dan olinadi.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; `SrvCfg::with_compress` орқали ўрнатилади.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; йўналиш даражасидаги сиқиш стратегияси қатлами бўлиб, муайян тармоқ қисмининг сиқиш созламаларини ўзгартириши ёки фойдаланувчи белгилаган `Codec`лардан ташкил топган статик `CodecStack`ни улаши мумкин.
- `StreamBody`, `ChunkTx` ва тугашига қайтарувчи функциялар: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; бошловчини кечиктириб юборишдан олдин ҳам `header`, `set_cookie` ва `set_status`ни чақириш мумкин, оқим тугаганда эса қайтарувчи функцияга `StreamDone` ва `StreamOutcome` узатилади.
- `Layer` va `Service`: middleware shartnomasi bo'lib, ichki xizmatni qiymat asosida o'rab oladi.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: сўров бошловчилари ва танаси учун юқори чегаралар, узоқ муддатли боғланиш, бир марталик ўқиш муддати, бутун бошлович учун умумий лимит, бўшатиш ойнаси, `with_max_stream_limit` ва `with_compress`; `with_head_timeout` `head_timeout` орқали бутун бошлович учун умумий лимитни белгилайди ва TLS қўл сиқиши, очиқ матнли HTTP/2 аниқлаши, қўл сиқишдан кейинги preface ҳамда биринчи бошлович байтидан тўлиқ сўров бошловичигача бўлган вақтни чеклайди; HTTP/3даги битта сўров бошловичи ҳам шу лимитга бўйсунади; барпо этилган боғланишда keep-alive бўш кутиш вақти эса фақат `read_timeout` билан чекланади.
## Fayl tuzilishi

- `src/server.rs`: `Server` bog'lanishi, tinglash, xushmuomala tarzda to'xtatish va protokollarni taqsimlash.
- `src/router.rs`, `src/layer.rs`: umumiy yo'naltirish, metodlarni moslashtirish va middleware qatlamlari.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: so'rov konteksti, so'rov tanasi va HTTP versiyasi kabi umumiy turlar.
- `src/compress.rs`, `src/compress_layer.rs`: сиқиш қарорлари, кодловчилар пули ва йўналиш даражасидаги стратегия қатлами.
- `src/response.rs`, `src/write.rs`: buferlangan javob, `StreamBody`, `ChunkTx` va yozish boshliq to'sig'i.
- `src/h1/`: HTTP/1.1 ulanishi va boshliq ko'rinishi; ramkalash grammatikasi, maydonlarni ajratish va chunked kodini ochish `hio_http1` dan olingan, `scan.rs` esa faqat serverga xos maxsuslashtirishni saqlab qoladi.
- `src/h2/`: HTTP/2 ulanishi va oqimlar jadvali; `conn/` taqsimot, ramkalar, hayot sikli, nasos va holat bo'yicha qismlarga ajratilgan.
- `src/h3/`: HTTP/3 boshliq ko'rinishi va yozish korutinalari.

## Сиқиш

`compress` хусусияти илк бозорда ёқилган бўлиб, ҳар бир жавоб учун `Accept-Encoding` асосида сервернинг `zstd`, `br` ва `gzip` устуворликлари орасидан битта кодлаш усули келишиб олинади; `min_len`дан кичик жавоблар, аллақачон кодланган жавоблар, диапазонли жавоблар, ўзи сиқилган форматдаги медиа турлари ҳамда `no_compress` белгиси қўйилган жавоблар очиқ матнли ҳолда қолдирилади. Жавоб контент келишуви жараёнига кирса (ўчирилмаган, устуворликлар жадвали бўш эмас, `min_len`га етган, ҳолати ва медиа тури кодланадиган бўлса), сўров сиқувчи сервер қўллаб-қувватлайдиган кодлашни кўрсатган-кўрсатмагани ёки унга мос келган-келмаганидан қатъи назар, `Vary: Accept-Encoding` қўшилади; `min_len`дан кичик жавоблар, кодланмайдиган медиа турлари, `no_compress` ва `disabled()` ҳолатларида бу майдон ёзилмайди. Амалда сиқиш пайтида кучли `ETag` заифлаштирилади.

`CompressLayer` фақат муайян тармоқ қисмининг стратегиясини ўзгартиради: `CompressCfg::disabled()` сиқишни ўчиради ва `Vary: Accept-Encoding`ни ҳам юбормайди; `min_len`, `pref_li` ва кодлаш параметрлари сервер созламаларини ўзгартиради. `with_stack` фойдаланувчи белгилаган `CodecStack`ни улаб, ушбу қатлам тегишли кодлашни келишиб олиши, буферланган ва оқимли жавобларни мустақил кодлаши, шунингдек, кучли `ETag`ни заифлаштириши ва жавобни белгилаши мумкин; ёзиш қувурида аввалдан кодланган маълумот учраганда, иккинчи марта сиқиш ўтказилмайди; мижоз ушбу кодлашни қабул қилмаса ва очиқ матнли ҳолда қолдирилса ҳам, `Vary: Accept-Encoding` барибир ёзилади. Кечиктирилган бошловичларни бўшатишдан олдин ҳолат ва бошловичларни ўзгартириш мумкин, шунинг учун фойдаланувчи кодловчилари уларни ўзгаришсиз ўтказади: `Content-Encoding` ёки `Vary` ёзилмайди, `ETag` заифлаштирилмайди.

Буферланган жавоб бутунлай сиқилади; сиқилган ҳолати аслидан кичикроқ бўлмаса, асл матн қайтарилади. Оқимли жавобда ҳар бир блок келиши билан канал бўшатилади, кодловчи ишга туширилади ва блок дарҳол ёзилади; кичик блоклар ички блоклар буфери тўлишини кутиши шарт эмас. Кечиктирилган бошловичли оқим юборувчи томонда тўлиқ ёпилганда, улар бир бутун блокка бирлаштирилади ва аниқ `Content-Length` ёзилади.

`Content-Encoding` бошловчисига эга сўров танаси `Ctx::body()`га киритишдан олдин декодланади. Кўпи билан икки қатлам қабул қилинади ва тескари тартибда декодланади; белгиланган ойна ҳажми 8 MiBдан ошмаслиги, декодланган чиқиш эса `SrvCfg::max_body_len`дан ошмаслиги керак. Номуайян ёки ҳаддан ташқари кўп қатламга ич ичга жойлашган кодлашлар учун `415`, чегарадан ошган кенгайтириш учун `413`, бузилган кадрлар учун эса `400` қайтарилади; HTTP/1.1да хато юз бергандан кейин боғланиш ёпилади, HTTP/2 ва HTTP/3да эса фақат жорий оқим қайта ўрнатилади.

## TLS

`tls` xususiyati yoqilganda, `hio_tls::TlsAcceptor` ni `Server::with_tls` ga uzatish. Yoqilmaganda TLS bog'liqligi kiritilmaydi.

## HTTP/2

`h2` xususiyatini yoqish. Standart yig'ishda baribir faqat HTTP/1.1 qamrab olinadi; yoqilmaganda hech qanday qo'shimcha bog'liqlik qo'shilmaydi.

TLS ulanishlari ALPN bo'yicha taqsimlanadi: `h2` kelishilganda HTTP/2 ulanishiga, `http/1.1` kelishilganda yoki protokol kelishilmaganda HTTP/1.1 ulanishiga o'tiladi; boshqa protokollar esa bevosita yopiladi. Server qo'llab-quvvatlaydigan protokollar ro'yxatini o'ziga o'rnatilgan doimiy qiymatlar orqali e'lon qiladi:

```rust
// rustls server konfiguratsiyasida ushbu server qo'llab-quvvatlaydigan ALPN protokollari ro'yxatga olinadi.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Ochik matnli ulanish HTTP/2 ulanishining boshlang'ich matnini tekshiradi: baytlar birma-bir taqqoslanadi va birinchi mos kelmaydigan joyda tekshiruv to'xtatiladi. Shu sababli qisqa HTTP/1.1 so'rovlari keyingi baytlarni kutmasdan HTTP/1.1 tahlilchisiga topshiriladi; tekshiruv davomida o'qilgan baytlar aynan shu tahlilchiga qayta uzatiladi.

Qayta ishlash funksiyasi HTTP/2 so'rovida `Version::Http2` ni o'qiganda, xuddi shu `Ctx`, `Router`, `Response`, `StreamBody` va `ChunkTx` to'plamidan foydalanishda davom etadi. Buferlangan javob bitta `HEADERS` ramkasi va oqim nazorati bilan cheklangan `DATA` ramkalariga kodlanadi; oqimli javob boshliq yuborilishidan oldin kechiktirilgan boshliq to'sig'iga rioya qiladi, keyin esa qarshi tomonning ramka hajmi hamda ulanish va oqim darajasidagi yuborish oynalariga qarab har bir ma'lumot blokini bo'ladi. Qarshi tomon `RST_STREAM` yuborgan taqdirda, oqim darhol to'xtatiladi va biznes tomonidagi navbatdagi `ChunkTx::send` `StreamClosed` ni qaytaradi. `SrvCfg::with_max_stream_limit` tashqi tomonga e'lon qilinadigan bir vaqtdagi oqimlar maksimal sonini belgilaydi.

Tugatish paytida ulanish birinchi rad etilgan oqim raqamini o'z ichiga olgan `GOAWAY` ni yuboradi, yangi oqimlarni rad etadi va qabul qilingan oqimlar tugashini kutadi; oqimlar jadvali tozalangandan yoki yuborish oynasi muddati tugagandan keyin ulanish yopiladi.

## HTTP/3

`h3` xususiyatini yoqish orqali QUIC uzatmasi va HTTP/3 protokol dastasi ulanadi; yoqilmaganda yig'ish tarkibiga hech qanday HTTP/3 yoki QUIC kodi kiritilmaydi.

`Server::serve_h3` TCP tinglovchisi bilan bir xil manzilda UDP soketini bog'lab, ikkala uzatma turini bir vaqtda ishga tushiradi. HTTP/1.1 va HTTP/2 ulanishlari TCP orqali, QUIC ulanishlari esa UDP orqali amalga oshiriladi va HTTP/3 so'rov oqimlariga aylantiriladi. Ikki uzatma turi bitta `Router`, bitta tugatish kaliti, shuningdek, bitta `Ctx`, `Response`, `StreamBody` va `ChunkTx` to'plamidan foydalanadi: qayta ishlash funksiyasi `Version::Http3` ni o'qiganda, qolgan xatti-harakatlar HTTP/1.1 va HTTP/2 bilan to'liq bir xil bo'ladi. Javob boshliqlarini kechiktirish va oqimli javob tanalari uchun xuddi shu yozish boshliq to'sig'i hamda bekor qilish semantikasi qo'llanadi.

Har qanday sikl tugaganda, `serve_h3` qolgan uzatmalarni to'xtatadi va siklning tugashiga sabab bo'lgan xatoni qaytaradi. Odatiy tugatish va QUIC bo'shatilishining muvaffaqiyatli yakunlanishi `Ok` ni qaytaradi.

QUIC uchun TLS konfiguratsiyasi `hio_h3::ALPN_H3` ni o'z ichiga olishi shart. Mijoz `Alt-Svc` orqali tugun manzilini bilib olgach, ayni portga UDP orqali ulanadi.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` va `Response::with_alt_svc` HTTP/1.1, HTTP/2 va HTTP/3 javoblariga `Alt-Svc: h3=":PORT"; ma=86400` qo'shadi. Javobda allaqachon `alt-svc` maydoni mavjud bo'lsa, uning asl qiymati saqlanib qoladi; port 0 bo'lsa, bu qayd e'tiborga olinmaydi. Agar QUIC'ni teskari proksi tugatsa, proksining o'z portini uzatish kifoya.

Mijoz javob oqimiga `STOP_SENDING` yuborgan taqdirda, HTTP/3 yozish korutinasu darhol uyg'onadi. Yozish korutinasu javob tanasining qabul qiluvchi tomonini tashlab tashlaydi, biznes tomonidagi navbatdagi `ChunkTx::send` esa darhol `StreamClosed` ni qaytaradi; shu tariqa oqimli RPC generatori hech qachon tugamaydigan so'rovni kutib o'tirmaydi.

Issiq qayta ishga tushirish davomida QUIC tuguni server tomonidan berilgan DCID tarkibiga avlod va yadro raqamini kiritadi. eBPF `SK_REUSEPORT` dasturi eski avlodning qisqa boshliq paketlarini ularning kalitiga ega soketga qaytaradi, yangi Initial paketlar esa joriy avlodga ergashadi. Tugatish kaliti ishga tushirilgach, eski tugun birinchi rad etilgan oqim raqamini ko'rsatuvchi `GOAWAY` ni yuboradi, yangi so'rovlarni rad etadi, qabul qilingan barcha oqimlarni xizmat ko'rsatishda davom etadi va tugun bo'shatilgach ishdan chiqadi.
