# hio_srv

hio-nun HTTP server tərəfi, standart olaraq HTTP/1.1 təmin edir və xüsusiyyətlər vasitəsilə HTTP/2 və HTTP/3-ü aktivləşdirmək mümkündür.

Sorğu başlıqları oxu pəncərəsi daxilində yerində parçalanır, marşrut və vasitəçi modullar kompilyasiya zamanı ümumi tiplərə birləşdirilir, cavablar isə birdəfəlik buferləmə və axınla göndərməni dəstəkləyir. Hər bir bağlantı onu qəbul edən nüvədə qalır; sorğu yolunda `Arc`, kilidlər, `dyn` obyektləri və ya qutulanmış future yoxdur.

## Əsas xüsusiyyətlər

- Sıfır köçürməli sorğu başlığı parçalanması: sahə adları və qiymətlər oxu pəncərəsi daxilindəki bayt aralıqları kimi saxlanılır, `String`-ə köçürülmür; SIMD axtarışı, RFC 9110 token cədvəli və chunked kodlaşdırmanın açılması `hio_http1`-dən gəlir və müştəri ilə eyni təhlükəsizlik nüvəsini paylaşır.
- Sorğu qaçaqmalçılığına qarşı ciddi qoruma: `Content-Length` ilə `Transfer-Encoding`-in eyni anda mövcudluğunu, təkrar uzunluqları, obs-fold-u və nəzarət simvollarını rədd edir, həmçinin sorğu başlıqlarının ölçüsünü və sahə sayını məhdudlaşdırır.
- Boş sorğu bədəni, `Content-Length` və `Transfer-Encoding: chunked` sorğu bədənlərini dəstəkləyir və hamısını vahid şəkildə `LocalBuf`-a açır.
- `H1Conn` sorğu bədənini bir `LocalBuf`-a oxuya və ya blok-blok çıxara bilər; `Router` yolları göndərilməzdən əvvəl sorğu bədənini tam şəkildə toplayır və emal funksiyası həmişə tam məzmunu alır.
- Cavablar birdəfəlik buferləmə və bloklu axınla göndərməni dəstəkləyir; axınla göndərmə tutacağı `ChunkTx`-dir.
- Standart olaraq cavab sıxışdırması (`zstd` > `br` > `gzip`) aktivləşdirilir; HTTP/1.1, HTTP/2 və HTTP/3 eyni qərar mexanizmindən istifadə edir, kodlayıcılar nüvə üzrə yenidən istifadə olunur, `Vary: Accept-Encoding` avtomatik əlavə edilir, güclü `ETag` zəiflədilir və axınla cavablar dərhal göndərilir.
- Standart olaraq `Content-Encoding` başlığı olan sorğu bədənləri deşifr edilir; 8 MiB pəncərəsi və `SrvCfg::max_body_len` üzrə ikiqat limit tətbiq olunur, uğursuzluq halında müvafiq olaraq `415`, `413` və ya `400` qaytarılır.
- `StreamBody::deferred` və `ChunkTx::write_head` cavab başlıqlarının gecikdirilərək göndərilməsini dəstəkləyir; sinxron `ChunkTx::release_head` `Drop` qoruyucusu üçün nəzərdə tutulub, hər ikisi yuxarı səviyyədə başlıq yazma maneəsini həyata keçirə bilər.
- Bağlantıya yazma uğursuz olduqda kanal dərhal bağlanır, `ChunkTx` vasitəsilə göndərmə dərhal xəta verir; `ChunkTx::closed` yazma tərəfinin bağlanma bildirişini gözləməyə imkan verərək yuxarı axındakı tapşırıqların vaxtında ləğv edilməsini təmin edir.
- `StreamBody::on_done` və `Response::on_stream_done` vasitəsilə axının sona çatması üçün geri çağırışlar qeydə alınır; axın normal başa çatdıqda, qarşı tərəf tərəfindən dayandırıldıqda və ya yazma xətası baş verdikdə son vəziyyət, yazılmış bayt sayı və `StreamOutcome` qəbul edilir; bir neçə geri çağırış qeydə alındıqda onlar ardıcıllıqla zəncirvari icra olunur.
- Server `hio_srv::conn` loq məqsədi vasitəsilə bağlantı səviyyəli əl sıxışdırmasını, başlıqların parslanmasında gecikmələri və protokolun çərçivələnmə xətalarını qeydə alır.
- Ümumi `Router` `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` və `layer`-i dəstəkləyir.
- İstəyə bağlı `tls` xüsusiyyəti, server tərəfli əl sıxışmasını `hio_tls` əsasında həyata keçirir.
- İstəyə bağlı `h2` xüsusiyyəti HTTP/2 serverini təmin edir: HPACK, çoxlayihəli axınlar, axın nəzarəti, `PRIORITY` parçalanması, `PING`, `RST_STREAM` və `GOAWAY`.
- İstəyə bağlı `h3` xüsusiyyəti `hio_quic` əsasında HTTP/3 serverini təmin edir: RFC 9114 çərçivələri, RFC 9204 QPACK, eyni portda TCP və UDP iki yığmalı dinləmə, eləcə də `Alt-Svc` aşkarlaması. Bu xüsusiyyət söndürüldükdə heç bir HTTP/3 və ya QUIC kodu kompilyasiya edilmir.
- TLS bağlantıları ALPN əsasında paylanır; açıq mətnli bağlantılar əvvəlcə h2c bağlantı prefiksini yoxlayır, HTTP/1.1 sorğuları isə prefiksi gözləmədən HTTP/1.1 parçalayıcısına ötürülə bilər.
- HTTP/2 axınla cavablar `ChunkTx` və gecikdirilmiş başlıq maneəsindən istifadə edir, axın nəzarəti ilə təzyiqi dəstəkləyir; qarşı tərəf axını sıfırladıqda biznes tərəfi dərhal dayandırılır.
- `hio_signal::ShutdownFlag` və `watch_ctrl_c` vasitəsilə təmin olunan Ctrl+C/SIGTERM kilidləri ilə nəzakətli söndürmə həyata keçirilir və gözləmədə olan bağlantıların boşaltma pəncərəsi ərzində başa çatması gözlənilir.

## İstifadə

Aşağıdakı nümunə `examples/hello.rs`-ə uyğundur.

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

Bu crate yalnız aşkar qəbul yönümlü `Server::on` və `Server::with_listener`-i təmin edir. Cari çalışma zamanını fərzən alan `bind` və `with_ctrl_c` isə arxa qapı [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) tərəfindən təmin olunur ki, protokol paketləri arxa qapıya əks asılılıq yaratmasın.

## Arayüz

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3`-ün QUIC ucu və QPACK cədvəli parametrləri, bağlantı limiti və vaxt aşımı vahid şəkildə `SrvCfg`-dən götürülür.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; `SrvCfg::with_compress` vasitəsilə quraşdırılır.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; marşrut səviyyəli sıxışdırma strategiyası qatıdır, müəyyən bir alt ağacın sıxışdırma konfiqurasiyasını əvəz edə və ya xüsusi `Codec`-lərdən ibarət statik `CodecStack` qura bilər.
- `StreamBody`, `ChunkTx` və tamamlama geri çağırışları: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; gecikdirilmiş başlıq göndərilməzdən əvvəl `header`, `set_cookie` və `set_status` çağırıla bilər, axın sona çatdıqda geri çağırışa `StreamDone` və `StreamOutcome` ötürülür.
- `Layer` və `Service`: vasitəçi modul müqaviləsi; daxili xidməti dəyər əsasında bükür.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: sorğu başlıqları və sorğu bədəni limitləri, uzun bağlantılar, bir oxuma gecikmə limiti, bütün başlıqlar üçün ümumi büdcə, boşaltma pəncərəsi, `with_max_stream_limit` və `with_compress`; `with_head_timeout` `head_timeout` ümumi büdcəsini təyin edir və TLS əl sıxışdırmasını, şifrələnməmiş HTTP/2 yoxlamasını, əl sıxışdırmasından sonrakı prefiksi, eləcə də ilk başlıq baytından tam sorğu başlıqlarına qədərki müddəti məhdudlaşdırır; HTTP/3-də bir sorğu başlığı da eyni büdcəyə tabedir; qurulmuş bağlantılarda keep-alive boş gözləməsi yalnız `read_timeout` ilə məhdudlaşır.
## Fayl quruluşu

- `src/server.rs`: `Server` bağlanması, dinləmə, nəzakətli söndürmə və protokol paylanması.
- `src/router.rs`, `src/layer.rs`: ümumi marşrutlaşdırma, metod uyğunlaşdırması və vasitəçi modul qatları.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: sorğu konteksti, sorğu gövdəsi və HTTP versiyası kimi ümumi tiplər.
- `src/compress.rs`, `src/compress_layer.rs`: sıxışdırma qərarları, kodlayıcı havuzu və marşrut səviyyəli strategiya qatı.
- `src/response.rs`, `src/write.rs`: tamponlanmış cavab, `StreamBody`, `ChunkTx` və yazma başlığı maneəsi.
- `src/h1/`: HTTP/1.1 bağlantısı və başlıq görünüşü; çərçivələmə qrammatikası, sahələrin bölünməsi və chunked kodun açılması `hio_http1`-dən götürülüb, `scan.rs` yalnız serverə xas xüsusiyyətləri saxlayır.
- `src/h2/`: HTTP/2 bağlantısı və axın cədvəli; `conn/` bölməsi paylama, çərçivələr, həyat dövrü, pompa və vəziyyət üzrə bölünür.
- `src/h3/`: HTTP/3 başlıq görünüşü və yazma korutini.

## Sıxışdırma

`compress` xüsusiyyəti standart olaraq aktivləşdirilmişdir. Hər bir cavab üçün `Accept-Encoding` əsasında server tərəfindən `zstd`, `br` və `gzip` arasında bir kodlaşdırma razılaşdırılır; `min_len`-dən kiçik cavablar, artıq kodlaşdırılmış cavablar, diapazon cavabları, özləri artıq sıxılmış formatda olan media növləri və `no_compress` işarələnmiş cavablar şifrələnməmiş halda saxlanılır. Cavab məzmun razılaşdırmasına daxil olursa (bağlanmayıbsa, üstünlük siyahısı boş deyilsə, `min_len`-ə çatıbsa və vəziyyəti ilə media növü kodlaşdırıla bilirsə), sorğunun kodlaşdırma bildirməsindən və ya serverin dəstəklədiyi kodlaşdırmaya uyğun gəlməsindən asılı olmayaraq `Vary: Accept-Encoding` əlavə edilir; `min_len`-dən kiçik, kodlaşdırıla bilməyən media növləri, `no_compress` və `disabled()` hallarında bu sahə yazılmır. Real sıxışdırma zamanı güclü `ETag` zəiflədilir.

`CompressLayer` yalnız müəyyən bir alt ağacın strategiyasını dəyişir: `CompressCfg::disabled()` sıxışdırmanı bağlayır və `Vary: Accept-Encoding` göndərilməsini dayandırır; `min_len`, `pref_li` və kodlaşdırma parametrləri server konfiqurasiyasını əvəz edir. `with_stack` xüsusi `CodecStack` quraşdırır; bu qat müvafiq kodlaşdırmanı razılaşdırır, buferlənmiş və axınla cavabları özü kodlaşdırır, eyni zamanda güclü `ETag`-ı zəiflədir və cavabı işarələyir; yazma xəttində artıq kodlaşdırma aşkar edildikdə ikinci dəfə sıxışdırma aparılmır; müştəri həmin kodlaşdırmanı qəbul etmədikdə və cavab şifrələnməmiş halda saxlandığında belə `Vary: Accept-Encoding` yazılır. Gecikdirilmiş başlıqlar buraxılmamışdan əvvəl vəziyyət və başlıqlar yenidən dəyişdirilə bilər, buna görə xüsusi kodlaşdırma onları olduğu kimi ötürür: `Content-Encoding` və `Vary` yazılmır, `ETag` zəiflədilmir.

Buferlənmiş cavab bütövlükdə sıxılır; sıxıldıqdan sonra daha kiçik olmasa, orijinal mətnə qayıdılır. Axınla cavablar üçün hər blok alındıqda kanal boşaldılır, kodlayıcı işə salınır və dərhal yazılır; kiçik bloklar daxili blok buferinin dolmasını gözləmir. Gecikdirilmiş başlıqlı axın göndərən tərəfdə tam bağlandıqda bütöv blok halına gətirilir və dəqiq `Content-Length` yazılır.

`Content-Encoding` başlığı olan sorğu bədənləri `Ctx::body()`-yə daxil olmadan əvvəl deşifr edilir. Ən çox iki qat qəbul edilir və tərs sırayla deşifr edilir; elan olunan pəncərə 8 MiB-dən, deşifr edilmiş çıxış isə `SrvCfg::max_body_len`-dən çox olmamalıdır. Məlul olmayan və ya çoxlu səviyyədə iç-içə kodlaşdırmalar `415` qaytarır, limitdən artıq genişlənmə `413`, zədələnmiş çərçivələr isə `400` qaytarır; HTTP/1.1-də xəta baş verdikdə bağlantı bağlanır, HTTP/2 və HTTP/3-də isə yalnız cari axın sıfırlanır.

## TLS

`tls` xüsusiyyəti aktivləşdirildikdə `hio_tls::TlsAcceptor` `Server::with_tls` funksiyasına ötürülür. Aktivləşdirilmədikdə TLS asılılığı əlavə edilmir.

## HTTP/2

`h2` xüsusiyyəti aktivləşdirilir. Standart quruluşda yenə yalnız HTTP/1.1 daxildir; aktivləşdirilmədikdə heç bir asılılıq əlavə edilmir.

TLS bağlantıları ALPN əsasında paylanır: `h2` razılaşdırıldıqda HTTP/2 bağlantısına, `http/1.1` razılaşdırıldıqda və ya protokol razılaşdırılmadıqda HTTP/1.1 bağlantısına keçilir; digər protokollar isə dərhal bağlanır. Server dəstəklənən protokollar siyahısını daxili sabitlərlə elan edir:

```rust
// rustls server konfiqurasiyası bu serverin dəstəklədiyi ALPN protokollarını sadalayır.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Şifrələnməmiş bağlantılar HTTP/2 bağlantı prefiksini yoxlayır, bayt-bayt müqayisə aparır və ilk uyğunsuzluqda dayanır. Buna görə qısa HTTP/1.1 sorğuları sonrakı baytları gözləmədən HTTP/1.1 ayırdedicisinə ötürülür; yoxlama zamanı oxunan baytlar həmin ayırdediciyə olduğu kimi təkrar ötürülür.

HTTP/2 sorğusunda emal funksiyası `Version::Http2` oxuduqda eyni `Ctx`, `Router`, `Response`, `StreamBody` və `ChunkTx` dəstindən istifadə etməyə davam edir. Tamponlanmış cavab bir `HEADERS` çərçivəsi və axın nəzarəti ilə məhdudlaşdırılan `DATA` çərçivələri şəklində kodlaşdırılır; axınlı cavab başlıq göndərilməzdən əvvəl gecikdirilmiş başlıq maneəsinə riayət edir, sonra qarşı tərəfin çərçivə ölçüsünə və həm bağlantı, həm də axın səviyyəsindəki göndərmə pəncərələrinə uyğun olaraq hər məlumat blokunu bölür. Qarşı tərəf `RST_STREAM` göndərdikdə həmin axın dərhal dayandırılır və biznes tərəfinin növbəti `ChunkTx::send` çağırışı `StreamClosed` qaytarır. `SrvCfg::with_max_stream_limit` xaricə elan edilən eyni vaxtda icra oluna bilən axınların maksimum sayını təyin edir.

Dayandırma zamanı bağlantı ilk rədd edilmiş axın nömrəsini ehtiva edən `GOAWAY` göndərir, yeni axınları rədd edir və qəbul edilmiş axınlara başa çatana qədər gözləyir. Axın cədvəli boşaldıldıqdan və ya göndərmə pəncərəsinin müddəti bitdikdən sonra bağlantı bağlanır.

## HTTP/3

`h3` xüsusiyyəti aktivləşdirildikdə QUIC ötürülməsi və HTTP/3 protokol yığınına qoşulmaq mümkündür; aktivləşdirilmədikdə quruluşa heç bir HTTP/3 və ya QUIC kodu daxil edilmir.

`Server::serve_h3` TCP dinləyicisi ilə eyni ünvanda UDP soketi bağlayır və hər iki ötürülməni eyni vaxtda idarə edir. HTTP/1.1 və HTTP/2 bağlantıları TCP, QUIC bağlantıları isə UDP üzərindən keçir və HTTP/3 sorğu axınlarına çevrilir. Hər iki ötürülmə eyni `Router`, eyni dayandırma açarı, eləcə də eyni `Ctx`, `Response`, `StreamBody` və `ChunkTx` dəstindən istifadə edir: emal funksiyası `Version::Http3` oxuduqda qalan davranış HTTP/1.1 və HTTP/2 ilə tam eynidir. Gecikdirilmiş cavab başlıqları və axınlı cavab gövdələri üçün eyni yazma başlığı maneəsi və ləğv semantikasından istifadə olunur.

Dövrələrdən hər hansı biri başa çatdıqda `serve_h3` digər ötürülmələri dayandırır və sonlanmaya səbəb olan xətanı qaytarır. Normal dayandırma və QUIC boşalması tamamlandıqda `Ok` qaytarılır.

QUIC-in TLS konfiqurasiyası mütləq `hio_h3::ALPN_H3`-ü daxil etməlidir. Müştəri `Alt-Svc` vasitəsilə ucu nöqtəni öyrəndikdən sonra eyni portla UDP bağlantısı qurur.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` və `Response::with_alt_svc` HTTP/1.1, HTTP/2 və HTTP/3 cavablarına `Alt-Svc: h3=":PORT"; ma=86400` əlavə edir. Cavabda artıq `alt-svc` sahəsi varsa, əvvəlki dəyər saxlanılır; port 0 olduqda isə bu sahə nəzərə alınmır. QUIC-i əks-proksi sonlandırırsa, proksinin öz portu ötürülə bilər.

Müştəri cavab axınına `STOP_SENDING` göndərdikdə HTTP/3 yazma korutini dərhal oyadılır. Yazma korutini cavab gövdəsinin qəbul edicisini atır və biznes tərəfinin növbəti `ChunkTx::send` çağırışı dərhal `StreamClosed` qaytarır; beləliklə, axınlı RPC generatoru heç vaxt tamamlanmayacaq sorğuya gözləməli olmur.

İsti yenidən başladılma zamanı QUIC ucu nöqtəsi serverin göndərdiyi DCID-ə nəsil və nüvə nömrələrini daxil edir. eBPF `SK_REUSEPORT` proqramı köhnə nəslin qısa başlıqlı paketlərini onların açarlarına sahib soketə qaytarır, yeni Initial paketlər isə cari nəslə uyğun yönləndirilir. Dayandırma açarı işə salındıqdan sonra köhnə ucu nöqtə ilk rədd edilmiş axın nömrəsini ehtiva edən `GOAWAY` göndərir, yeni sorğuları rədd edir, qəbul edilmiş bütün axınlara xidmət etməyə davam edir və boşaldıldıqdan sonra çıxış edir.
