# hio_srv

សេវាកម្ម HTTP របស់ hio ផ្តល់ HTTP/1.1 ជាលំនាំដើម ហើយអាចបើក HTTP/2 និង HTTP/3 តាមរយៈលក្ខណៈពិសេស។

ក្បាលសំណើត្រូវបានវិភាគនៅនឹងកន្លែងក្នុងបង្អួចអាន ខណៈការកំណត់ផ្លូវ និងមេដ្យវែរត្រូវបានរួមបញ្ចូលជាប្រភេទជំនួយនៅពេលកុំផ្លាយ។ ការឆ្លើយតបគាំទ្រទាំងការបម្រុងមួយដង និងការផ្ញើតាមលំហូរ។ ការតភ្ជាប់នីមួយៗស្ថិតនៅលើស្នូលដែលបានទទួលវា ហើយក្នុងផ្លូវសំណើមិនមាន `Arc` ចង្កោម វត្ថុ `dyn` ឬ future ដែលត្រូវបានបង្កប់ទេ។

## លក្ខណៈពិសេសស្នូល

- ការវិភាគក្បាលសំណើដោយគ្មានការចម្លង៖ ឈ្មោះវាល និងតម្លៃសុទ្ធតែជាចន្លោះបាយត្រនៅក្នុងបង្អួចអាន ដោយមិនចម្លងទៅជា `String`។ ការស្កេន SIMD តារាង token RFC 9110 និងការដោះស្រាយ chunked មកពី `hio_http1` ដែលចែករំលែកស្នូលសុវត្ថិភាពតែមួយជាមួយកម្មវិធីភាគីក្រាហ្វ។
- ការការពារការលួចបញ្ចូលសំណើយ៉ាងតឹងរ៉ឹង៖ បដិសេធការមានទាំង `Content-Length` និង `Transfer-Encoding` ជាមួយគ្នា ការកំណត់ប្រវែងដដែលៗ obs-fold និងតួអក្សរគ្រប់គ្រង ព្រមទាំងដាក់កម្រិតទំហំក្បាលសំណើ និងចំនួនវាល។
- គាំទ្រខ្លួនសំណើទទេ ខ្លួនសំណើ `Content-Length` និង `Transfer-Encoding: chunked` ដោយដោះស្រាយទាំងអស់ទៅជា `LocalBuf`។
- `H1Conn` អាចអានខ្លួនសំណើទៅក្នុង `LocalBuf` មួយ ឬផលិតជាបន្ទះៗក៏បាន។ ផ្លូវរបស់ `Router` នឹងប្រមូលខ្លួនសំណើឱ្យបានពេញលេញមុនការចែកចាយ ដូច្នេះអនុគមន៍ដំណើរការតែងតែទទួលបានខ្លឹមសារពេញលេញ។
- ការឆ្លើយតបគាំទ្រទាំងការបម្រុងមួយដង និងការផ្ញើតាមលំហូរជាបន្ទះៗ ដោយដៃចាប់ការផ្ញើតាមលំហូរគឺ `ChunkTx`។
- បើកការបង្រួមទិន្នន័យឆ្លើយតបតាមលំហាត់ (`zstd` > `br` > `gzip`) ដែល HTTP/1.1 HTTP/2 និង HTTP/3 ប្រើសំណូមព្យសម្រេចចិត្តរួមគ្នា ប្រើកូដឈីកវិញតាមខណ្ឌ បន្ថែម `Vary: Accept-Encoding` ដោយស្វ័យប្រវត្តិ បន្ថយ `ETag` ខ្លាំង ហើយការឆ្លើយតបបែបរលត់បញ្ចេញភ្លាមៗ។
- ដោសារខ្លាចខ្លះសំណាងដែលមាន `Content-Encoding` ដោយស្វ័យប្រវត្តិ ប្រើផ្ទាំង 8 MiB និង `SrvCfg::max_body_len` ជាព្យាករណ៍ទំនាក់ទំនង បើបរាជ័យ ផ្ដល់ `415` `413` ឬ `400` គ្រប់ចម្អាត។
- `StreamBody::deferred` និង `ChunkTx::write_head` គាំទ្រការពន្យារការបញ្ចេញក្បាលឆ្លើយតប ខណៈ `ChunkTx::release_head` ប្រភេទស៊ីនគ្រូនត្រូវបានផ្តល់ជូន `Drop` guard ដោយប្រើ។ ទាំងពីរអាចអនុវត្តរបាំងការសរសេរក្បាលនៅកម្រិតខាងលើ។
- បើការសរសេរទំនាក់ទំនងបរាជ័យ បិទបំពង់ភ្លាមៗ ការផ្ញើ `ChunkTx` រាយការណ៍ខុសភ្លាម ហើយ `ChunkTx::closed` អាចផ្អាករង់ការជិតបិទខាងសរសេរ ដើម្បីមិនអនុវត្តកិច្ចការឆ្ងាយទាន់ពេល។
- តាមរយៈ `StreamBody::on_done` និង `Response::on_stream_done` ចុះឈ្មោះកម្មវិធីត្រឡប់ពេលរលត់បញ្ចប់ ទទួលស្ថានភាពចុងក្រោយ ចំនួនបៃបានសរសេរ និង `StreamOutcome` ពេលរលត់បញ្ចប់ត្រឹមត្រូវ ខាងម្ខាងផ្អាក ឬខុសការសរសេរ បើចុះឈ្មោះច្រើនដង អនុវត្តជាខ្សែតាមលំដាប់។
- ខាងម្ខាងសេវាកម្ម តាមរយៈគោលដៅក្របខ័ណ្ឌ `hio_srv::conn` ចាត់ទុកការដៃកម្រិតទំនាក់ទំនង ការអានខ្នើងកំណត់សម័យ និងខុសក្របមាតិកាបញ្ជា។
- `Router` ប្រភេទជំនួយគាំទ្រ `route` `get` `post` `put` `delete` `patch` `head` `nest` `merge` និង `layer`។
- លក្ខណៈពិសេស `tls` ជាជម្រើស ដែលបញ្ចប់ការស្វាគមន៍ភាគីសេវាកម្មដោយផ្អែកលើ `hio_tls`។
- លក្ខណៈពិសេស `h2` ជាជម្រើស ផ្តល់សេវាកម្ម HTTP/2៖ HPACK លំហូរមេឡូផ្លិក ការគ្រប់គ្រងចរាចរណ៍ ការវិភាគ `PRIORITY` `PING` `RST_STREAM` និង `GOAWAY`។
- លក្ខណៈពិសេស `h3` ជាជម្រើស ផ្តល់សេវាកម្ម HTTP/3 ដោយផ្អែកលើ `hio_quic`៖ ហ្វ្រេម RFC 9114 QPACK RFC 9204 ការស្តាប់ពហុស្តេក TCP និង UDP នៅលើច្រកតែមួយ ព្រមទាំងការរកឃើញ `Alt-Svc`។ នៅពេលបិទលក្ខណៈពិសេសនេះ មិនមានកូដ HTTP/3 ឬ QUIC ណាមួយត្រូវបានកុំផ្លាយទេ។
- ការតភ្ជាប់ TLS ត្រូវបានចែកចាយតាម ALPN។ សម្រាប់ការតភ្ជាប់អត្ថបទសាមញ្ញ វាពិនិត្យមើល preface ការតភ្ជាប់ h2c ជាមុនសិន ហើយសំណើ HTTP/1.1 អាចត្រូវបានបញ្ជូនទៅកាន់កម្មវិធីវិភាគ HTTP/1.1 ដោយមិនចាំបាច់រង់ចាំ preface ទេ។
- ការឆ្លើយតបតាមលំហូររបស់ HTTP/2 នៅតែប្រើ `ChunkTx` និងរបាំងក្បាលពន្យារ ព្រមទាំងការបញ្ច្រាសសម្ពាធដោយការគ្រប់គ្រងចរាចរណ៍។ នៅពេលភាគីផ្ទៃឈានមុខក្នុងការបញ្ចូលឡើងវិញបិទលំហូរ ភាគីអាជីវកម្មត្រូវបានបញ្ឈប់ភ្លាមៗ។
- ប្រើដៃចាប់ Ctrl+C/SIGTERM ដែលផ្តល់ដោយ `hio_signal::ShutdownFlag` និង `watch_ctrl_c` ដើម្បីបិទប្រព័ន្ធដោយស្រស់ស្រាយ ដោយរង់ចាំឱ្យការតភ្ជាប់ដែលកំពុងដំណើរការបញ្ចប់ក្នុងបង្អួចបញ្ចេញ។

## ការប្រើប្រាស់

ឧទាហរណ៍ខាងក្រោមត្រូវនឹង `examples/hello.rs`។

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

crate នេះផ្តល់តែ `Server::on` និង `Server::with_listener` ដែលដំណើរការដោយការទទួលយ៉ាងច្បាស់ប៉ុណ្ណោះ។ `bind` និង `with_ctrl_c` ដែលទាញយក runtime បច្ចុប្បន្នដោយស្វ័យប្រវត្តិ ត្រូវបានផ្តល់ដោយផ្ទាំង [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) ដើម្បីជៀសវាងការពឹងផ្អែកបញ្ច្រាសពីកញ្ចប់ពិធីការទៅលើផ្ទាំង។

## ចំណុចប្រទាក់

- `Router`៖ `new` `with_state` `route` `get` `post` `put` `delete` `patch` `head` `nest` `merge` និង `layer`។
- `Server`៖ `on` `with_listener` `cfg` `with_shutdown_flag` `with_alt_svc` `with_tls` `local_addr` `serve` និង `serve_h3`។
- `H3Cfg`៖ `new` `with_qpack`។ ប៉ារ៉ាម៉ែត្រ QUIC endpoint និងតារាង QPACK សម្រាប់ `serve_h3` ខណៈដែនកំណត់ការតភ្ជាប់ និងពេលវេលារង់ចាំត្រូវបានយកពី `SrvCfg`។
- `Response`៖ `new` `ok` `text` `from_vec` `header` `set_cookie` `with_alt_svc` `stream` `stream_deferred` `no_compress` `on_stream_done`។
- `CompressCfg`៖ `new` `disabled` `with_enabled` `with_min_len` `with_pref_li` `with_stream_batch_max` `with_req_decompress` `with_zstd` `with_br` `with_gzip` តាមរយៈ `SrvCfg::with_compress` ដំឡើង។
- `CompressLayer`៖ `new` `with_cfg` `with_stack` ដំណាក់កាលគោលការណ៍បង្រួមកម្រិតផ្លូវ អាចគ្របដណ្តប់ការកំណត់បង្រួមរបស់ដើមរងមួយ ក៏អាចភ្ជាប់ `CodecStack` ថេរដែលមាន `Codec` កំណត់ស្រឡះផង។
- `StreamBody`、`ChunkTx` និង callback បញ្ចប់៖ `channel`、`deferred`、`on_done`、`send`、`try_send`、`write_head`、`release_head`、`closed`; មុនការផ្ញើ header យឺត អាចហៅ `header`、`set_cookie` និង `set_status` បាននៅដដែល ពេល stream បញ្ចប់ នឹងបញ្ជូន `StreamDone` និង `StreamOutcome` ទៅ callback។
- `Layer` និង `Service`៖ សញ្ញាសម្គាល់មេដ្យវែរ ដែលវេចខ្ចប់សេវាកម្មខាងក្នុងតាមតម្លៃ។
- `Ctx`៖ `peer` `method` `path` `query` `body` `header` `state` `param` និង `attr`។
- `SrvCfg`៖ ខ្នាតបរិមាណ header ទំនើប និង body ទំនើប, ការតភ្ជាប់បន្ត, timeout អានតែម្តង, budget សរុបនៃ header, ជួរ drain, `with_max_stream_limit` និង `with_compress`; `with_head_timeout` កំណត់ `head_timeout` budget សរុបនៃ header ដែលត្រូវតម្រាបទាំង TLS handshake, ការសង្កេត HTTP/2 ដែលមានពិបាក, ការប្រកាស preface បន្ទាប់ពី handshake, ព្រមទាំងពី byte ទី១ របស់ header ទៅ header ទំនើបទាំងអស់, HTTP/3 មួយ request header ក៏ត្រូវតម្រាបដោយ budget ដូចគ្នា; ការរង់ចាំ keep-alive លើ connection ដែលបានបង្កើតរួចហើយ ត្រូវតម្រាបដោយ `read_timeout` តែមួយគត់។
## រចនាសម្ព័ន្ធផ្ទាំង

- `src/server.rs`៖ ការភ្ជាប់ `Server` ការស្តាប់ ការបិទប្រព័ន្ធដោយស្រស់ស្រាយ និងការចែកចាយពិធីការ។
- `src/router.rs` `src/layer.rs`៖ ការកំណត់ផ្លូវប្រភេទជំនួយ ការត្រូវគ្នាវិធីសាស្ត្រ និងស្រទាប់មេដ្យវែរ។
- `src/ctx.rs`、`src/body.rs`、`src/http.rs`៖ ប្រភេទរួមដូចជាបរិបទសំណើ ខ្លឹមសារសំណើ និងកំណែ HTTP។
- `src/compress.rs`、`src/compress_layer.rs`៖ ការសម្រេចចិត្ត compression, មូលដ្ឋាន encoder និង strategy layer កម្រិត route។
- `src/response.rs`、`src/write.rs`៖ ឆ្លើយតបបម្រុង `StreamBody` `ChunkTx` និងរបាំងសរសេរមេក។
- `src/h1/`៖ ការតភ្ជាប់ HTTP/1.1 និងទិដ្ឋភាពមេក; វេយ្យាករណ៍បំបែកក្រឡា ការបំបែកវាល និងការស្ទូត chunked មកពី `hio_http1` ខណៈ `scan.rs` រក្សាទុកតែការកែសម្រួលសម្រាប់ភាគីមេធ្មើប៉ុណ្ណោះ។
- `src/h2/`៖ ការតភ្ជាប់ HTTP/2 និងតារាងស្ទ្រីម `conn/` ត្រូវបានបែងចែកតាមការបំរិត ក្រឡា វដ្តជីវិត ប៉ម និងស្ថានភាព។
- `src/h3/`៖ ទិដ្ឋភាពមេក HTTP/3 និងកូរ៉ូទីនសរសេរ។

## ការបង្រួម

លក្ខណៈ `compress` បើកដោយលំនាំដើម។ សម្រាប់ជុំនិទានមួយម្តង យកតាម `Accept-Encoding` ដែលជ្រើសរើសដោយលំនាំដើម គឺ `zstd`、`br`、`gzip`; ជុំនិទានតូចជាង `min_len`, មាន encoding រួចហើយ, ជុំនិទាន range, media type ដែលមិនត្រូវការ compression, និងជុំនិទានដែលបញ្ជាក់ `no_compress` រក្សាជា plain text។ បើជុំនិទានចូល content negotiation (មិនបានបិទ, preference table មិនទទេ, ដល់ `min_len`, status និង media type អាច compression) មិនថា request បានប្រកាស coding ដែល server គាំទ្រទេ សុទ្ធតែមាន `Vary: Accept-Encoding`; តូចជាង `min_len`, media type មិនអាច compression, `no_compress` និង `disabled()` មិនសរសេរ field នេះ។ ពេល compression ជាក់ស្តែង strong `ETag` ត្រូវបានរំលង។

`CompressLayer` ផ្លាស់ប្តូរ strategy ឆ្នើង subtree នីមួយៗ៖ `CompressCfg::disabled()` បិទ compression ហើយមិនបញ្ជូន `Vary: Accept-Encoding` ទៀតទេ, `min_len`、`pref_li` និង coding parameters ឯកទេសក្រដាស server កំណត់។ `with_stack` ភ្ជាប់ `CodecStack` ផ្ទាល់ខ្លួន, layer នេះជ្រើសរើស coding ដែលត្រូវគ្នា ហើយ compression buffer និង streaming response ផ្ទាល់ខ្លួន, ព្រមទាំងរំលង strong `ETag` ហើយបញ្ជាក់ response, ពេល write pipeline ឃើញ coding ដែលមានរួចហើយ គឺរំលង មិន compression ទ្វេរៗ; បើ client មិនទទួល coding នេះ និងរក្សា plain text ទេ នៅតែសរសេរ `Vary: Accept-Encoding`។ Header យឺតមុន release អាចកែ status និង headers បាន នោះ coding ផ្ទាល់ខ្លួនដំណើរការដូចដើម៖ មិនសរសេរ `Content-Encoding`, មិនសរសេរ `Vary`, មិនរំលង `ETag`។

Buffered response គឺ compression ជាតំបូរ, បើ compression មិនតូចជាង ដើម មិនប្រើដើមទេ។ Streaming response រាល់ពេលទទួល chunk មួយ កាត់ channel, flush encoder ហើយ write ភ្លាម, small chunks មិនចាំបាច់រង់ចាំ internal block buffer ពេញ; deferred header stream ពេល sender បានបិទទាំងអស់រួចហើយ បញ្ចូលជាតំបូរ, ហើយ write `Content-Length` ត្រឹមត្រូវ។

Request body ដែលមាន `Content-Encoding` ត្រូវបាន decompose មុនចូល `Ctx::body()`។ ទទួលបានរាល់ layer ពីរ, decompose តាមលំដាប់ច្រាស, declared window មិនលើស 8 MiB, decompose output មិនលើស `SrvCfg::max_body_len`។ Coding មិនស្គាល់ឬ layer ច្រើនពេក បង្វិញ `415`, លើស បង្វិញ `413`, frame ខូច បង្វិញ `400`; HTTP/1.1 ពេលមានកំហុស បិទ connection, HTTP/2 និង HTTP/3 ទំនេរ stream បច្ចុប្បន្ន។

## TLS

បន្ទាប់ពីបើកលក្ខណៈ `tls` ផ្ទេរ `hio_tls::TlsAcceptor` ទៅ `Server::with_tls`។ បើមិនបើកទេ មិនបញ្ចូលភាពអាស្រ័យ TLS ទេ។

## HTTP/2

បើកលក្ខណៈ `h2`។ ការកសាងស្តង់ដារនៅតែមានតែ HTTP/1.1 ហើយបើមិនបើកទេ មិនបន្ថែមភាពអាស្រ័យណាមួយទេ។

ការតភ្ជាប់ TLS ត្រូវបានបំរិតតាម ALPN៖ បើសន្យា `h2` ចូលក្នុងការតភ្ជាប់ HTTP/2 បើសន្យា `http/1.1` ឬមិនសន្យាពិធីការណាមួយ ចូលក្នុង HTTP/1.1 ពិធីការផ្សេងទៀតបិទភ្លាម។ ភាគីមេធ្មើប្រើថេរក្នុងស្រុកដើម្បីប្រកាសបញ្ជីពិធីការដែលគាំទ្រ៖

```rust
// ការកំណត់ភាគីមេធ្មើ rustls រាយបញ្ជីពិធីការ ALPN ដែលសេវានេះគាំទ្រ។
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

ការតភ្ជាប់អត្ថបទសាមញ្ញនឹងរុករកប្រាវពីរមុខនៃការតភ្ជាប់ HTTP/2 ដោយប្រៀបធៀបមួយបៃតងម្តង ហើយឈប់នៅទីតាំងដំបូងដែលមិនត្រូវគ្នា ដូច្នេះសំណើ HTTP/1.1 ខ្លីៗមិនចាំបាច់រង់ចាំបៃតងបន្តទៀត អាចបញ្ជូនទៅកម្មវិធីវិភាគ HTTP/1.1 ភ្លាមៗ; បៃតងដែលអានក្នុងអំឡុងរុករកនឹងត្រូវបានបញ្ចាំងត្រឡប់ទៅកម្មវិធីវិភាគនោះដោយគ្មានការកែប្រែ។

អនុគមន៍ដំណើរការអានឃើញ `Version::Http2` នៅក្នុងសំណើ HTTP/2 ហើយបន្តប្រើ `Ctx` `Router` `Response` `StreamBody` និង `ChunkTx` ដូចគ្នា។ ឆ្លើយតបបម្រុងត្រូវបានកូដជាក្រឡា `HEADERS` មួយ និងក្រឡា `DATA` ដែលរងការកំណត់ដោយការគ្រប់គ្រងស្ទ្រីម; ឆ្លើយតបបែបស្ទ្រីមមុនផ្ញើមេកគោរពរបាំងពន្យារមេក រួចបំបែកប្លុកទិន្នន័យនីមួយៗតាមទំហំក្រឡារបស់ភាគីម្ខាងទៀត និងបង្អួចផ្ញើកម្រិតការតភ្ជាប់ និងស្ទ្រីម នៅពេលភាគីម្ខាងទៀតផ្ញើ `RST_STREAM` ស្ទ្រីមនោះត្រូវបានបញ្ឈប់ភ្លាមៗ ហើយការហៅ `ChunkTx::send` លើកក្រោយពីខាងអនុវត្តន៍ប្រគល់ `StreamClosed`។ `SrvCfg::with_max_stream_limit` កំណត់ដែនខាងលើនៃស្ទ្រីមស្របគ្នាដែលប្រកាសទៅខាងក្រៅ។

នៅពេលបិទសេវា ការតភ្ជាប់ផ្ញើ `GOAWAY` ដែលមានលេខស្ទ្រីមដំបូងដែលត្រូវបានបដិសេធដើម បដិសេធស្ទ្រីមថ្មី ហើយរង់ចាំឱ្យស្ទ្រីមដែលបានទទួលរួចបញ្ចប់; បន្ទាប់ពីតារាងស្ទ្រីមត្រូវបានលុបស្អាត ឬបង្អួចបញ្ចូលឱ្យអស់កម្លាំង ការតភ្ជាប់ត្រូវបានបិទ។

## HTTP/3

ការបើកលក្ខណៈ `h3` អនុញ្ញាតឱ្យតភ្ជាប់ទៅការផ្ទេរ QUIC និងស្តេកពិធីការ HTTP/3; បើមិនបើកទេ ការកសាងមិនមានកូដ HTTP/3 ឬ QUIC ណាមួយទេ។

`Server::serve_h3` ភ្ជាប់សូកែត UDP នៅលើអាសយដ្ឋានដូចគ្នានឹងការស្តាប់ TCP ហើយបើកបរការផ្ទេរទាំងពីរស្របគ្នា។ ការតភ្ជាប់ HTTP/1.1 និង HTTP/2 ប្រើ TCP ខណៈការតភ្ជាប់ QUIC ប្រើ UDP ហើយបម្លែងទៅជាស្ទ្រីមសំណើ HTTP/3។ ការផ្ទេរទាំងពីរចែករំលែក `Router` ដូចគ្នា ស្វីចបិទសេវាដូចគ្នា និង `Ctx` `Response` `StreamBody` និង `ChunkTx` ដូចគ្នា៖ អនុគមន៍ដំណើរការអានឃើញ `Version::Http3` ឥរិយាបថដែលនៅសល់ដូចគ្នាទាំងស្រុងនឹង HTTP/1.1 និង HTTP/2។ មេកឆ្លើយតបពន្យារ និងខ្លឹមសារឆ្លើយតបបែបស្ទ្រីមប្រើរបាំងសរសេរមេក និងសេម៉ង់ទិកលុបចោលដូចគ្នា។

នៅពេលវដ្តណាមួយបញ្ចប់ `serve_h3` នឹងបញ្ឈប់ការផ្ទេរដែលនៅសល់ ហើយប្រគល់កំហុសដែលបណ្តាលឱ្យបញ្ចប់ត្រឡប់មកវិញ។ ការបិទសេវាធម្មតា និងការបញ្ចូល QUIC ឱ្យអស់កម្លាំងប្រគល់ `Ok` ត្រឡប់មកវិញ។

ការកំណត់ TLS របស់ QUIC ត្រូវតែរាយបញ្ជី `hio_h3::ALPN_H3`។ បន្ទាប់ពីក្លាយនឹងដឹងចុងបញ្ចូនតាមរយៈ `Alt-Svc` វានឹងប្រើ UDP ដើម្បីតភ្ជាប់ទៅត្រង់ព័រតែមួយ។

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` និង `Response::with_alt_svc` នឹងបន្ថែម `Alt-Svc: h3=":PORT"; ma=86400` ទៅឆ្លើយតប HTTP/1.1 HTTP/2 និង HTTP/3។ បើឆ្លើយតបមានវាល `alt-svc` រួចហើយ តម្លៃដើមត្រូវបានរក្សាទុក ហើយបើព័រស្មើសូន្យ ត្រូវបានគេចវេះ។ ប្រសិនបើផ្លូវកាត់បិទ QUIC គ្រាន់តែបញ្ជូនព័ររបស់ផ្លូវកាត់ខ្លួនឯងមកក៏បាន។

នៅពេលក្លាយនឹងផ្ញើ `STOP_SENDING` ទៅស្ទ្រីមឆ្លើយតប កូរ៉ូទីនសរសេរ HTTP/3 នឹងត្រូវបានបំផុសភ្លាមៗ។ កូរ៉ូទីនសរសេរនោះបោះបង់ភាគីទទួលខ្លឹមសារឆ្លើយតប ហើយការហៅ `ChunkTx::send` លើកក្រោយពីខាងអនុវត្តន៍ប្រគល់ `StreamClosed` ភ្លាមៗ ដូច្នេះកម្មវិធីបង្កើត RPC បែបស្ទ្រីមមិនចាំបាច់រង់ចាំសំណើដែលមិនអាចបញ្ចប់ឡើយ។

ក្នុងអំឡុងពេលបើកឡើងវិញក្តៅ ចុងបញ្ចែង QUIC បញ្ចូលជំនាន់ និងលេខស្នូលក្នុង DCID ដែលភាគីមេធ្មើផ្តល់។ កម្មវិធី eBPF `SK_REUSEPORT` បញ្ជូនវគ្គសារមេកខ្លីៗពីជំនាន់ចាស់ត្រឡប់ទៅសូកែតដែលកាន់សោសម្ងាត់របស់វា ខណៈវគ្គសារ Initial ថ្មីៗតាមជំនាន់បច្ចុប្បន្ន។ បន្ទាប់ពីស្វីចបិទសេវាត្រូវបានបញ្ចុះ ចុងបញ្ចែងចាស់ផ្ញើ `GOAWAY` ដោយប្រើលេខស្ទ្រីមដំបូងដែលត្រូវបានបដិសេធដើម បដិសេធសំណើថ្មី ហើយបន្តបម្រើស្ទ្រីមទាំងអស់ដែលបានទទួលរួច រួចចេញបន្ទាប់ពីចុងបញ្ចែងបានបញ្ចូលឱ្យអស់កម្លាំង។
