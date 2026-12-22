# hio_srv

HTTP strežnik za hio; privzeto zagotavlja HTTP/1.1, HTTP/2 in HTTP/3 pa je mogoče omogočiti z ustreznimi funkcionalnostmi.

Zaglavlja zahtevkov se razčlenjujejo na mestu znotraj okna za branje, potovanje in posredniki pa se že med prevajanjem združijo v generični tip. Odzivi podpirajo enkratno shranjevanje v predpomnilnik in pretočno pošiljanje. Vsaka povezava ostane na jedru, ki jo je sprejelo; v poti zahtevka ni `Arc`, zaklepanja, objektov `dyn` ali zapakiranih futurejev.

## Ključne značilnosti

- Razčlenjevanje zaglavlja brez kopiranja: imena polj in vrednosti so zgolj razponi bajtov znotraj okna za branje, ne kopirajo pa se v `String`. SIMD-iskanje, tabela tokenov iz RFC 9110 in dekodiranje chunked izhajajo iz `hio_http1` in se z odjemalcem uporabljajo prek istega varnostnega jedra.
- Strogo preprečevanje vlivanja zahtevkov: zavrnjena sta sočasna navzočnost `Content-Length` in `Transfer-Encoding`, podvojene dolžine, obs-fold in nadzorni znaki; omejeni sta tudi velikost zaglavlja in število polj.
- Podprti so prazno telo zahtevka, telo z `Content-Length` in telo z `Transfer-Encoding: chunked`; vse se enotno dekodira v `LocalBuf`.
- `H1Conn` lahko telo zahtevka prebere v `LocalBuf` ali pa ga posreduje po blokih; pot `Router` pred razpošiljanjem zbere celotno telo, zato funkcija za obdelavo vedno prejme polno vsebino.
- Odzivi podpirajo enkratno shranjevanje v predpomnilnik in bločno pretočno pošiljanje; ro
- Privzeto je omogočena kompresija odzivov (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 in HTTP/3 uporabljajo isti sistem odločanja, kodiralnike pa ponovno uporabljajo po jedrih. Samodejno se doda `Vary: Accept-Encoding`, oslabi se močan `ETag`, pretočni odzivi pa se nemudoma izpišejo.
- Privzeto se dekodira telo zahtevka z `Content-Encoding`; veljajo dvojne omejitvi — okno 8 MiB in `SrvCfg::max_body_len`. Ob neuspehu se vrnejo `415`, `413` oziroma `400`.
- `StreamBody::deferred` in `ChunkTx::write_head` podpirata odloženo pošiljanje glavic odgovorov; sinhronizirani `ChunkTx::release_head` je namenjen varovalkam `Drop`, oba pa omogočata izvedbo pregrade za pisanje glavic na višji ravni.
- Ob neuspehu pisanja v povezavo se kanal takoj zapre, pošiljanje prek `ChunkTx` pa povzroči napako. `ChunkTx::closed` omogoča zaustavitev in čakanje na obvestilo o zaprtju pisalne strani, da se naloge v zgornji plasti pravočasno prekinejo.
- S `StreamBody::on_done` in `Response::on_stream_done` se registrirajo povratni klici ob koncu toka; ob normalnem zaključku toka, prekinitvi s strani nasprotne strani ali napaki pri pisanju prejmemo končno stanje, število izpisanih bajtov in `StreamOutcome`. Če je registriranih več, se izvedejo zaporedno v verigi.
- Strežnik prek cilja dnevnika `hio_srv::conn` beleži ročice na ravni povezave, časovne omejitve pri razčlenjevanju glav in napake pri razčlenjevanju protokolnih okvirjev.
- Generični `Router` podpira `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` in `layer`.
- Izbirna značilnost `tls`, ki s pomočjo `hio_tls` izvede strežniški handshake.
- Izbirna značilnost `h2`, ki zagotavlja strežnik HTTP/2: HPACK, multipleksirane tokove, nadzor pretoka, razlago `PRIORITY`, `PING`, `RST_STREAM` in `GOAWAY`.
- Izbirna značilnost `h3`, ki na podlagi `hio_quic` zagotavlja strežnik HTTP/3: okvirje iz RFC 9114, QPACK iz RFC 9204, dvoslošno poslušanje TCP in UDP na istem vratu ter odkrivanje `Alt-Svc`. Ko je značilnost izklopljena, se ne prevede nobena koda HTTP/3 ali QUIC.
- Povezave TLS se razdelijo po ALPN; pri nešifriranih povezavah se najprej preveri predgovor h2c povezave, zahteve HTTP/1.1 pa se lahko brez čakanja na predgovor neposredno predajo razčlenjevalniku HTTP/1.1.
- Tokoviti odgovori HTTP/2 še vedno uporabljajo `ChunkTx` in pregrado za odložene glavice ter vključujejo povratni tlak nadzora pretoka; ko nasprotna stran ponastavi tok, se poslovna stran takoj prekine.
- S kljukom Ctrl+C/SIGTERM, ki ga zagotavljata `hio_signal::ShutdownFlag` in `watch_ctrl_c`, se strežnik elegantno ustavi in počaka, da se tekoče povezave zaključijo v oknu za izpraznjenje.

## Uporaba

Naslednji primer ustreza `examples/hello.rs`.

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

Ta crate ponuja samo eksplicitno sprejemno poganjanje prek `Server::on` in `Server::with_listener`. Implicitni `bind` in `with_ctrl_c`, ki delujeta v trenutnem runtimeu, zagotavlja vstopna točka [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), da se izogne obratni odvisnosti protokolskega paketa od nje.

## Vmesniki

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parametri QUIC končne točke in QPACK tabele za `serve_h3`, omejitev števila povezav ter časovne omejitve se enotno prevzemajo iz `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; namesti se s `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; plast strategije kompresije na ravni poti, ki lahko prekrije konfiguracijo kompresije za določeno poddrevo ali pa nanjo pritrdi statični `CodecStack` iz lastnih `Codec`.
- `StreamBody`, `ChunkTx` in povratni klici ob zaključku: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; pred izpisom odloženih glav je še vedno mogoče klicati `header`, `set_cookie` in `set_status`, ob koncu toka pa se povratnemu klicu posredujeta `StreamDone` in `StreamOutcome`.
- `Layer` in `Service`: pogodba vmesnega programa, ki notranjo storitev ovije po vrednosti.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: zgornji meji za glave in telo zahtevka, dolgotrajne povezave, časovna omejitev za eno branje, skupna kvota za celotne glave, okno za praznjenje, `with_max_stream_limit` in `with_compress`; `with_head_timeout` nastavlja `head_timeout`, skupno kvoto za glave, ki omejuje ročico TLS, odkrivanje nešifriranega HTTP/2, prefiks po ročici ter čas od prvega bajta glave do celotne zahtevke; ena sama glava zahtevka v HTTP/3 je podvržena isti kvoti. Čakanje na neaktivnost pri ohranjanju povezave po vzpostavitvi pa še vedno omejuje le `read_timeout`.
## Razporeditev datotek

- `src/server.rs`: vezanje, poslušanje, elegantno ustavljanje in razdeljevanje protokolov za `Server`.
- `src/router.rs`, `src/layer.rs`: generično usmerjanje, ujemanje metod in plasti vmesnega programa.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: skupne vrste, kot so kontekst zahtevka, telo zahtevka in različice HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: odločanje o kompresiji, sklad kodiralk in plast strategije na ravni poti.
- `src/response.rs`, `src/write.rs`: buferiranje odzivov, `StreamBody`, `ChunkTx` in ovira za pisanje glavic.
- `src/h1/`: povezave HTTP/1.1 in pregled glavic; gramatika razčlenjevanja na okvire, razdeljevanje polj in dekodiranje chunked izhajajo iz `hio_http1`, `scan.rs` pa ohranja le strežniške posebnosti.
- `src/h2/`: povezave HTTP/2 in tabela tokov; `conn/` je razdeljen na razdeljevanje, okvire, življenjski cikel, črpalko in stanja.
- `src/h3/`: pregled glavic HTTP/3 in korutina za pisanje.

## Kompresija

Značka `compress` je privzeto omogočena. Za vsak odziv se glede na `Accept-Encoding` in strežnikove preference izbere ena od kodiranj `zstd`, `br` ali `gzip`; odzivi, manjši od `min_len`, že kodirani odzivi, odzivi z obsegom, medijski tipi, ki so že v stisnjeni obliki, ter odzivi z oznako `no_compress` ostanejo nekomprimirani. Če odziv vstopi v postopek izbire vsebine (ni onemogočen, seznam preferenc ni prazen, dosegel je `min_len`, sta stanje in medijski tip kodirljiva), se doda `Vary: Accept-Encoding`, ne glede na to ali zahtevka navede ali ujame kodiranje, podprto na strežniku; pri odzivih, manjših od `min_len`, nekodirljivih medijskih tipih, `no_compress` in `disabled()`, se to polje ne izpiše. Med dejansko kompresijo se močan `ETag` oslabi.

`CompressLayer` spreminja strategijo le za določeno poddrevo: `CompressCfg::disabled()` onemogoči kompresijo in ne pošlje več `Vary: Accept-Encoding`, `min_len`, `pref_li` in parametri kodiranja pa prekrijejo strežnikovo konfiguracijo. `with_stack` pritrdi lasten `CodecStack`; ta plast sama izbere ustrezno kodiranje in samostojno kodira predpomnjene ter pretočne odzive, obenem pa oslabi močan `ETag` in označi odziv. Izpisna cevovodna veriga ob zaznavi že obstoječega kodiranja postopek preskoči, zato ne pride do dvojne kompresije; če odjemalec ne podpira izbrane kodiranja in odziv ostane nekomprimiran, se `Vary: Accept-Encoding` še vedno izpiše. Pred sprostitvijo odloženih glav je še vedno mogoče spremeniti stanje in glave, zato lastno kodiranje te prosojno prenaša: ne izpiše `Content-Encoding`, ne izpiše `Vary` in ne oslabi `ETag`.

Predpomnjeni odzivi se stisnejo kot celota; če stisnjen odziv ni manjši, se uporabi izvirnik. Pri pretočnih odzivih se ob prejemu vsakega bloka kanal izprazni, kodiralka sprosti podatke in jih nemudoma izpiše, zato manjši deli ne morajo čakati, da se notranje predpomnilniško okno napolni. Pri toku z odloženimi glavami se podatki združijo v eno celoto, ko je pošiljajoča stran že v celoti zaprla povezavo, in izpiše se natančna vrednost `Content-Length`.

Telo zahtevka z `Content-Encoding` se dekodira, preden pride v `Ctx::body()`. Dovoljeni sta največ dve zaporedni kodiranji, ki se dekodirata v obratnem vrstnem redu; deklarirano okno ne sme presegati 8 MiB, rezultat dekodiranja pa ne sme presegati `SrvCfg::max_body_len`. Neznana ali preveč gnezdena kodiranja povzročijo `415`, prekoračitev meje med razgnetanjem `413`, poškodovani okvirji pa `400`; pri HTTP/1.1 se ob napaki povezava zapre, pri HTTP/2 in HTTP/3 pa se ponastavi le tekoči tok.

## TLS

Ko omogočimo značilnost `tls`, `hio_tls::TlsAcceptor` premoščemo v `Server::with_tls`. Če značilnost ni omogočena, se odvisnost TLS ne uvozi.

## HTTP/2

Omogočimo značilnost `h2`. Privzeta gradnja še vedno vsebuje le HTTP/1.1; če značilnost ni omogočena, se ne doda nobena odvisnost.

Povezave TLS se razdelijo glede na ALPN: ob dogovoru `h2` se vzpostavi povezava HTTP/2, ob dogovoru `http/1.1` ali ob pomanjkanju dogovora se uporabi HTTP/1.1, drugi protokoli pa se neposredno prekinejo. Strežnik z vgrajenimi konstantami izjavi seznam podprtih protokolov:

```rust
// Konfiguracija strežnika rustls izpostavi protokole ALPN, ki jih ta storitev podpira.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Povezave brez šifriranja preiskujejo uvodni del povezave HTTP/2; primerjava poteka bajt za bajtom in se ustavi ob prvem neujemanju, zato kratke zahtevke HTTP/1.1 ni treba čakati na nadaljnje bajte, temveč se nemudoma predajo razčlenjevalniku HTTP/1.1. Bajti, prebrani med preiskovanjem, se dobesedno predajo temu razčlenjevalniku.

Ko funkcija za obdelavo v zahtevki HTTP/2 prebere `Version::Http2`, nadaljuje z uporabo istega nabora `Ctx`, `Router`, `Response`, `StreamBody` in `ChunkTx`. Buferirani odziv se kodira kot en okvir `HEADERS` in okvirji `DATA`, omejeni s tokovnim nadzorom; pretočni odziv pred pošiljanjem glavic spoštuje oviro zakasnitve glavic, nato pa se vsak podatkovni blok razcepi glede na velikost okvira nasprotne strani ter pošiljni omejitvi na ravni povezave in toka. Ko nasprotna stran pošlje `RST_STREAM`, se tok takoj prekine in naslednji klic `ChunkTx::send` na poslovni strani vrne `StreamClosed`. `SrvCfg::with_max_stream_limit` nastavi zunanje razkrit zgornjo mejo hkratnih tokov.

Ob izklopu povezava pošlje `GOAWAY` s prvim zavrnjenim številom toka, zavrne nove tokove in počaka, da se sprejeti tokovi zaključijo; ko se tabela tokov izprazni ali poteče časovni okvir praznjenja, se povezava prekine.

## HTTP/3

Omogočitev značilnosti `h3` omogoči priključitev prenosa QUIC in protokolskega sklada HTTP/3; če ni omogočena, gradnja ne vsebuje nobene kode HTTP/3 ali QUIC.

`Server::serve_h3` na istem naslovu kot TCP poslušanje veže UDP vtičnik in hkrati poganja oba prenosna mehanizma. Povezave HTTP/1.1 in HTTP/2 potekajo prek TCP, povezave QUIC pa prek UDP ter se pretvorijo v tokove zahtevkov HTTP/3. Oba prenosa delita isti `Router`, isti stikalo za izklop ter isti nabor `Ctx`, `Response`, `StreamBody` in `ChunkTx`: funkcija za obdelavo prebere `Version::Http3`, ostalo pa se ravna popolnoma enako kot pri HTTP/1.1 in HTTP/2. Zakasnitev glavic odziva in pretočno telo odziva uporabljata isto oviro za pisanje glavic ter isto semantiko preklica.

Ko se kateri koli zanka zaključi, `serve_h3` ustavi preostale prenose in vrne napako, ki je povzročila zaključek. Ob normalnem izklopu in po praznjenju QUIC vrne `Ok`.

Konfiguracija TLS za QUIC mora navesti `hio_h3::ALPN_H3`. Ko odjemalec prek `Alt-Svc` izve o končni točki, se prek UDP poveže na ista vrata.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` in `Response::with_alt_svc` odzivom HTTP/1.1, HTTP/2 in HTTP/3 doda `Alt-Svc: h3=":PORT"; ma=86400`. Če odziv že vsebuje polje `alt-svc`, se ohrani njegova vrednost; če je vrata 0, se preskoči. Če QUIC zaključuje obratni proxy, preprosto prenesemo vrata tega proxyja.

Ko odjemalec na tok odziva pošlje `STOP_SENDING`, se korutina za pisanje HTTP/3 nemudoma prebudi. Korutina zavrne sprejemno stran telesa odziva, zato naslednji klic `ChunkTx::send` na poslovni strani takoj vrne `StreamClosed`; generatorju pretočnega RPC ni treba čakati na zahtevek, ki se nikoli ne bo zaključil.

Med vročim ponovnim zagonom kvicni končni toček v DCID, ki ga strežnik pošlje, vključi generacijo in številko jedra. Program eBPF `SK_REUSEPORT` pošilja kratkoglavne pakete stare generacije nazaj vtičniku, ki ima njun ključ, novi začetni paketi pa sledijo trenutni generaciji. Ko se sproži stikalo za izklop, stari končni toček pošlje `GOAWAY` s prvim zavrnjenim številom toka, zavrne nove zahtevke, nadaljuje z obravnavo vseh sprejetih tokov in po praznjenju končne točke zaključi delovanje.
