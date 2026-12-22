# hio_srv

hio HTTP serveris pagal numatytiuosius nustatymus teikia HTTP/1.1, o per funkcionalumo parinktis galima įjungti HTTP/2 ir HTTP/3.

Prašymo antraštės analizuojamos vietoje, skaitymo lange; maršrutai ir tarpinės programinės įrangos sluoksniai kompiliacijos metu sujungiami į generinį tipą, o atsakymai palaiko vienkartinį buferavimą ir srautinį siuntimą. Kiekvienas ryšys lieka tame pačiame branduolyje, kuris jį priėmė, o prašymo kelyje nėra `Arc`, spynų, `dyn` objektų ar supakuotų `future`.

## Pagrindinės savybės

- Prašymo antraščių analizavimas be kopijavimo: laukų pavadinimai ir vertės yra baitų intervalai skaitymo lange ir nekopijuojami į `String`; SIMD nuskaitymas, RFC 9110 žetonų lentelė ir `chunked` atkodavimas perimti iš `hio_http1`, todėl su klientu naudojamas tas pats saugos branduolys.
- Stingri prašymų kontrabandos apsauga: atmetami kartu nurodyti `Content-Length` ir `Transfer-Encoding`, pasikartojantys ilgio laukai, `obs-fold`, kontroliniai simboliai; taip pat apribojama prašymo antraščių apimtis ir laukų skaičius.
- Palaikomi tuščiai prašymo kūnai, taip pat prašymų kūnai su `Content-Length` arba `Transfer-Encoding: chunked`; visi jie vienodai atkoduojami į `LocalBuf`.
- `H1Conn` gali perskaityti prašymo kūną į vieną `LocalBuf` arba pateikti jį po gabalus; `Router` prieš paskirstydamas prašymą surinks visą prašymo kūną, todėl apdorojimo funkcija visada gaus visą turinį.
- Atsakymai palaiko vienkartinį buferavimą ir gabalinį srautinį siuntimą; srautinio siuntimo rankena yra `ChunkTx`.
- Numatytasis elgesys – atsakymų suspaudimas įjungtas (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 ir HTTP/3 naudoja tą pačią sprendimų sistemą, koduokliai pernaudojami pagal branduolius, automatiškai pridedamas `Vary: Accept-Encoding`, silpninamas stiprusis `ETag`, o srautiniai atsakymai iškart išsiunčiami.
- Numatytasis elgesys – dekoduojami užklausų kūnai su `Content-Encoding`, taikant dvigubą apribojimą: 8 MiB langą ir `SrvCfg::max_body_len`. Nepavykus grąžinami atitinkamai `415`, `413` arba `400`.
- `StreamBody::deferred` ir `ChunkTx::write_head` leidžia atidėti atsakymo antraščių išsiuntimą, o sinchroninė `ChunkTx::release_head` skirta `Drop` apsaugininkams; abu mechanizmai aukštesniame lygmenyje leidžia įgyvendinti antraščių rašymo barjerą.
- Nepavykus užrašyti į jungtį kanalas iškart uždaromas, `ChunkTx` siuntimas nedelsiant sugeneruoja klaidą, o `ChunkTx::closed` leidžia sustabdyti veiksmus ir laukti pranešimo apie rašymo pusės uždarymą, kad būtų galima laiku nutraukti aukštesnio lygio užduotis.
- Srauto pabaigos grįžtamuosius skambučius galima registruoti per `StreamBody::on_done` ir `Response::on_stream_done`. Kai srautas normaliai baigiamas, nutraukiamas kitos pusės arba įvyksta užrašymo klaida, gaunama galutinė būsena, jau įrašytų baitų skaičius ir `StreamOutcome`. Jei registruojama kelis kartus, grįžtamieji skambučiai vykdomi nuosekliai grandine.
- Serveris per `hio_srv::conn` žurnalo paskirtį registruoja jungties lygio derinimo, galvutės analizavimo peržengimo ir protokolo kadravimo klaidas.
- Generinis `Router` palaiko `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` ir `layer`.
- Pasirenkama `tls` funkcionalumo parinktis, pagrįsta `hio_tls`, serverio rankos pasveikinimui atlikti.
- Pasirenkama `h2` funkcionalumo parinktis, suteikianti HTTP/2 serverį: HPACK, daugiakanalių srautų multipleksavimą, srauto valdymą, `PRIORITY` analizavimą, `PING`, `RST_STREAM` ir `GOAWAY`.
- Pasirenkama `h3` funkcionalumo parinktis, pagrįsta `hio_quic`, suteikianti HTTP/3 serverį: RFC 9114 kadrus, RFC 9204 QPACK, TCP ir UDP dvigubo krūvo klausymąsi tame pačiame porte bei `Alt-Svc` aptikimą. Išjungus šią parinktį joks HTTP/3 ar QUIC kodas nebus kompiliuojamas.
- TLS ryšiai paskirstomi pagal ALPN; nešifruotiems ryšiams pirmiausia ieškoma h2c ryšio pradžios žodžio, o HTTP/1.1 prašymai gali būti perduoti HTTP/1.1 analizuotojui nebelaukiant pradžios žodžio.
- HTTP/2 srautiniai atsakymai ir toliau naudoja `ChunkTx` bei atidėtas antraščių barjero operacijas su srauto valdymo atgaline spauda; gavus priešingos pusės srauto nutraukimo signalą, verslo pusės veiksmai nedelsiant nutraukiami.
- Naudojant `hio_signal::ShutdownFlag` ir `watch_ctrl_c` teikiamą Ctrl+C/SIGTERM užraktą, serveris elegantiškai sustabdomas, laukiant, kol vykstantys ryšiai bus užbaigti per ištuštinimo langą.

## Naudojimas

Toliau pateiktas pavyzdys atitinka `examples/hello.rs`.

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

Šis `crate` teikia tik aiškiai priėmimo valdomus metodus `Server::on` ir `Server::with_listener`. Nematomus metodus, gaunančius dabartinę vykdymo aplinką, `bind` ir `with_ctrl_c`, teikia apvalkalas [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), kad protokolų paketai nebūtų priklausomi nuo apvalkalo.

## Sąsajos

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; `serve_h3` QUIC galinio taško ir QPACK lentelės parametrai, o ryšių limitas bei laukimo laikas perimami iš `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; įdiegiamas per `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; maršrutų lygio suspaudimo strategijos sluoksnis, galintis pakeisti konkretaus medžio dalies suspaudimo konfigūraciją arba prijungti statinį `CodecStack`, sudarytą iš pasirinktinių `Codec`.
- `StreamBody`, `ChunkTx` ir pabaigos grįžtamieji skambučiai: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; prieš atidėliojant galvutės išsiuntimą vis dar galima naudoti `header`, `set_cookie` ir `set_status`, o srautui pasibaigus grįžtamajam skambučiams perduodami `StreamDone` ir `StreamOutcome`.
- `Layer` ir `Service`: tarpinės programinės įrangos sutartys, apgaubiančios vidinę paslaugą pagal vertę.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: užklausos galvutės ir kūno viršutinės ribos, ilgalaikės jungtys, vieno skaitymo peržengimo laikas, bendra galvutės biudžeto riba, ištuštinimo langas, `with_max_stream_limit` ir `with_compress`; `with_head_timeout` nustato `head_timeout` – bendrą galvutės biudžetą, ribojantį TLS derinimą, nešifruoto HTTP/2 aptikimą, po derinimo einantį preface bei laikotarpį nuo pirmojo galvutės baito iki visos užklausos galvutės. HTTP/3 viena užklausos galvutė taip pat apsiriboja tuo pačiu biudžetu. Naudotojo neveiklumo laukimas palaikant aktyvią jungtį tebėra ribojamas tik `read_timeout`.
## Failų struktūra

- `src/server.rs`: `Server` susiejimas, klausymasis, elegantiškas sustabdymas ir protokolų paskirstymas.
- `src/router.rs`, `src/layer.rs`: generinis maršrutizavimas, metodų atitikimas ir tarpinės programinės įrangos sluoksniai.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: bendrieji tipai – užklausos kontekstas, užklausos kūnas ir HTTP versija.
- `src/compress.rs`, `src/compress_layer.rs`: suspaudimo sprendimai, koduoklių baseinas ir maršrutų lygio strategijos sluoksnis.
- `src/response.rs`, `src/write.rs`: buferizuoti atsakymai, `StreamBody`, `ChunkTx` ir antraščių rašymo barjeras.
- `src/h1/`: HTTP/1.1 ryšys ir antraščių vaizdas; kadravimo gramatika, laukų skaidymas ir chunked kodavimas perimti iš `hio_http1`, o `scan.rs` palieka tik serveriui pritaikytą dalį.
- `src/h2/`: HTTP/2 ryšys ir srautų lentelė; `conn/` suskaidyta pagal paskirstymą, kadrus, gyvavimo ciklą, siurblį ir būseną.
- `src/h3/`: HTTP/3 antraščių vaizdas ir rašymo korutina.

## Suspaudimas

Funkcionalumas `compress` numatytasis yra įjungtas. Kiekvienam atsakymui serveris pagal `Accept-Encoding` derina vieną iš savo pageidaujamų kodavimų: `zstd`, `br` arba `gzip`. Atsakymai, mažesni už `min_len`, jau suspausti, apimties atsakymai, turintys medijos tipą, kuris pats yra suspaustos formos, ir atsakymai su žyma `no_compress` lieka nešifruoti. Jei atsakymas patenka į turinio derinimo procesą (nėra išjungtas, pageidavimų sąrašas nėra tuščias, pasiekta `min_len`, o būsena ir medijos tipas leidžia koduoti), `Vary: Accept-Encoding` pridedamas nepriklausomai nuo to, ar užklausa deklaravo ar pasirinko serverio palaikomą kodavimą. Šis laukas nepridedamas, jei atsakymas mažesnis už `min_len`, turi nekodeguojamą medijos tipą, pažymėtas `no_compress` arba naudojamas `disabled()`. Atliekant faktinį suspaudimą stiprusis `ETag` silpninamas.

`CompressLayer` keičia tik konkretaus medžio dalies strategiją: `CompressCfg::disabled()` išjungia suspaudimą ir nebesiunčia `Vary: Accept-Encoding`, o `min_len`, `pref_li` ir kodavimo parametrai pakeičia serverio konfigūraciją. `with_stack` prijungia pasirinktinį `CodecStack`; šis sluoksnis derina atitinkamą kodavimą ir pats koduoja buferiuojamus bei srautinius atsakymus, kartu silpnindamas stiprųjį `ETag` ir pažymėdamas atsakymą. Jei rašymo eilutėje aptinkamas jau esamas kodavimas, antrinis suspaudimas praleidžiamas. Jei klientas nepriima šio kodavimo ir atsakymas lieka nešifruotas, `Vary: Accept-Encoding` vis tiek įrašomas. Atidėliojamas galvutes prieš jas išleidžiant vis dar galima keisti, todėl pasirinktinis kodavimas jas perduoda nepakeistas: neprideda `Content-Encoding`, neprideda `Vary` ir nesilpnina `ETag`.

Buferiuojami atsakymai suspaudžiami kaip vientisi gabalai; jei suspaustas variantas nėra mažesnis, grąžinamas originalus tekstas. Srautiniams atsakymams gavus kiekvieną gabalą kanalas ištuštinamas, koduoklis išskiriamas ir iškart įrašomas, todėl mažų gabalų nereikia laukti, kol užsipildys vidinis buferis. Atidėliojamų galvučių srautai, kai siuntimo pusė jau visiškai uždaryta, sujungiami į vientisą gabalą ir įrašoma tiksli `Content-Length` reikšmė.

Užklausos kūnai su `Content-Encoding` dekoduojami prieš pateikiant juos `Ctx::body()`. Priimami ne daugiau kaip du sluoksniai, dekoduojami atvirkštine tvarka; deklaravimo langas negali viršyti 8 MiB, o dekoduoto išvesties dydis – `SrvCfg::max_body_len`. Nežinomi arba pernelyg įdėti kodavimai grąžina `415`, peržengus ribą – `413`, o sugadinti kadrai – `400`. Įvykus klaidai HTTP/1.1 jungtis uždaroma, o HTTP/2 ir HTTP/3 atveju tik atnaujinamas einamasis srautas.

## TLS

Įjungus `tls` funkcionalumą, `hio_tls::TlsAcceptor` perduodamas į `Server::with_tls`. Neįjungus TLS priklausomybės nepridedamos.

## HTTP/2

Įjungiamas `h2` funkcionalumas. Numatytasis kūrimas vis tiek apima tik HTTP/1.1; neįjungus jokių priklausomybių nepridedama.

TLS ryšiai paskirstomi pagal ALPN: susitarus dėl `h2` užmezgamas HTTP/2 ryšys, susitarus dėl `http/1.1` arba nesusitarus dėl jokio protokolo – HTTP/1.1, kiti protokolai iškart nutraukiami. Serveris įtaisytomis konstantomis deklaruoja palaikomų protokolų sąrašą:

```rust
// rustls serverio konfigūracijoje išvardijami šio serverio palaikomi ALPN protokolai.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Nešifruotas ryšys aptaria HTTP/2 ryšio pradžios žodį, lygindamas baitą po baito ir sustodamas ties pirmuoju nesutapimu, todėl trumpi HTTP/1.1 užklausos perduodamos HTTP/1.1 analizatoriui nelaukiant tolesnių baitų; aptarimo metu perskaityti baitai be pakeitimų perduodami šiam analizatoriui.

Aptarimo funkcijai HTTP/2 užklausoje aptikus `Version::Http2`, toliau naudojama ta pati `Ctx`, `Router`, `Response`, `StreamBody` ir `ChunkTx` sistema. Buferizuotas atsakymas koduojamas vienu `HEADERS` kadru ir srauto kontrolės ribojamais `DATA` kadrais; srautinis atsakymas prieš siųsdamas antraštes laikosi atidėtos antraščių barjero, o vėliau kiekvienas duomenų blokas skaidomas pagal gavėjo kadrų dydį ir dviejų lygmenų – ryšio ir srauto – siuntimo langus. Gavėjui nusiuntus `RST_STREAM`, šis srautas nedelsiant nutraukiamas, o kitas verslo pusės `ChunkTx::send` iškvietimas grąžina `StreamClosed`. `SrvCfg::with_max_stream_limit` nustato viešai skelbiamą didžiausią leistinų lygiagrečių srautų skaičių.

Išjungimo metu ryšys nusiunčia `GOAWAY` su pirmuoju atsisakomo srauto numeriu, atsisako naujų srautų ir laukia, kol bus užbaigti jau priimti srautai. Išvalius srautų lentelę arba pasibaigus ištuštinimo langui, ryšys uždaromas.

## HTTP/3

Įjungus `h3` funkciją galima prisijungti prie QUIC perdavimo ir HTTP/3 protokolo krūvos; jos neįjungus kompiliacijoje neįtraukiamas joks HTTP/3 ar QUIC kodas.

`Server::serve_h3` prie tos pačios adresacijos, kuriai klausosi TCP, pririša UDP lizdą ir vienu metu valdo abi perdavimo technologijas. HTTP/1.1 ir HTTP/2 ryšiai naudoja TCP, o QUIC ryšiai – UDP ir konvertuojami į HTTP/3 užklausų srautus. Abi perdavimo technologijos naudoja tą patį `Router`, tą patį išjungimo jungiklį ir tą pačią `Ctx`, `Response`, `StreamBody` bei `ChunkTx` sistemą: aptarimo funkcijai aptikus `Version::Http3`, visas kitas elgesys visiškai sutampa su HTTP/1.1 ir HTTP/2. Atidėtas atsakymo antraščių siuntimas ir srautinis atsakymo kūnas ir toliau naudoja tą patį antraščių rašymo barjerą bei atšaukimo semantiką.

Pasibaigus bet kuriam ciklui, `serve_h3` sustabdo likusias perdavimo technologijas ir grąžina dėl ciklo pabaigos atsiradusią klaidą. Normalus išjungimas ir užbaigtas QUIC ištuštinimas grąžina `Ok`.

QUIC TLS konfigūracijoje būtina nurodyti `hio_h3::ALPN_H3`. Klientui sužinojus galinį tašką per `Alt-Svc`, jis tuo pačiu uostu užmezga UDP ryšį.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` ir `Response::with_alt_svc` prie HTTP/1.1, HTTP/2 ir HTTP/3 atsakymų prideda `Alt-Svc: h3=":PORT"; ma=86400`. Jei atsakyme jau yra `alt-svc` laukas, jo pradinė vertė išsaugoma; kai uostas nurodytas kaip 0, šis laukas ignoruojamas. Jei QUIC užbaigia atvirkštinis tarpinis serveris, pakanka perduoti paties tarpinio serverio uosto numerį.

Klientui nusiuntus `STOP_SENDING` atsakymo srautui, HTTP/3 rašymo korutina nedelsiant pažadinama. Rašymo korutina atmeta atsakymo kūno gavimo pusę, o kitas verslo pusės `ChunkTx::send` iškvietimas iškart grąžina `StreamClosed`, todėl srautinio RPC generatoriui nereikia laukti niekada neužbaigiamos užklausos.

Karštojo paleidimo metu QUIC galinis taškas serverio išduotame DCID nurodo kartą ir branduolio numerį. eBPF `SK_REUSEPORT` programa senos kartos trumpųjų antraščių paketus siunčia atgal į lizdą, kuris turi jų raktą, o naujieji pradiniai paketai seka dabartinę kartą. Suveikus išjungimo jungikliui, senasis galinis taškas nusiunčia `GOAWAY` su pirmuoju atsisakomo srauto numeriu, atsisako naujų užklausų, toliau aptarnauja visus jau priimtus srautus ir pasibaigus galinio taško ištuštinimui baigiamas.
