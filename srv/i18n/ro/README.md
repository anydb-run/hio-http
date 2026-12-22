# hio_srv

Serverul HTTP al hio; implicit oferă HTTP/1.1, iar HTTP/2 și HTTP/3 se pot activa prin caracteristici.

Antetele de cerere sunt analizate pe loc în fereastra de citire; rutarea și middleware-ul se combină la compilare în tipuri generice, iar răspunsurile suportă atât bufferizare într-o singură trecere, cât și trimitere în flux. Fiecare conexiune rămâne pe nucleul care a acceptat-o; calea cererii nu conține `Arc`, lock-uri, obiecte `dyn` sau future-uri ambalate.

## Caracteristici principale

- Analiza antetelor de cerere fără copiere: numele câmpurilor și valorile sunt intervale de octeți din fereastra de citire, fără a fi copiate în `String`; scanarea SIMD, tabelul de token-uri RFC 9110 și decodarea chunked provin din `hio_http1` și partajează același nucleu de securitate cu clientul.
- Prevenire strictă a request smuggling: se refuză coexistența `Content-Length` și `Transfer-Encoding`, lungimile duplicate, obs-fold și caracterele de control, iar dimensiunea antetelor și numărul de câmpuri sunt limitate.
- Se suportă corpuri de cerere goale, `Content-Length` și `Transfer-Encoding: chunked`, toate fiind decodate uniform în `LocalBuf`.
- `H1Conn` poate citi corpul cererii într-un `LocalBuf` sau îl poate produce bloc cu bloc; rutarea din `Router` colectează întregul corp al cererii înainte de distribuire, astfel încât funcția de procesare primește întotdeauna conținutul complet.
- Răspunsurile suportă atât bufferizarea într-o singură trecere, cât și trimiterea în flux prin chunk-uri; handle-ul de trimitere în flux este `ChunkTx`.
- În mod implicit, este activată compresia răspunsurilor (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 și HTTP/3 partajează același mecanism de decizie, reutilizează codificatoarele pe nucleu, adaugă automat `Vary: Accept-Encoding`, atenuează `ETag`-urile puternice și transmit imediat răspunsurile în flux.
- În mod implicit, corpul cererilor cu `Content-Encoding` este decodat, sub dubla limită a unei ferestre de 8 MiB și a `SrvCfg::max_body_len`; în caz de eșec, se returnează respectiv `415`, `413` sau `400`.
- `StreamBody::deferred` și `ChunkTx::write_head` permit amânarea emiterii antetelor de răspuns; `ChunkTx::release_head` sincron este destinat pazei `Drop`, iar ambele permit implementarea unei bariere de scriere a antetelor la nivel superior.
- Când scrierea pe conexiune eșuează, canalul este închis imediat, iar transmiterea prin `ChunkTx` generează o eroare; `ChunkTx::closed` poate suspenda execuția în așteptarea notificării de închidere a capătului de scriere, pentru a anula la timp sarcinile din amonte.
- Prin `StreamBody::on_done` și `Response::on_stream_done` se înregistrează callback-uri la finalul fluxului; la finalizarea normală, la întreruperea de către cealaltă parte sau la o eroare de scriere, se primesc starea finală, numărul de octeți scriși și `StreamOutcome`; în cazul mai multor înregistrări, acestea se execută în lanț, în ordine.
- Serverul înregistrează la nivel de conexiune negocierile, depășirile de timp la parsarea antetelor și erorile de segmentare a protocolului prin intermediul țintei de logare `hio_srv::conn`.
- `Router` generic suportă `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` și `layer`.
- Caracteristica opțională `tls` realizează handshake-ul de server pe baza `hio_tls`.
- Caracteristica opțională `h2` oferă un server HTTP/2: HPACK, multiplexarea fluxurilor, controlul fluxului, analiza `PRIORITY`, `PING`, `RST_STREAM` și `GOAWAY`.
- Caracteristica opțională `h3` oferă un server HTTP/3 pe baza `hio_quic`: cadre RFC 9114, QPACK RFC 9204, ascultare duală TCP și UDP pe același port, precum și descoperirea `Alt-Svc`. Cu această caracteristică dezactivată, nu se compilează niciun cod HTTP/3 sau QUIC.
- Conexiunile TLS sunt distribuite în funcție de ALPN; conexiunile în clar detectează mai întâi prefața de conexiune h2c, iar cererile HTTP/1.1 pot fi preluate de parserul HTTP/1.1 fără a aștepta prefața.
- Răspunsurile în flux HTTP/2 reutilizează `ChunkTx` și barierea de antete amânate, cu backpressure din controlul fluxului; la resetarea fluxului de către partener, partea de business este întreruptă imediat.
- Oprirea elegantă se realizează prin lățul Ctrl+C/SIGTERM oferit de `hio_signal::ShutdownFlag` și `watch_ctrl_c`, așteptând ca conexiunile în curs să se încheie în fereastra de golire.

## Utilizare

Exemplul de mai jos corespunde fișierului `examples/hello.rs`.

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

Acest crate oferă doar metodele explicite, bazate pe primire, `Server::on` și `Server::with_listener`. Metodele implicite, care preiau runtime-ul curent, `bind` și `with_ctrl_c`, sunt oferite de fațada [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), pentru a evita dependența inversă a pachetului de protocol față de fațadă.

## Interfețe

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; parametrii endpoint-ului QUIC și a tabelului QPACK pentru `serve_h3`, limita de conexiuni și timeout-urile sunt preluați în totalitate din `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; se instalează prin `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; este un strat de politici de compresie la nivel de rutare, care poate suprascrie configurația de compresie pentru un subarbore sau poate monta un `CodecStack` static format din `Codec`-uri personalizate.
- `StreamBody`, `ChunkTx` și callback-urile de finalizare: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; înainte de transmiterea întârziată a antetului, se pot apela încă `header`, `set_cookie` și `set_status`; la finalul fluxului, callback-ului i se transmit `StreamDone` și `StreamOutcome`.
- `Layer` și `Service`: contractul pentru middleware, care încapsulează serviciul interior prin valoare.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: limitele pentru antetele și corpul cererilor, conexiunile persistente, timpul de așteptare pentru o singură citire, bugetul total pentru antete, fereastra de golire, `with_max_stream_limit` și `with_compress`; `with_head_timeout` setează bugetul total `head_timeout`, care constrânge negocierea TLS, detectarea HTTP/2 în clar, preface-ul de după negociere și intervalul de la primul octet de antet până la antetul complet al cererii; o singură antetă de cerere HTTP/3 este, de asemenea, supusă aceluiași buget; așteptarea inactivă pentru keep-alive pe o conexiune deja stabilită rămâne supusă doar constrângerii `read_timeout`.
## Structura fișierelor

- `src/server.rs`: legarea `Server`, ascultarea, oprirea elegantă și distribuirea protocoalelor.
- `src/router.rs`, `src/layer.rs`: rutare generică, potrivirea metodelor și straturi de middleware.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: tipuri comune precum contextul cererii, corpul cererii și versiunea HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: deciziile de compresie, pool-ul de codificatoare și stratul de politici la nivel de rutare.
- `src/response.rs`, `src/write.rs`: bufferizarea răspunsului, `StreamBody`, `ChunkTx` și bariera de scriere a antetelor.
- `src/h1/`: conexiunea HTTP/1.1 și vizualizarea antetelor; gramatica de segmentare a cadrelor, divizarea câmpurilor și decodarea chunked provin din `hio_http1`, iar `scan.rs` păstrează doar specializările pentru server.
- `src/h2/`: conexiunea HTTP/2 și tabelul de fluxuri; `conn/` este împărțit pe componente de distribuire, cadre, ciclu de viață, pompare și stare.
- `src/h3/`: vizualizarea antetelor HTTP/3 și corutina de scriere.

## Compresie

Funcționalitatea `compress` este activată în mod implicit. Pentru fiecare răspuns, pe baza `Accept-Encoding`, se negociază o codificare din preferințele serverului `zstd`, `br`, `gzip`; răspunsurile mai mici decât `min_len`, cele deja codificate, răspunsurile parțiale, tipurile de medii care sunt deja în format comprimat și răspunsurile marcate cu `no_compress` rămân în clar. Atâta timp cât un răspuns intră în negocierea de conținut (nu este dezactivat, tabelul de preferințe nu este gol, atinge `min_len`, iar statusul și tipul de mediu pot fi codificate), indiferent dacă cererea a specificat sau a corespuns unei codificări suportate de server, se adaugă `Vary: Accept-Encoding`; pentru răspunsurile mai mici decât `min_len`, tipurile de medii necodificabile, `no_compress` și `disabled()` acest câmp nu este scris. În timpul compresiei efective, `ETag`-urile puternice sunt atenuate.

`CompressLayer` modifică politica doar pentru un subarbore: `CompressCfg::disabled()` dezactivează compresia și nu mai trimite `Vary: Accept-Encoding`, iar `min_len`, `pref_li` și parametrii de codificare suprascriu configurația serverului. `with_stack` montează un `CodecStack` personalizat; stratul negociază codificarea corespunzătoare și codifică singur buffer-ele și răspunsurile în flux, atenuează totodată `ETag`-urile puternice și marchează răspunsul; atunci când pipeline-ul de scriere detectează o codificare existentă, o sare și nu efectuează o a doua compresie; dacă clientul nu acceptă codificarea respectivă și se păstrează textul clar, `Vary: Accept-Encoding` este totuși scris. Antetele întârziate pot fi încă modificate înainte de eliberare, prin urmare codificarea personalizată le transmite transparent: nu scrie `Content-Encoding`, nu scrie `Vary` și nu atenuează `ETag`.

Răspunsurile bufferizate sunt comprimate integral; dacă rezultatul comprimat nu este mai mic, se revine la textul original. Pentru răspunsurile în flux, la primirea fiecărui bloc, canalul este golit, codificatorul este descărcat și blocul este scris imediat; fragmentele mici nu trebuie să aștepte umplerea buffer-ului intern de blocuri. Pentru fluxurile cu antete întârziate, după ce capătul de transmitere a fost complet închis, acestea sunt unite într-un singur bloc și se scrie valoarea exactă a `Content-Length`.

Corpul cererilor cu `Content-Encoding` este decodat înainte de a intra în `Ctx::body()`. Se acceptă maximum două niveluri, decodate în ordine inversă; fereastra declarată nu depășește 8 MiB, iar ieșirea decodată nu depășește `SrvCfg::max_body_len`. Codificările necunoscute sau cele imbricate în exces returnează `415`, depășirea limitei de decompresie returnează `413`, iar cadrele corupte returnează `400`; în cazul HTTP/1.1, o eroare închide conexiunea, în timp ce HTTP/2 și HTTP/3 resetează doar fluxul curent.

## TLS

După activarea funcționalității `tls`, transmiteți `hio_tls::TlsAcceptor` către `Server::with_tls`. Dacă nu este activată, nu se adaugă nicio dependență TLS.

## HTTP/2

Activează funcționalitatea `h2`. Compilarea implicită include totuși doar HTTP/1.1; dacă nu este activată, nu se adaugă nicio dependență.

Conexiunile TLS sunt distribuite pe baza ALPN: negocierea `h2` duce la o conexiune HTTP/2, negocierea `http/1.1` sau lipsa unei negocieri de protocol duce la HTTP/1.1, iar celelalte protocoale sunt închise direct. Serverul declară lista de protocoale suportate printr-o constantă integrată:

```rust
// Configurarea de server rustls listează protocoalele ALPN suportate de acest serviciu.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Conexiunile în clar detectează preambulul conexiunii HTTP/2, comparând octeții unul câte unul și oprindu-se la prima nepotrivire. Astfel, cererile HTTP/1.1 scurte pot fi transmise parserului HTTP/1.1 fără a aștepta octeții următori; octeții citiți în timpul detectării sunt retransmiși integral acelui parser.

Funcția de procesare citește `Version::Http2` într-o cerere HTTP/2 și continuă să folosească aceleași `Ctx`, `Router`, `Response`, `StreamBody` și `ChunkTx`. Răspunsul bufferizat este codificat într-un cadru `HEADERS` și cadre `DATA` supuse controlului de flux; răspunsul în flux respectă bariera de întârziere a antetelor înainte de trimiterea antetului, apoi fiecare bloc de date este segmentat în funcție de dimensiunea cadrului primite de la corespondent și de ferestrele de trimitere pe două niveluri (conexiune și flux). Când corespondentul trimite `RST_STREAM`, fluxul respectiv este întrerupt imediat, iar următoarea apelare a `ChunkTx::send` din partea aplicației returnează `StreamClosed`. `SrvCfg::with_max_stream_limit` stabilește limita maximă de fluxuri concurente anunțată extern.

În timpul opririi, conexiunea trimite un `GOAWAY` care conține primul număr de flux refuzat, respinge fluxurile noi și așteaptă finalizarea fluxurilor deja acceptate. După ce tabelul de fluxuri este golit sau expiră fereastra de evacuare, conexiunea este închisă.

## HTTP/3

Activarea funcționalității `h3` permite integrarea transportului QUIC și a stivei de protocoale HTTP/3; dacă nu este activată, compilarea nu include niciun cod HTTP/3 sau QUIC.

`Server::serve_h3` leagă un socket UDP pe aceeași adresă cu ascultătorul TCP și gestionează simultan ambele tipuri de transport. Conexiunile HTTP/1.1 și HTTP/2 folosesc TCP, iar conexiunile QUIC folosesc UDP și sunt convertite în fluxuri de cereri HTTP/3. Cele două tipuri de transport partajează același `Router`, același comutator de oprire, precum și aceleași `Ctx`, `Response`, `StreamBody` și `ChunkTx`: funcția de procesare citește `Version::Http3`, iar restul comportamentului este complet identic cu HTTP/1.1 și HTTP/2. Întârzierea antetelor de răspuns și corpul de răspuns în flux utilizează aceeași barieră de scriere a antetelor și aceeași semantică de anulare.

La sfârșitul oricărui ciclu, `serve_h3` oprește celelalte transporturi și returnează eroarea care a determinat încheierea. O oprire normală și finalizarea evacuării QUIC returnează `Ok`.

Configurarea TLS pentru QUIC trebuie să includă `hio_h3::ALPN_H3`. După ce clientul află punctul de acces prin `Alt-Svc`, se conectează prin UDP pe același port.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` și `Response::with_alt_svc` adaugă la răspunsurile HTTP/1.1, HTTP/2 și HTTP/3 câmpul `Alt-Svc: h3=":PORT"; ma=86400`. Dacă răspunsul conține deja un câmp `alt-svc`, valoarea originală este păstrată; dacă portul este 0, se ignoră. Dacă un proxy invers termină QUIC, se poate transmite portul propriu al proxy-ului.

Când clientul trimite `STOP_SENDING` pentru un flux de răspuns, corutina de scriere HTTP/3 este trezită imediat. Aceasta renunță la receptorul corpului de răspuns, iar următoarea apelare a `ChunkTx::send` din partea aplicației returnează imediat `StreamClosed`, astfel încât generatorul RPC în flux nu mai trebuie să aștepte o cerere care nu se va finaliza niciodată.

În timpul unei reporniri la cald, punctul de acces QUIC include în DCID-ul emis de server generația și numărul nucleului. Programul eBPF `SK_REUSEPORT` redirecționează pachetele cu antet scurt din generația veche către socket-ul care deține cheia corespunzătoare, în timp ce noile pachete Initial urmează generația curentă. După declanșarea comutatorului de oprire, punctul de acces vechi trimite un `GOAWAY` cu primul număr de flux refuzat, respinge cererile noi și continuă să deservească toate fluxurile deja acceptate; după ce punctul de acces este evacuat, acesta se închide.
