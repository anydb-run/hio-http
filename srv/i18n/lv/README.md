# hio_srv

hio HTTP serveris pēc noklusējuma nodrošina HTTP/1.1, un, iespējojot atbilstošās funkcijas, to var paplašināt līdz HTTP/2 un HTTP/3.

Pieprasījuma galvenes tiek parsētas tieši lasīšanas logā, maršrutēšana un starpārstekas kompilācijas laikā tiek apvienotas ģeneriskā tipā, atbildes var tikt nosūtītas vienā buferī vai straumē. Katrs savienojums paliek tajā pašā procesora kodolā, kas to pieņēma, un pieprasījuma ceļā nav `Arc`, slēdzeņu, `dyn` objektu vai iepakotu future.

## Galvenās funkcijas

- Nulle kopiju pieprasījuma galveņu parsēšana: lauku nosaukumi un vērtības ir baistu diapazoni lasīšanas logā, netiek kopēti tipa `String`; SIMD skenēšana, RFC 9110 tokenu tabula un chunked dekodēšana nāk no `hio_http1` un koplieto ar klientu to pašu drošības kodolu.
- Stingra pieprasījumu kontrabandas novēršana: tiek noraidīta `Content-Length` un `Transfer-Encoding` vienlaicīga klātbūtne, dubultie garumi, obs-fold, kontroles simboli, kā arī tiek ierobežots pieprasījuma galveņu izmērs un lauku skaits.
- Atbalsta tukšu pieprasījuma ķermeni, `Content-Length` un `Transfer-Encoding: chunked` pieprasījuma ķermeni; visi tiek vienoti dekodēti uz `LocalBuf`.
- `H1Conn` var nolasīt pieprasījuma ķermeni vienā `LocalBuf` vai izvadīt to pa daļām; `Router` ceļš pirms izplatīšanas savāc pilnīgu pieprasījuma ķermeni, apstrādes funkcija vienmēr saņem pilnu saturu.
- Atbildes atbalsta gan vienreizēju buferizāciju, gan pa daļām straumētu izsūtīšanu; straumētās sūtīšanas rokturis ir `ChunkTx`.
- Atbildes kompresija pēc noklusējuma ir ieslēgta (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 un HTTP/3 izmanto vienu un to pašu lēmumu pieņemšanas logiku, kodētāji tiek atkārtoti izmantoti pēc kodiem, automātiski tiek pievienots `Vary: Accept-Encoding`, vājināts stingrais `ETag`, un straumētās atbildes tiek nekavējoties nosūtītas.
- Pēc noklusējuma tiek dekodēti pieprasījuma ķermeņi ar `Content-Encoding`, ievērojot divus ierobežojumus — 8 MiB logu un `SrvCfg::max_body_len`; kļūdu gadījumā tiek atgriezts attiecīgi `415`, `413` vai `400`.
- `StreamBody::deferred` un `ChunkTx::write_head` atbalsta atbildes galveņu aizkavētu izsūtīšanu; sinhronais `ChunkTx::release_head` ir paredzēts `Drop` sarga lietošanai, un abi augstākā līmenī var realizēt galveņu rakstīšanas šķēršli.
- Ja rakstīšana savienojumā neizdodas, kanāls tiek nekavējoties aizvērts, un `ChunkTx` sūtīšana uzreiz rada kļūdu; `ChunkTx::closed` var apturēt izpildi, gaidot paziņojumu par rakstīšanas gala aizvēršanu, lai savlaicīgi pārtrauktu augstākā līmeņa uzdevumus.
- Izmantojot `StreamBody::on_done` un `Response::on_stream_done`, var reģistrēt straumes pabeigšanas atgriezeniskās saites, kas straumes normālas pabeigšanas, pretējās puses pārtraukuma vai rakstīšanas kļūdas gadījumā saņem gala stāvokli, jau rakstīto baitu skaitu un `StreamOutcome`; ja reģistrētas vairākas, tās tiek izpildītas secīgi.
- Serveris ar `hio_srv::conn` žurnāla mērķi reģistrē savienojuma līmeņa saskaņošanu, galviņu parsēšanas laika pārsniegumu un protokola kadru sadalīšanas kļūdas.
- Ģeneriskais `Router` atbalsta `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` un `layer`.
- Opcionāla `tls` īpašība, kas, izmantojot `hio_tls`, pabeidz servera roku satveršanu.
- Opcionāla `h2` īpašība, kas nodrošina HTTP/2 serveri: HPACK, daudzu plūsmu multiplexēšanu, plūsmas kontroli, `PRIORITY` parsēšanu, `PING`, `RST_STREAM` un `GOAWAY`.
- Opcionāla `h3` īpašība, kas, izmantojot `hio_quic`, nodrošina HTTP/3 serveri: RFC 9114 kadrus, RFC 9204 QPACK, TCP un UDP dubultā steka klausīšanos tajā pašā portā, kā arī `Alt-Svc` atklāšanu. Izslēdzot šo īpašību, netiek kompilēts neviens HTTP/3 vai QUIC kods.
- TLS savienojumi tiek izplatīti saskaņā ar ALPN; nešifrētiem savienojumiem vispirms tiek pēts h2c savienojuma priekšvārdi, HTTP/1.1 pieprasījumus var nodot HTTP/1.1 parsētājam, negaidot priekšvārdus.
- HTTP/2 straumētās atbildes turpina izmantot `ChunkTx` un aizkavēto galveņu šķēršli, ar plūsmas kontroles pretspiedienu; ja pretējā puse atiestata plūsmu, biznesa puses darbība tiek nekavējoties apturēta.
- Izmantojot `hio_signal::ShutdownFlag` un `watch_ctrl_c` nodrošināto Ctrl+C/SIGTERM slēģi, tiek veikts elegants izslēgšanās process, gaidot, līdz darba gaitā esošie savienojumi pabeigsies iztukšošanas logā.

## Lietošana

Tālākdotais piemērs atbilst failam `examples/hello.rs`.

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

Šis crate nodrošina tikai eksplītus, pieņemšanas vadītus `Server::on` un `Server::with_listener`. Implicitās pašreizējā izpildlaika `bind` un `with_ctrl_c` metodes nodrošina fasāde [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), lai protokola pakotne neradītu apgrieztu atkarību no fasādes.

## Interfeiss

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3` QUIC galapunkta un QPACK tabulas parametri, savienojumu maksimais skaits un laika limiti vienoti ņemti no `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; tiek instalēts ar `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; maršruta līmeņa kompresijas politikas slānis, kas var pārrakstīt kompresijas konfigurāciju noteiktam apakškokam vai pievienot statisku `CodecStack`, kas sastāv no pielāgotiem `Codec`.
- `StreamBody`, `ChunkTx` un pabeigšanas atgriezeniskās saites: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; pirms aizkavēto galviņu nosūtīšanas joprojām var izmantot `header`, `set_cookie` un `set_status`, bet straumes beigās atgriezeniskajai saitei tiek nodoti `StreamDone` un `StreamOutcome`.
- `Layer` un `Service`: starpnieka līgums, kas ietver iekšējo pakalpojumu pēc vērtības.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: pieprasījuma galviņu un ķermeņa augšējās robežas, ilgstoši savienojumi, vienas lasīšanas laika pārsniegums, visu galviņu kopējais budžets, iztukšošanas logs, `with_max_stream_limit` un `with_compress`; `with_head_timeout` nosaka `head_timeout` — visu galviņu kopējo budžetu, kas atsevišķi ierobežo TLS saskaņošanu, nešifrēta HTTP/2 noskaidrošanu, prefiksu pēc saskaņošanas un laiku no pirmā galviņas baita līdz pilnam pieprasījuma galviņām; arī viena HTTP/3 pieprasījuma galviņa tiek ierobežota ar to pašu budžetu. Pēc savienojuma izveides keep-alive neaktivitātes gaidīšanu ierobežo tikai `read_timeout`.
## Failu izkārtojums

- `src/server.rs`: `Server` piesaiste, klausīšanās, elegants izslēgšanās un protokolu izplatīšana.
- `src/router.rs`, `src/layer.rs`: ģeneriskā maršrutēšana, metožu atbilstība un starpnieku slāņi.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: kopīgie tipi – lūguma konteksts, lūguma saturs un HTTP versija u. c.
- `src/compress.rs`, `src/compress_layer.rs`: kompresijas lēmumi, kodētāju pulks un maršruta līmeņa politikas slānis.
- `src/response.rs`, `src/write.rs`: buferizēta atbilde, `StreamBody`, `ChunkTx` un virsrakstu rakstīšanas barjera.
- `src/h1/`: HTTP/1.1 savienojumi un virsrakstu skats; ieražu gramatika, lauku šķelšana un chunked dekodēšana nāk no `hio_http1`, `scan.rs` satur tikai servera specifikācijas.
- `src/h2/`: HTTP/2 savienojumi un plūsmu tabula; `conn/` sadalīts pa dispečēšanu, ieradiem, dzīves ciklu, sūknī un stāvokli.
- `src/h3/`: HTTP/3 virsrakstu skats un rakstīšanas korents.

## Kompresija

Funkcionalitāte `compress` pēc noklusējuma ir ieslēgta. Katrai atbildei, pamatojoties uz `Accept-Encoding`, serveris saskaņo vienu kodējumu no saviem preferenču sarakstiem — `zstd`, `br`, `gzip`; atbildes, kas ir mazākas par `min_len`, jau kodētas, diapazona atbildes, mediju tipi, kas paši ir kompresēti formātā, kā arī atbildes ar marķieri `no_compress` tiek atstātas nekodētas. Tikai tad, ja atbilde nonāk satura saskaņošanā (nav izslēgta, preferenču saraksts nav tukšs, ir sasniegts `min_len` un statuss ar mediju tipu ir kodējams), tai tiek pievienots `Vary: Accept-Encoding` neatkarīgi no tā, vai pieprasījumā tika norādīts vai tika atrasts serverim pieejams kodējums; atbildēm, kas ir mazākas par `min_len`, nekodējami mediju tipi, `no_compress` un `disabled()` šis lauks netiek pievienots. Faktiskās kompresijas laikā stingrais `ETag` tiek vājināts.

`CompressLayer` maina tikai noteikta apakškoka politiku: `CompressCfg::disabled()` izslēdz kompresiju un vairs nesūta `Vary: Accept-Encoding`, bet `min_len`, `pref_li` un kodēšanas parametri pārraksta servera konfigurāciju. `with_stack` pievieno pielāgotu `CodecStack`, kurā šis slānis saskaņo attiecīgo kodējumu un pats kodē buferētās un straumētās atbildes, vienlaikus vājinot stingro `ETag` un marķējot atbildi; rakstīšanas caurulē, ja jau ir konstatēts kodējums, tas tiek izlaists — netiek veikta otrreizēja kompresija. Ja klients šo kodējumu neatbalsta un atbilde tiek atstāta nekodēta, `Vary: Accept-Encoding` joprojām tiek pievienots. Pirms aizkavēto galviņu atbrīvošanas joprojām var mainīt statusu un galviņas, tāpēc pielāgoti kodējumi tās pārraida nemainītas: netiek rakstīts `Content-Encoding`, netiek rakstīts `Vary` un netiek vājināts `ETag`.

Buferētās atbildes tiek kompresētas veselos blokos; ja pēc kompresijas tās nekļūst mazākas, tiek atgriezts oriģinālais saturs. Straumētām atbildēm, saņemot katru bloku, kanāls tiek iztukšots, kodētājs tiek izlaists un saturs nekavējoties nosūtīts — maziem fragmentiem nav jāgaida, līdz iekšējais bloku buferis tiek aizpildīts. Aizkavētu galviņu straumes, kad sūtītāja puse ir pilnībā aizvērta, tiek apvienotas vienā blokā, un tiek norādīts precīzs `Content-Length`.

Pieprasījuma ķermeņi ar `Content-Encoding` tiek dekodēti pirms nonākšanas `Ctx::body()`. Tiek pieņemti ne vairāk kā divi ietvaru slāņi, dekodēšana notiek pretējā secībā, deklarētais logs nedrīkst pārsniegt 8 MiB, un dekodēšanas izvade nedrīkst pārsniegt `SrvCfg::max_body_len`. Nezināms vai pārāk dziļi ietverts kodējums atgriež `415`, pārmērīga izvēršana — `413`, bojāts kadrs — `400`; HTTP/1.1 kļūdas gadījumā savienojums tiek aizvērts, savukārt HTTP/2 un HTTP/3 tiek resetēts tikai attiecīgais straumes kanāls.

## TLS

Ieslēdzot `tls` funkciju, `hio_tls::TlsAcceptor` tiek nodots `Server::with_tls`. Neieslēdzot netiek ieviestas nekādas TLS atkarības.

## HTTP/2

Ieslēdzot `h2` funkciju. Noklusējuma uzbūvē joprojām satur tikai HTTP/1.1; neieslēdzot netiek pievienotas nekādas atkarības.

TLS savienojumi tiek dispečēti pa ALPN: sarunots `h2` → HTTP/2 savienojums, sarunots `http/1.1` vai nesarunots protokols → HTTP/1.1, citi protokoli tiek uzreiz aizvērti. Serveris ar iebūvētu konstanti deklarē atbalstīto protokolu sarakstu:

```rust
// rustls servera konfigurācijā uzskaitīti ALPN protokoli, kurus atbalšo šis serviss.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Plainteksta savienojums detektē HTTP/2 savienojuma sākumu, salīdzinot bajeti pa bajetē un apstājoties pie pirmā nesakritējuma, tāpēc īss HTTP/1.1 lūgums netiek nodots HTTP/1.1 parserim, negaidot turpmākos bajetus; detektēšanas laikā nolasītie bajeti tiek atskaņoti parserim nemainīti.

Apstrādes funkcija HTTP/2 lūgumā nolasīta `Version::Http2` un tālāk izmanto to pašu `Ctx`, `Router`, `Response`, `StreamBody` un `ChunkTx`. Buferizēta atbilde tiek kodēta kā viena `HEADERS` ierade un plūsmas kontrolei pakļautas `DATA` ierades; straumes atbilde pirms virsrakstu nosūtīšanas ievēro atlikto virsrakstu barjeru, pēc tam katru datu bloku sadalīta pēc pretējās puses ieražu lieluma un divu līmeņu sūtīšanas loga (savienojums un plūsma); pretējās puses `RST_STREAM` nosūtīšanas gadījumā plūsma tiek nekavējoties pārtraukta, un biznesa līmenī nākamais `ChunkTx::send` atgriež `StreamClosed`. `SrvCfg::with_max_stream_limit` iestata publiski pieejamo vienlaicīgo plūsmu limitu.

Apstādināšanas laikā savienojums nosūta `GOAWAY` ar pirmo noraidīto plūsmas numuru, noraida jaunas plūsmas un gaida pieņemto plūsmu pabeigšanu; pēc plūsmu tabulas iztīrīšanas vai iztukšošanas loga beigu savienojums tiek aizvērts.

## HTTP/3

Ieslēdzot `h3` funkciju, tiek pievienots QUIC pārsūtījums un HTTP/3 protokola kopa; neieslēdzot uzbūvē nav nekādas HTTP/3 vai QUIC kodas.

`Server::serve_h3` tādā pašā adresē kā TCP klausīšanās piesaistītu UDP ligzdu un vienlaikus vadītu abas pārsūtīšanas. HTTP/1.1 un HTTP/2 savienojumi iet pa TCP, QUIC savienojumi pa UDP un tiek pārvērti par HTTP/3 lūgumu plūsmām. Abas pārsūtīšanas koplieto vienu un to pašu `Router`, vienu un to pašu apstādināšanas slēdzi, kā arī to pašu `Ctx`, `Response`, `StreamBody` un `ChunkTx`: apstrādes funkcija nolasīta `Version::Http3`, pārējās uzvedības pilnībā sakrīt ar HTTP/1.1 un HTTP/2. Aizkavētās atbilžu virsraksti un straumes atbilžu saturs izmanto to pašu virsrakstu rakstīšanas barjeru un atcelšanas semantiku.

Kad jebkurš cikls beidzas, `serve_h3` aptur pārējās pārsūtīšanas un atgriež kļūdu, kas izraisīja beigas. Normāla apstādināšana un QUIC iztukšošanas pabeiga atgriež `Ok`.

QUIC TLS konfigurācijā ir jāuzskaita `hio_h3::ALPN_H3`. Klients, uzzinājis par galapunktu caur `Alt-Svc`, savieno ar to pašu portu caur UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` un `Response::with_alt_svc` HTTP/1.1, HTTP/2 un HTTP/3 atbildēm pievieno `Alt-Svc: h3=":PORT"; ma=86400`. Ja atbildei jau ir `alt-svc` lauks, tiek saglabāta sākotnējā vērtība; ports 0 tiek ignorēts. Ja QUIC beidzas ar reverse proxy, ir pietiekami pārsūtīt paša proxy portu.

Kad klients atbilžu plūsmai nosūta `STOP_SENDING`, HTTP/3 rakstīšanas korents tiek nekavējoties pamodināts. Rakstīšanas korents atsauk atbilžu satura saņēmēju, un biznesa līmenī nākamais `ChunkTx::send` nekavējoties atgriež `StreamClosed` – straumes RPC ģenerators vairs negaida lūgumu, kas nekad nesasniegs pabeigumu.

Karstās pārstarta laikā QUIC galapunkts servera izsniegumā DCID nes paaudzes un kodola numuru. eBPF `SK_REUSEPORT` programma vecās paaudzes īsos galviņu datu pakotnes atgriež ligzdā, kas tur tās atslēgu, savukārt jauni Initial pakas sekos pašreizējai paaudzei. Apstādināšanas slēdzim trūkoties, vecais galapunkts ar pirmo noraidīto plūsmas numuru nosūta `GOAWAY`, noraida jaunos lūgumus, turpina apkalpot visas pieņemtās plūsmas un pēc galapunkta iztukšošanas iziet.
