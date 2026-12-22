# hio_srv

A hio HTTP-kiszolgálója alapértelmezés szerint HTTP/1.1-et kínál, funkciókapcsolókkal HTTP/2 és HTTP/3 is engedélyezhető.

A kérésfejlécek a beolvasási ablakon belül, helyben kerülnek elemzésre; az útvonalválasztás és a middleware-ek fordítási időben generikus típusokká kapcsolódnak össze, a válaszok egyszeri pufferelése és folyamatos küldése egyaránt támogatott. Minden kapcsolat azon a magon marad, amelyik fogadta, a kérésútvonalban pedig nincs `Arc`, zár, `dyn` objektum vagy dobozolt future.

## Főbb jellemzők

- Nullaköltségű kérésfejléc-elemzés: a mezőnevek és értékek a beolvasási ablakon belüli bájtszakaszok, nem másolók `String`-gé; a SIMD-alapú keresés, az RFC 9110 token-táblázata és a chunkelt dekódolás a `hio_http1` modulból származik, így az ügyfélkóddal ugyanazt a biztonsági magot használja.
- Szigorú védelem a kérés-illesztéses támadások ellen: elutasítja a `Content-Length` és a `Transfer-Encoding` együttes használatát, a duplázott hosszértékeket, az obs-foldot és a vezérlőkaraktereket, továbbá korlátozza a kérésfejlécek méretét és mezőinek számát.
- Támogatja az üres kéréstesteket, valamint a `Content-Length` és a `Transfer-Encoding: chunked` alapján érkező kéréstesteket, amelyeket egységesen `LocalBuf`-ká dekódol.
- A `H1Conn` a kéréstestet egyetlen `LocalBuf`-ba is beolvashatja, illetve darabonként is továbbadhatja; a `Router` az útvonalválasztás előtt összegyűjti a teljes kéréstestet, így a kezelőfüggvény mindig a teljes tartalmat kapja meg.
- A válaszok egyszeri pufferelése és darabonkénti folyamatos küldése egyaránt támogatott; a folyamatos küldés kezelője a `ChunkTx`.
- Alapértelmezés szerint engedélyezve van a válaszok tömörítése (`zstd` > `br` > `gzip`); az HTTP/1.1, az HTTP/2 és az HTTP/3 ugyanazt a döntési mechanizmust használja, magonként újrahasznosítja a kódolókat, automatikusan kiegészíti a `Vary: Accept-Encoding`-et, gyengíti az erős `ETag`-ot, a streamelt válaszokat pedig azonnal kiírja.
- Alapértelmezés szerint dekódolják a `Content-Encoding` fejlécű kérelmi törzset; a korlátokat egyszerre egy 8 MiB-os ablak és a `SrvCfg::max_body_len` szabja meg, hiba esetén rendre `415`, `413` vagy `400` kerül visszaadásra.
- A `StreamBody::deferred` és a `ChunkTx::write_head` lehetővé teszi a válaszfejléc késleltetett elküldését; a szinkronos `ChunkTx::release_head` a `Drop`-védőhöz szolgál, a két funkció pedig magasabb rétegen fejlécküldési gátat valósíthat meg.
- Ha a csatlakozáshoz történő írás sikertelen, a csatorna azonnal bezáródik, a `ChunkTx` küldése hibaüzenettel jár; a `ChunkTx::closed` függvény felfüggeszthető, és várhatja az íróoldal bezárásáról érkező értesítést, így az előző szint feladatai időben megszakíthatók.
- A `StreamBody::on_done` és a `Response::on_stream_done` segítségével regisztrálhatók a stream-végre szóló visszahívások; a stream normál befejezése, a másik fél általi megszakítása vagy írási hiba esetén megkapják a végső állapotot, a már kiírt bájtszámot és a `StreamOutcome`-ot. Több regisztráció esetén sorrendben, láncoltan futnak le.
- A szerver a `hio_srv::conn` naplócélon keresztül rögzíti a csatlakozásszintű kézfogást, a fejléc-elemzési időtúllépéseket és a protokoll keretelési hibáit.
- A generikus `Router` támogatja a `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` és `layer` műveleteket.
- Opcionális `tls` funkciókapcsoló, amely a `hio_tls` segítségével végzi el a kiszolgálói TLS-egyeztetést.
- Opcionális `h2` funkciókapcsoló, amely HTTP/2-kiszolgálót kínál: HPACK, többszörös áramlatos multiplexelés, áramlásvezérlés, `PRIORITY`-elemzés, `PING`, `RST_STREAM` és `GOAWAY`.
- Opcionális `h3` funkciókapcsoló, amely a `hio_quic` alapján HTTP/3-kiszolgálót kínál: RFC 9114-keretek, RFC 9204 QPACK, ugyanazon a porton működő TCP- és UDP-kettős hallgató, valamint `Alt-Svc`-felfedezés. Ennek a funkciónak a kikapcsolásakor semmilyen HTTP/3- vagy QUIC-kód nem kerül fordításba.
- A TLS-kapcsolatok az ALPN alapján kerülnek továbbításra; a nem titkosított kapcsolatoknál először a h2c-kapcsolat előszavát vizsgálja meg, az HTTP/1.1-kérések pedig az előszó megvárása nélkül továbbíthatók az HTTP/1.1-elemzőhöz.
- Az HTTP/2 folyamatos válaszok továbbra is a `ChunkTx`-et és a késleltetett fejlécgátat használják áramlásvezérlési visszafordulással; ha a másik fél megszakít egy áramlatot, az alkalmazási oldali feldolgozást azonnal leállítja.
- A `hio_signal::ShutdownFlag` és a `watch_ctrl_c` által biztosított Ctrl+C/SIGTERM-zár segítségével elegánsan leállítható a kiszolgáló, miközben várakozik arra, hogy a folyamatban lévő kapcsolatok az ürítési ablakon belül befejeződjenek.

## Használat

Az alábbi példa a `examples/hello.rs` fájlnak felel meg.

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

Ez a crate csak a kifejezetten fogadásvezérelt `Server::on` és `Server::with_listener` műveleteket kínálja. A jelenlegi futási környezetet implicit módon használó `bind` és `with_ctrl_c` műveleteket a [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md) felület biztosítja, így a protokollcsomagok nem függnek vissza a felületről.

## Felületek

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; a `serve_h3` QUIC-csomópontjának és QPACK-táblázatának paramétereit, valamint a kapcsolatok felső határát és az időtúllépéseket egységesen a `SrvCfg` határozza meg.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; a `SrvCfg::with_compress` segítségével telepíthető.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; útvonal-szintű tömörítési stratégiai réteg, amely felülírhatja egy adott alfa tömörítési beállításait, illetve egyedi `Codec`-ekből álló statikus `CodecStack`-et is csatolhat.
- `StreamBody`, `ChunkTx` és a befejezési visszahívások: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; a késleltetett fejléc-küldés előtt továbbra is hívható a `header`, a `set_cookie` és a `set_status`, a stream végén pedig a visszahívás számára a `StreamDone` és a `StreamOutcome` kerül átadásra.
- `Layer` és `Service`: middleware-szerződés, amely érték alapján csomagolja be a belső szolgáltatást.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: a kérelmi fejlécek és a kérelmi törzs felső határa, a hosszú élettartamú csatlakozások, az egyszeri olvasási időtúllépés, a teljes fejlécre vonatkozó keret, az ürítési ablak, a `with_max_stream_limit` és a `with_compress`; a `with_head_timeout` beállítja a `head_timeout` teljes fejléckeretét, amely külön-külön korlátozza a TLS-kézfogást, a tisztaszöveges HTTP/2-érzékelést, a kézfogás utáni preficset, valamint az első fejlécbájttól a teljes kérelmi fejlécig terjedő időszakot; az HTTP/3 egyetlen kérelmi fejléce is ugyanennek a keretnek van alávetve. A már létesített csatlakozáson a keep-alive üresjáratának várakozását továbbra is csak a `read_timeout` korlátozza.
## Fájlstruktúra

- `src/server.rs`: a `Server` kötése, a hallgatás, az elegáns leállítás és a protokollok továbbítása.
- `src/router.rs`, `src/layer.rs`: generikus útvonalválasztás, metódus-illesztés és middleware-rétegek.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: közösen használt típusok, mint például kéréskontextus, kérestrész és HTTP-verzió.
- `src/compress.rs`, `src/compress_layer.rs`: a tömörítési döntéshozatal, a kódolópool és az útvonal-szintű stratégiai réteg.
- `src/response.rs`, `src/write.rs`: puffertett válasz, `StreamBody`, `ChunkTx` és írási fejléczár.
- `src/h1/`: HTTP/1.1 kapcsolat és fejléc-nézet; a keretzás szintaxisa, a mezővágás és a darabos dekódolás az `hio_http1` csomagból származik, a `scan.rs`-tól csak a kiszolgálóoldali specializáció maradt meg.
- `src/h2/`: HTTP/2 kapcsolat és áramtábla; a `conn/` modul útválasztás, keret, élettartam, szivattyú és állapot szerint bontott.
- `src/h3/`: HTTP/3 fejléc-nézet és írókorutin.

## Tömörítés

A `compress` funkció alapértelmezés szerint engedélyezve van. Minden válasznál az `Accept-Encoding` alapján a szerver preferenciái szerint a `zstd`, a `br` és a `gzip` közül egy kódolás kerül kiválasztásra; a `min_len` alatti válaszok, a már kódoltak, a tartományos válaszok, az eleve tömörített formátumú média típusok, valamint a `no_compress` jelöléssel ellátott válaszok tisztaszövegként maradnak. Amennyiben a válasz bekerül a tartalmi egyeztetésbe (nincs letiltva, nem üres a preferencialista, eléri a `min_len` értéket, állapota és média típusa kódolható), akkor függetlenül attól, hogy a kérés megjelölte-e vagy elérte-e a szerver által támogatott kódolást, mindig hozzáadódik a `Vary: Accept-Encoding`; a `min_len` alatti, nem kódolható média típusú, `no_compress` és `disabled()` esetén ez a mező nem kerül beírásra. A tényleges tömörítéskor az erős `ETag` gyengítése megtörténik.

A `CompressLayer` kizárólag egy adott alfa stratégiáját módosítja: a `CompressCfg::disabled()` letiltja a tömörítést, és többé nem küld `Vary: Accept-Encoding`-et; a `min_len`, a `pref_li` és a kódolási paraméterek felülírják a szerver beállításait. A `with_stack` egyedi `CodecStack`-et csatol, amely az adott réteg által kiválasztott kódolással saját maga kódolja a pufferelt és a streamelt válaszokat, egyúttal gyengíti az erős `ETag`-et és megjelöli a választ; ha a kiíró pipeline már kódolt tartalmat talál, átugorja a második tömörítést. Ha az ügyfél nem fogadja el a kiválasztott kódolást, és a válasz tisztaszövegként marad, a `Vary: Accept-Encoding` továbbra is beírásra kerül. A késleltetett fejlécek a kiadásuk előtt továbbra is módosíthatók, ezért az egyedi kódolók átlátszóan kezelik őket: nem írnak `Content-Encoding`-et, nem írnak `Vary`-t, és nem gyengítik az `ETag`-et.

A pufferelt válaszokat teljes egészében tömörítik; ha a tömörített változat nem kisebb az eredetinél, az eredeti szöveg kerül vissza. Streamelt válaszok esetén minden beérkező blokk után kiürítik a csatornát, kiírják a kódolót, majd azonnal továbbítják; a kis méretű részek nem várnak meg, amíg a belső blokkpuffer megtelik. A késleltetett fejléces streamek akkor egyesülnek egyetlen blokkká, amikor a küldő oldal teljesen bezáródott, és pontos `Content-Length` kerül kiírásra.

A `Content-Encoding` fejlécű kérelmi törzset a `Ctx::body()` hívása előtt dekódolják. Legfeljebb két réteg engedélyezett, amelyeket fordított sorrendben dekódolnak; a megadott ablak nem haladhatja meg a 8 MiB-ot, a dekódolt kimenet pedig nem lehet nagyobb a `SrvCfg::max_body_len` értéknél. Ismeretlen vagy túlságosan ágyazott kódolás esetén `415` kerül visszaadásra, túllépő kiterjesztés esetén `413`, sérült keretek esetén pedig `400`; HTTP/1.1 esetén hiba után a csatlakozás bezáródik, míg HTTP/2 és HTTP/3 esetén csak az aktuális stream kerül visszaállításra.

## TLS

A `tls` funkció engedélyezése esetén az `hio_tls::TlsAcceptor`-t az `Server::with_tls`-nak adja át. Ha nem engedélyezik, nem kerül be TLS-függőség.

## HTTP/2

A `h2` funkció engedélyezése. Az alapértelmezett build továbbra is csak HTTP/1.1-t tartalmaz; ha nem engedélyezik, nem kerül hozzá semmilyen függőség.

A TLS-kapcsolatok ALPN szerinti útválasztást kapnak: ha `h2`-t állapítanak meg, HTTP/2 kapcsolatba lépnek; ha `http/1.1`-et, vagy ha nincs megállapodott protokoll, HTTP/1.1-be lépnek; más protokollok esetén azonnal lezárják. A kiszolgáló beépített konstanssággal deklarálja a támogatott protokollok listáját:

```rust
// A rustls kiszolgálói konfiguráció felsorolja, mely ALPN-protokollokat támogatja a szolgálat.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

A titkosítás nélküli kapcsolat felismeri az HTTP/2 kapcsolati előzést, bájt-szinten hasonlítja, és az első nem egyező bájtnál megáll, így a rövid HTTP/1.1 kéréseknek nem kell a következő bájtokra várniuk, közvetlenül átmegadják az HTTP/1.1 elemzőnek; a felismerési időszak alatt olvasott bájtokat változtatás nélkül továbbítja az elemzőnek.

A kezelőfüggvény HTTP/2 kérésekben `Version::Http2`-t olvas, és továbbra is ugyanazt a `Ctx`-t, `Router`-t, `Response`-t, `StreamBody`-t és `ChunkTx`-t használja. A puffertett választ egy `HEADERS`-keretként és áramirányítási korlátok alatti `DATA`-keretként kódolják; az áramolt válasz a fejbírási zárat követi a fejléc-kiadás előtt, majd a másik fél keretmérete és a kapcsolati- és áramszintű küldési ablakok szerint darabolja fel minden adatcsomagot; ha a másik fél `RST_STREAM`-et küld, az adott áram azonnal megszakad, és az üzleti réteg következő `ChunkTx::send`-je `StreamClosed`-et ad vissza. A `SrvCfg::with_max_stream_limit` állítja be a nyilvános egyidejű áramkorlátot.

Leállításkor a kapcsolat az első elutasított áramszámot tartalmazó `GOAWAY`-t küld, elutasítja az új áramokat, és vár, amíg a már elfogadott áramok befejeződnek; ha az áramtábla kiürül, vagy a kiürítési ablak határideje lejár, lezárja a kapcsolatot.

## HTTP/3

A `h3` funkció engedélyezése elegendő a QUIC-átvitel és az HTTP/3 protokollstack bekötéséhez; ha nem engedélyezik, a build nem tartalmaz HTTP/3 vagy QUIC kódot.

Az `Server::serve_h3` a TCP-figyelővel megegyező címen köt UDP-szalagot, és egyszerre hajtja végre mindkét átvitelt. Az HTTP/1.1 és HTTP/2 kapcsolatok TCP-n mennek, a QUIC-kapcsolatok UDP-n, és HTTP/3 kérésárammá alakítják. Mindkét átvitel ugyanazt a `Router`-t, ugyanazt a leállítási kapcsolót, valamint ugyanazt a `Ctx`-t, `Response`-t, `StreamBody`-t és `ChunkTx`-t használja: a kezelőfüggvény `Version::Http3`-at olvas, a többi viselkedés az HTTP/1.1 és HTTP/2-hez teljesen megegyezik. A késleltetett válaszfejléc és az áramolt válaszrész ugyanazt a fejbírási zárt és a megszakítási jelentéstartalmat követi.

Bármelyik ciklus végén az `serve_h3` leállítja a maradék átvitelt, és visszaadja az okozott hibát. A normál leállítás és a QUIC kiürítés `Ok`-t ad vissza.

A QUIC TLS-konfigurációjában szerepelnie kell az `hio_h3::ALPN_H3`-nak. A kliens az `Alt-Svc` révén megismeri a végpontot, és UDP-n keresztül ugyanahhoz a porthoz kapcsolódik.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

Az `Server::with_alt_svc` és a `Response::with_alt_svc` az HTTP/1.1, HTTP/2 és HTTP/3 válaszokhoz `Alt-Svc: h3=":PORT"; ma=86400` mezőt ad. Ha a válaszban már van `alt-svc` mező, az eredeti értéket megőrzi; ha a port 0, figyelmen kívül hagyja. Ha reverse proxy zárja a QUIC-ot, a proxy saját portját adja meg.

Ha a kliens `STOP_SENDING`-et küld a válaszáramra, az HTTP/3 írókorutin azonnal ébred. Az írókorutin eldobja a válaszrész fogadó végét, és az üzleti réteg következő `ChunkTx::send`-je azonnal `StreamClosed`-et ad vissza; az áramolt RPC generátor nem kell várnia egy soha nem fejeződő kérésre.

Meleg újraindításkor a QUIC-végpont a kiszolgáló által kibocsátott DCID-ben továbbítja a generációt és a magazonosítót. Az eBPF `SK_REUSEPORT` program a régi generáció rövid fejléces csomagjait visszaküldi a kulcsot birtokló szalagnak, az új Initial csomagok pedig a jelenlegi generációt követik. A leállítási kapcsoló bekapcsolása után a régi végpont az első elutasított áramszámmal küld `GOAWAY`-t, elutasítja az új kéréseket, továbbra is kiszolgálja az összes elfogadott áramot, és a végpont kiürülése után kilép.
