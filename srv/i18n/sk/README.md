# hio_srv

HTTP server v hio, ktorý predvolene poskytuje HTTP/1.1 a prostredníctvom funkcií možno aktivovať HTTP/2 a HTTP/3.

Hlavičky požiadaviek sa analyzujú priamo v čítacom okne, routovanie a middleware sa v čase kompilácie zložia do generických typov, odpovede podporujú jednorazové bufferovanie aj streamované odosielanie. Každé spojenie zostáva na jadre, ktoré ho prijal; v požiadavkovej ceste sa nevyskytujú `Arc`, zámky, objekty `dyn` ani zabalené future.

## Hlavné vlastnosti

- Analýza hlavičiek požiadaviek bez kopírovania: názvy polí aj hodnoty predstavujú rozsahy bajtov v čítacom okne a nekopírujú sa do `String`; SIMD skenovanie, tabuľka tokenov RFC 9110 a dekódovanie chunked pochádzajú z `hio_http1` a zdieľajú s klientom rovnaké bezpečnostné jadro.
- Prísna ochrana proti požiadavkovému skrievaniu: odmieta súbežné použitie `Content-Length` a `Transfer-Encoding`, opak
- Podporuje prázdne telo požiadavky, telo s `Content-Length` aj s `Transfer-Encoding: chunked`; všetky sa jednotne dekódujú do `LocalBuf`.
- `H1Conn` dokáže načítať telo požiadavky do jedného `LocalBuf` alebo ho odovzdávať po blokoch; cesta `Router` pred distribúciou zhromaždí celé telo požiadavky, takže spracovateľská funkcia vždy dostane úplný obsah.
- Odpoveď podporuje jednorazové búfovanie aj blokované prúdenie; ovládacia úchytka pre prúdenie je `ChunkTx`.
- Kompresia odpovedí je predvolene povolená (`zstd` > `br` > `gzip`). HTTP/1.1, HTTP/2 a HTTP/3 zdieľajú rovnaké rozhodovacie pravidlo, kódéry sa zdieľajú podľa jadra, automaticky sa dopĺňa `Vary: Accept-Encoding`, oslabuje sa silný `ETag` a streamované odpovede sa okamžite odosielajú.
- Telo požiadavky s `Content-Encoding` sa predvolene dekóduje s dvojitým obmedzením: oknom 8 MiB a hodnotou `SrvCfg::max_body_len`. V prípade zlyhania sa vráti `415`, `413` alebo `400`.
- `StreamBody::deferred` a `ChunkTx::write_head` umožňujú oneskorené odoslanie hlavičiek odpovede; synchronná `ChunkTx::release_head` slúži strážcovi `Drop`; obe umožňujú na vyššej vrstve implementovať bariéru písania hlavičiek.
- Pri zlyhaní zápisu do spojenia sa kanál okamžite zatvorí a odosielanie v `ChunkTx` ihneď vyvolá chybu. `ChunkTx::closed` možno použiť na pozastavené čakanie na oznámenie o zatvorení zápisnej strany, aby sa úloha vo vyššej vrstve včas zrušila.
- Ukončenie toku sa registruje pomocou `StreamBody::on_done` a `Response::on_stream_done`. Pri normálnom dokončení toku, prerušení zo strany protistrany alebo chybe zápisu sa prevezme konečný stav, počet odoslaných bajtov a `StreamOutcome`; pri viacerých registráciách sa volania vykonajú v poradí.
- Server zaznamenáva do cieľa logovania `hio_srv::conn` informácie o dojednávaní spojenia, prekročení časového limitu pri analýze hlavičiek a chybách segmentácie protokolu.
- Generická `Router` podporuje `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` a `layer`.
- Voliteľná funkcia `tls` – serverové úvodné rozhovory založené na `hio_tls`.
- Voliteľná funkcia `h2` – server HTTP/2: HPACK, multiplexované prúdy, riadenie toku, rozbor `PRIORITY`, `PING`, `RST_STREAM` a `GOAWAY`.
- Voliteľná funkcia `h3` – server HTTP/3 založený na `hio_quic`: rámce podľa RFC 9114, QPACK podľa RFC 9204, počúvanie TCP aj UDP na rovnakom porte a zisťovanie `Alt-Svc`. Po vypnutí tejto funkcie sa nezkompiluje žiadny kód HTTP/3 ani QUIC.
- TLS spojenia sa distribuujú podľa ALPN; nešifrované spojenia najprv zisťujú preface h2c, požiadavky HTTP/1.1 možno bez čakania na preface odovzdať analyzátoru HTTP/1.1.
- Prúdové odpovede HTTP/2 naďalej využívajú `ChunkTx` a bariéru oneskorených hlavičiek so spätným tlakom riadenia toku; pri rešete prúdu zo strany protistrany sa aplikačná strana okamžite preruší.
- Elegantné vypnutie cez uzamykací mechanizmus Ctrl+C/SIGTERM poskytovaný `hio_signal::ShutdownFlag` a `watch_ctrl_c`, s čakanim, kým sa prebiehajúce spojenia ukončia počas odvodňovacieho okna.

## Použitie

Nasledujúci príklad zodpovedá súboru `examples/hello.rs`.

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

Tento crate poskytuje iba explicitne príjmom riadené `Server::on` a `Server::with_listener`. Implicitné `bind` a `with_ctrl_c`, ktoré získavajú aktuálny bežiaci kontext, poskytuje fasáda [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), čím sa zabráni spätnej závislosti protokolového balíka od fasády.

## Rozhranie

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parametre QUIC koncového bodu a tabuľky QPACK pre `serve_h3`, limity spojení a časové limity sa jednotne preberajú zo `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; inštaluje sa pomocou `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; vrstva kompresnej stratégie na úrovni routingu, ktorá môže prepísať konfiguráciu kompresie pre určitý podstrom alebo pripojiť statický `CodecStack` zostavený z vlastných `Codec`.
- `StreamBody`, `ChunkTx` a dokončovacie volania: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; pred odoslaním odložených hlavičiek možno stále volať `header`, `set_cookie` a `set_status`. Po skončení toku sa volaniu odovzdajú `StreamDone` a `StreamOutcome`.
- `Layer` a `Service`: zmluva stredníka, obaľuje vnútornú službu ako hodnotu.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: horné limity hlavičiek a tela požiadavky, dlhé spojenia, časový limit na jedno čítanie, celkový rozpočet na hlavičky, okno na vyprázdnenie, `with_max_stream_limit` a `with_compress`; `with_head_timeout` nastavuje `head_timeout`, teda celkový rozpočet na hlavičky, ktorý obmedzuje TLS dojednávanie, detekciu nešifrovaného HTTP/2, prefac po dojednaní aj obdobie od prvého bajtu hlavičky až po úplnú požiadavku. Rovnaký rozpočet platí aj pre jednu hlavičku požiadavky v HTTP/3. Čakanie na nečinnosť pri keep-alive na nadviazanom spojení naďalej podlieha iba `read_timeout`.
## Usporiadanie súborov

- `src/server.rs`: väzba `Server`, počúvanie, elegantné vypnutie a distribúcia protokolov.
- `src/router.rs`, `src/layer.rs`: generické smerovanie, zhodovánie metód a vrstvy stredníkov.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: verejné typy kontextu požiadavky, tela požiadavky, verzie HTTP a pod.
- `src/compress.rs`, `src/compress_layer.rs`: rozhodovanie o kompresii, zásobník kódérov a vrstva stratégie na úrovni routingu.
- `src/response.rs`, `src/write.rs`: vyrobnávané odpovede, `StreamBody`, `ChunkTx` a bariéra zápisu hlavičiek.
- `src/h1/`: pripojenia HTTP/1.1 a zobrazenia hlavičiek; gramatika segmentácie rámcov, delenie polí a dekódovanie chunked pochádzajú z `hio_http1`, `scan.rs` obsahuje iba serverové špecifikácie.
- `src/h2/`: pripojenia HTTP/2 a tabuľky tokov; `conn/` je rozdelená podľa dispečingu, rámcov, životného cyklu, pumpovania a stavov.
- `src/h3/`: zobrazenia hlavičiek HTTP/3 a zápisové korutíny.

## Kompresia

Funkcionalita `compress` je predvolene povolená. Pre každú odpoveď sa na základe `Accept-Encoding` a preferencií servera dohodne jeden z kódérov `zstd`, `br` alebo `gzip`. Odpovede kratšie než `min_len`, už kódované odpovede, odpovede s rozsahom, médiá, ktoré sú samy osebe v komprimovanom formáte, a odpovede označené `no_compress` zostávajú v nekomprimovanej podobe. Ak odpoveď vstúpi do dojednávania obsahu (nie je vypnutá, preferenčný zoznam nie je prázdny, dosahuje `min_len` a jej stav a typ média umožňujú kódovanie), pridá sa `Vary: Accept-Encoding` bez ohľadu na to, či požiadavka deklarovala alebo či server podporuje daný kódér. Pri odpovediach kratších než `min_len`, pri nekódovateľných typoch médií, pri `no_compress` a pri `disabled()` sa toto pole nepíše. Pri samotnom komprimovaní sa silný `ETag` oslabí.

`CompressLayer` mení stratégiu iba v rámci určitého podstromu: `CompressCfg::disabled()` kompresiu vypne a už sa neodosielá `Vary: Accept-Encoding`; `min_len`, `pref_li` a parametre kódérov prepíšu konfiguráciu servera. `with_stack` pripojí vlastný `CodecStack`, ktorý daná vrstva dojedná a sama kóduje vyrovnávané aj streamované odpovede, súčasne oslabí silný `ETag` a označí odpoveď. Ak písacie potrubie zistí už existujúce kódovanie, preskočí ho a druhú kompresiu nevykoná. Ak klient dané kódovanie nepodporuje a odpoveď zostane v nekomprimovanej podobe, `Vary: Accept-Encoding` sa napriek tomu zapíše. Odložené hlavičky možno pred uvoľnením stále meniť, preto vlastné kódovanie ich prepustí bez úprav: nepridá `Content-Encoding`, nepridá `Vary` a neoslabí `ETag`.

Vyrovnávaná odpoveď sa komprimuje ako jeden celok; ak po kompresii nie je menšia, použije sa pôvodný obsah. Pri streamovanej odpovedi sa po prijatí každej časti kanál vyprázdni, kódér sa odovzdá a obsah sa okamžite odošle; malé časti preto nemusia čakať, kým sa vnútorný vyrovnávací buffer zaplní. Pri toku s odloženými hlavičkami sa všetky časti po úplnom zatvorení odosielacej strany zlúčia do jediného bloku a odošle sa presná hodnota `Content-Length`.

Telo požiadavky s `Content-Encoding` sa dekóduje pred vstupom do `Ctx::body()`. Povolené sú najviac dve vrstvy, ktoré sa dekódujú v opačnom poradí; deklarované okno nesmie prekročiť 8 MiB a výsledok dekódovania nesmie presiahnuť `SrvCfg::max_body_len`. Neznámy alebo príliš vnorený kódér vráti `415`, prekročenie limitu pri rozbaľovaní `413` a poškodený rámec `400`. Pri HTTP/1.1 sa po chybe spojenie zatvorí, zatiaľ čo pri HTTP/2 a HTTP/3 sa resetuje iba aktuálny tok.

## TLS

Po povolení funkcie `tls` sa `hio_tls::TlsAcceptor` odovzdá do `Server::with_tls`. Pri ne povolení

## HTTP/2

Povoľte funkčnosť `h2`. Predvolaná kompilácia stále obsahuje iba HTTP/1.1; ak sa nepovoľuje, nepridá sa žiadna závislosť.

TLS spojenia sa smerujú podľa ALPN: dohodnutím `h2` sa prejdí na spojenie HTTP/2, dohodnutím `http/1.1` alebo nedohodnutím žiadneho protokolu sa prejdí na HTTP/1.1, iné protokoly sa okamžite ukončia. Server vyhlasuje zoznam podporovaných protokolov pomocou vestavaných konštánt:

```rust
// Konfigurácia servera rustls uvádza ALPN protokoly podporované touto službou.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Nešifrované spojenie skúma predslovo spojenia HTTP/2 porovnávaním bajtov po jednom a zastaví sa pri prvom neshode, takže krátke požiadavky HTTP/1.1 sa bez čakania na ďalšie bajty odovzdajú parseru HTTP/1.1; bajty prečítané počas skúmania sa bez úprav prehrávajú tomuto parseru.

Spracovateľská funkcia v požiadavke HTTP/2 prečíta `Version::Http2` a pokračuje s rovnakou sadou `Ctx`, `Router`, `Response`, `StreamBody` a `ChunkTx`. Pufrovaná odpoveď sa kóduje do jedného rámca `HEADERS` a rámcov `DATA` podrobených riadeniu toku; pri prúdení odpovede sa pred odoslaním hlavičiek dodržiava oneskorená bariéra hlavičiek, potom sa každý dátový blok rozdelí podľa veľkosti rámca protistrany a odosielacích okien na úrovni spojenia aj toku; ak protistrana pošle `RST_STREAM`, daný tok sa okamžite ukončí a ďalšie vyvolanie `ChunkTx::send` na strane aplikácie vráti `StreamClosed`. `SrvCfg::with_max_stream_limit` nastavuje maximálny počet súbežných tokov oznamovaný vonkajším klientom.

Pri vypínaní spojenie pošle `GOAWAY` s prvým odmietnutým identifikačným číslom toku, odmietne nové toky a čaká na dokončenie už prijatých tokov; po vyprázdnení tabuľky tokov alebo vypršaní časového okna vyprázdňovania sa spojenie ukončí.

## HTTP/3

Povoľte funkčnosť `h3` pre pripojenie QUIC transportu a protokolového stacku HTTP/3; ak sa nepovoľuje, kompilácia neobsahuje žiadny kód HTTP/3 ani QUIC.

`Server::serve_h3` viaže UDP soket na rovnakú adresu ako TCP posluch a súčasne riadi obe typy transportu. Spojenia HTTP/1.1 a HTTP/2 používajú TCP, spojenia QUIC používajú UDP a konvertujú sa na prúdy požiadaviek HTTP/3. Obe typy transportu zdieľajú rovnaký `Router`, rovnaký vypínač vypnutia a rovnakú sadu `Ctx`, `Response`, `StreamBody` a `ChunkTx`: spracovateľská funkcia prečíta `Version::Http3` a zvyšné správanie je úplne rovnaké ako pri HTTP/1.1 a HTTP/2. Oneskorené odpoveďové hlavičky a prúdené telá odpovedí naďalej používajú rovnakú bariéru písania hlavičiek a rovnakú semantiku zrušenia.

Po skončení ktoréhokoľvek cyklu `serve_h3` zastaví ostatné typy transportu a vráti chybu, ktorá spôsobila ukončenie. Normálne vypnutie a dokončenie vyprázdňovania QUIC vrátia `Ok`.

TLS konfigurácia QUIC musí uviesť `hio_h3::ALPN_H3`. Klient zistí koncový bod prostredníctvom `Alt-Svc` a nadviaže UDP spojenie na rovnaký port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` a `Response::with_alt_svc` pridajú k odpovediam HTTP/1.1, HTTP/2 a HTTP/3 hlavičku `Alt-Svc: h3=":PORT"; ma=86400`. Ak odpoveď už obsahuje pole `alt-svc`, zachová sa pôvodná hodnota; ak je port 0, pole sa ignoruje. Ak QUIC ukončuje reverzný proxy, stačí odovzdať port samotného proxy.

Keď klient pošle `STOP_SENDING` do prúdu odpovede, kórutina zápisu HTTP/3 sa okamžite prebudí. Kórutina zápisu zahodí prijímača tela odpovede a ďalšie vyvolanie `ChunkTx::send` na strane aplikácie okamžite vráti `StreamClosed`, takže generátor prúdených RPC nemusí čakať na požiadavku, ktorá sa nikdy nedokončí.

Pri horúcom reštarte koncový bod QUIC do DCID odosielaného serverom zahrňuje generáciu a číslo jadra. Program eBPF `SK_REUSEPORT` zasiela dátové pakety s krátkou hlavičkou zo starej generácie späť na soket, ktorý vlastní ich kľúč; nové Initial pakety však nasledujú aktuálnu generáciu. Po aktivácii vypínača vypnutia starý koncový bod pošle `GOAWAY` s prvým odmietnutým identifikačným číslom toku, odmietne nové požiadavky, pokračuje v obsluhe všetkých už prijatých tokov a po vyprázdnení koncového bodu sa ukončí.
