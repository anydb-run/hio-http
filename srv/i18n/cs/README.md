# hio_srv

HTTP server v hio ve výchozím nastavení poskytuje HTTP/1.1 a pomocí funkcí lze aktivovat HTTP/2 i HTTP/3.

Záhlaví požadavků se analyzují přímo v okně čtení, směrování a middleware se v době kompilace skládají do generického typu, odpovědi podporují jednorázové bufrování i streamované odesílání. Každé spojení zůstává na jádře, které ho přijalo, a v cestě požadavku se nevyskytují `Arc`, zámky, objekty `dyn` ani zabalené future.

## Klíčové vlastnosti

- Analýza záhlaví požadavků bez kopírování: názvy polí i hodnoty jsou rozpětími bajtů v okně čtení a nekopírují se do `String`; SIMD skenování, tabulka tokenů RFC 9110 i dekódování chunked pocházejí z `hio_http1` a sdílejí s klientem stejné bezpečnostní jádro.
- Přísná ochrana proti request smugglingu: odmítá souběžné použití `Content-Length` a `Transfer-Encoding`, duplicitní délky, obs-fold a řídicí znaky, a omezuje velikost i počet záhlaví požadavku.
- Podporuje prázdná těla požadavků, těla s `Content-Length` i `Transfer-Encoding: chunked`, která se jednotně dekódují do `LocalBuf`.
- `H1Conn` může přečíst tělo požadavku do jednoho `LocalBuf` nebo ho vydávat po blocích; cesta `Router` před distribucí shromáždí celé tělo požadavku, takže zpracovatelská funkce vždy obdrží kompletní obsah.
- Odpovědi podporují jednorázové bufrování i blokové streamované odesílání; ovládací deska pro streamované odesílání je `ChunkTx`.
- Ve výchozím nastavení je zapnuta komprese odpovědí (`zstd` > `br` > `gzip`), HTTP/1.1, HTTP/2 i HTTP/3 sdílejí stejný rozhodovací mechanismus, kodéry se podle jádra znovu používají, automaticky se doplní `Vary: Accept-Encoding`, oslabí silné `ETag` a streamované odpovědi se okamžitě odesílají.
- Ve výchozím nastavení se dekoduje tělo požadavku s `Content-Encoding` podle dvojitých limitů: okno 8 MiB a `SrvCfg::max_body_len`. Při selhání se vrací `415`, `413` nebo `400`.
- `StreamBody::deferred` a `ChunkTx::write_head` umožňují odložené odeslání záhlaví odpovědi; synchronní `ChunkTx::release_head` slouží strážci `Drop`, obě funkce umožňují na vyšší úrovni implementovat bariéru pro zápis záhlaví.
- Při selhání zápisu do spojení se kanál okamžitě zavře, odesílání v `ChunkTx` ihned vrátí chybu a `ChunkTx::closed` lze pozastavit a čekat na oznámení o zavření zápisové strany, aby bylo možné včas zrušit nadřazené úlohy.
- Pomocí `StreamBody::on_done` a `Response::on_stream_done` lze zaregistrovat zpětná volání po skončení toku; při normálním dokončení, přerušení druhou stranou nebo chybě zápisu se předá konečný stav, počet odepsaných bajtů a `StreamOutcome`. Při více registracích se provedou v řetězci a v pořadí.
- Server do cíle protokolu `hio_srv::conn` zapisuje handshake na úrovni spojení, překročení časového limitu analýzy hlaviček a chyby rozdělování protokolu na rámce.
- Generický `Router` podporuje `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` a `layer`.
- Volitelná funkce `tls` zajišťuje serverový handshake pomocí `hio_tls`.
- Volitelná funkce `h2` poskytuje server HTTP/2: HPACK, multiplexované proudy, řízení toku, analýzu `PRIORITY`, `PING`, `RST_STREAM` a `GOAWAY`.
- Volitelná funkce `h3` poskytuje server HTTP/3 založený na `hio_quic`: snímky RFC 9114, QPACK RFC 9204, dvojité naslouchání na stejném portu přes TCP i UDP a zjišťování `Alt-Svc`. Po vypnutí této funkce se žádný kód HTTP/3 ani QUIC nezkompiluje.
- TLS spojení se distribují podle ALPN; u nešifrovaných spojení se nejprve detekuje předpona spojení h2c a požadavky HTTP/1.1 lze předat analyzátoru HTTP/1.1 bez čekání na předponu.
- Streamované odpovědi HTTP/2 nadále používají `ChunkTx` a bariéru pro odložená záhlaví a zahrnují zpětnou vazbu řízení toku; při resetování proudu ze strany protějšku se zpracování na straně aplikace okamžitě ukončí.
- Elegantní vypnutí realizuje pojistka Ctrl+C/SIGTERM poskytovaná prostřednictvím `hio_signal::ShutdownFlag` a `watch_ctrl_c`, která čeká, než se rozpracovaná spojení ukončí během okna vyprazdňování.

## Použití

Následující příklad odpovídá souboru `examples/hello.rs`.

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

Tento crate poskytuje pouze explicitně řízené přijímání metodami `Server::on` a `Server::with_listener`. Implicitní `bind` a `with_ctrl_c` využívající aktuální běhové prostředí poskytuje fasáda [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), aby protokolový balíček neměl zpětnou závislost na fasádě.

## Rozhraní

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parametry QUIC koncového bodu a tabulky QPACK pro `serve_h3`, horní limit spojení i časové limity se jednotně přebírají z `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; instaluje se pomocí `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; vrstva kompresní strategie na úrovni směrování, která může přepsat kompresní nastavení určitého podstromu nebo na něj připojit statický `CodecStack` tvořený vlastními `Codec`.
- `StreamBody`, `ChunkTx` a zpětná volání po dokončení: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; před odesláním odložených hlaviček lze stále volat `header`, `set_cookie` a `set_status`, po skončení toku se zpětnému volání předají `StreamDone` a `StreamOutcome`.
- `Layer` a `Service`: smlouva pro middleware, která obaluje vnitřní službu pomocí hodnot.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: horní meze hlaviček a těla požadavku, dlouhá spojení, časový limit pro jedno čtení, celkový rozpočet na hlavičky, okno pro vyprázdnění, `with_max_stream_limit` a `with_compress`; `with_head_timeout` nastavuje `head_timeout`, tedy celkový rozpočet na hlavičky, který zvlášť omezuje TLS handshake, detekci prostého HTTP/2, preface po handshake i interval od prvního bajtu hlavičky po úplné hlavičky požadavku. Jedna hlavička požadavku v HTTP/3 podléhá stejnému rozpočtu. Čas nečinnosti keep-alive u již navázaného spojení nadále omezuje pouze `read_timeout`.
## Uspořádání souborů

- `src/server.rs`: vazba, naslouchání, elegantní vypnutí a distribuce protokolů u `Server`.
- `src/router.rs`, `src/layer.rs`: generické směrování, odpovídání metodám a vrstvy middleware.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: společné typy pro kontext požadavku, tělo požadavku, verzi HTTP atd.
- `src/compress.rs`, `src/compress_layer.rs`: rozhodování o kompresi, fond kodérů a vrstva strategie na úrovni směrování.
- `src/response.rs`, `src/write.rs`: buferovaná odpověď, `StreamBody`, `ChunkTx` a bariéra zápisu hlaviček.
- `src/h1/`: spojení HTTP/1.1 a zobrazení hlaviček; gramatika segmentace rámů, dělení polí a dekódování chunkovaných dat pocházejí z `hio_http1`, v `scan.rs` zůstává pouze specializace pro server.
- `src/h2/`: spojení HTTP/2 a tabulka toků; `conn/` je rozděleno podle rozdělování, rámů, životního cyklu, pumpování a stavu.
- `src/h3/`: zobrazení hlaviček HTTP/3 a koreutina pro zápis.

## Komprese

Vlastnost `compress` je ve výchozím nastavení zapnuta. Pro každou odpověď se podle `Accept-Encoding` na straně serveru vybere jeden z preferovaných kódů `zstd`, `br` nebo `gzip`. Odpovědi kratší než `min_len`, již zakódované, rozsahové odpovědi, typy médií, které jsou samy o sobě v komprimovaném formátu, a odpovědi označené `no_compress` zůstávají v nekomprimované podobě. Jakmile odpověď vstoupí do procesu výběru obsahu (není vypnuta, preferenční seznam není prázdný, dosahuje `min_len` a její stav i typ média umožňují kódování), připojí se `Vary: Accept-Encoding` bez ohledu na to, zda klient deklaroval podporu nebo zda server skutečně používá některý z podporovaných kódů. U odpovědí kratších než `min_len`, u nekompatibilních typů médií, u `no_compress` a při `disabled()` se toto pole nepíše. Při samotné kompresi se silné `ETag` oslabí.

`CompressLayer` mění strategii pouze v určitém podstromu: `CompressCfg::disabled()` kompresi vypne a již neposílá `Vary: Accept-Encoding`; `min_len`, `pref_li` a parametry kódování přepíší serverové nastavení. `with_stack` připojí vlastní `CodecStack`, který pro daný kód provede výběr, kódování, vyrovnávání i streamované odpovědi, zároveň oslabí silné `ETag` a označí odpověď; zápisové potrubí při zjištění již přítomného kódování jej přeskočí a nedojde ke kompresi podruhé. Pokud klient daný kód nepodporuje a odpověď zůstane v nekomprimované podobě, `Vary: Accept-Encoding` se stejně zapíše. Stav a hlavičky lze před uvolněním odložených hlaviček stále upravovat, takže vlastní kódování je propouští beze změny: nepíše se `Content-Encoding`, nepíše se `Vary` a `ETag` se neoslabuje.

Vyrovnávané odpovědi se komprimují jako jeden celek; pokud po kompresi nejsou menší, vrátí se původní data. U streamovaných odpovědí se po přijetí každého bloku kanál vyprázdní, kodér se odesílá a data se okamžitě vypíší; malé bloky nemusí čekat, až se vyplní interní vyrovnávací paměť. U odložených hlaviček se při úplném uzavření odesílací strany bloky sloučí do jednoho celku a vypíše se přesná hodnota `Content-Length`.

Tělo požadavku s `Content-Encoding` se dekoduje před vstupem do `Ctx::body()`. Povoleny jsou maximálně dvě vrstvy, které se dekodují v opačném pořadí; deklarované okno nesmí překročit 8 MiB a výstup dekodování nesmí překročit `SrvCfg::max_body_len`. Neznámé nebo příliš hluboce vložené kódování vrací `415`, překročení limitu při rozbalování vrací `413` a poškozené rámce vrací `400`. Při chybě v HTTP/1.1 se spojení zavře, zatímco u HTTP/2 a HTTP/3 se resetuje pouze aktuální tok.

## TLS

Po aktivaci funkcionality `tls` předáte `hio_tls::TlsAcceptor` do `Server::with_tls`. Bez aktivace se nezavádí závislost na TLS.

## HTTP/2

Aktivujte funkcionality `h2`. Výchozí sestavení stále obsahuje pouze HTTP/1.1; bez aktivace se nepřidávají žádné závislosti.

Spojení TLS se rozděluje podle ALPN: dohodnutí `h2` vede ke spojení HTTP/2, dohodnutí `http/1.1` nebo nedohodnutí protokolu vede k HTTP/1.1; ostatní protokoly se ihned zavřou. Server pomocí vestavěných konstant deklaruje seznam podporovaných protokolů:

```rust
// Konfigurace serveru rustls uvádí ALPN protokoly podporované touto službou.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Nešifrované spojení detekuje předmluvu spojení HTTP/2, porovnává bajty po jednotlivých a zastaví se při první nesrovnalosti; krátké požadavky HTTP/1.1 se tedy nemusí čekat na další bajty a předají se parseru HTTP/1.1 okamžitě. Bajty přečtené během detekce se parseru HTTP/1.1 přehrají beze změny.

Zpracovatelská funkce v požadavku HTTP/2 přečte `Version::Http2` a nadále používá stejnou sadu `Ctx`, `Router`, `Response`, `StreamBody` a `ChunkTx`. Buferovaná odpověď se kóduje jako jeden rámec `HEADERS` a rámce `DATA` podléhající řízení toku; streamovaná odpověď před odesláním hlaviček dodržuje bariéru odložených hlaviček a poté každý datový blok dělí podle velikosti rámce odesílatele a odesílacích oken na úrovni spojení i toku. Po odeslání `RST_STREAM` protějškem se daný tok okamžitě ukončí a další `ChunkTx::send` na aplikacioní straně vrátí `StreamClosed`. `SrvCfg::with_max_stream_limit` nastavuje maximální počet souběžných toků oznamovaný klientům.

Při vypínání spojení odešle `GOAWAY` s prvním odmítnutým číslem toku, odmítne nové toky a počká na dokončení již přijatých toků; po vyprázdnění tabulky toků nebo vypršení doby vyprázdnění oken se spojení uzavře.

## HTTP/3

Aktivací funkcionality `h3` lze připojit transport QUIC a protokolový stack HTTP/3; bez aktivace sestavení neobsahuje žádný kód HTTP/3 ani QUIC.

`Server::serve_h3` váže UDP soket ke stejné adrese jako TCP listen a současně řídí oba typy transportu. Spojení HTTP/1.1 a HTTP/2 používají TCP, spojení QUIC používají UDP a převádějí se na toky požadavků HTTP/3. Oba typy transportu sdílejí stejný `Router`, stejný vypínač vypínání a stejnou sadu `Ctx`, `Response`, `StreamBody` a `ChunkTx`: zpracovatelská funkce přečte `Version::Http3` a zbývající chování je zcela shodné s HTTP/1.1 a HTTP/2. Odložené hlavičky odpovědi a streamovaná těla odpovědí nadále používají stejnou bariéru zápisu hlaviček a sémantiku zrušení.

Po skončení kteréhokoli cyklu `serve_h3` zastaví zbývající transporty a vrátí chybu, která ukončení způsobila. Normální vypnutí a dokončení vyprázdnění QUIC vrací `Ok`.

Konfigurace TLS pro QUIC musí obsahovat `hio_h3::ALPN_H3`. Po zjištění koncového bodu prostřednictvím `Alt-Svc` se klient připojí na stejný port přes UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` a `Response::with_alt_svc` přidají odpovědím HTTP/1.1, HTTP/2 a HTTP/3 hlavičku `Alt-Svc: h3=":PORT"; ma=86400`. Pokud odpověď již obsahuje pole `alt-svc`, původní hodnota se zachová; při hodnotě portu 0 se pole ignoruje. Pokud QUIC ukončuje reverse proxy, stačí předat port této proxy.

Když klient odešle `STOP_SENDING` pro tok odpovědi, koreutina pro zápis HTTP/3 se okamžitě probudí. Koreutina zahodí příjemce těla odpovědi a další `ChunkTx::send` na aplikacioní straně následně vrátí `StreamClosed`, takže generátor streamovaných RPC nemusí čekat na požadavek, který se nikdy nedokončí.

Během restartu za provozu obsahuje DCID distribuované serverem v koncovém bodu QUIC generaci a číslo jádra. Program eBPF `SK_REUSEPORT` vrací datové pakety s krátkou hlavičkou ze staré generace do soketu, který vlastní jejich klíč, zatímco nové počáteční pakety sledují aktuální generaci. Po aktivaci vypínače vypnutí odešle starý koncový bod `GOAWAY` s prvním odmítnutým číslem toku, odmítne nové požadavky, nadále obslúží všechny již přijaté toky a po vyprázdnění koncového bodu ukončí provoz.
