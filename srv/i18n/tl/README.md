# hio_srv

Ang HTTP server ng hio ay nagbibigay ng HTTP/1.1 bilang default, at maaaring i-enable ang HTTP/2 at HTTP/3 sa pamamagitan ng mga feature.

Ang mga request header ay ini-parse on-site sa loob ng read window; ang routing at middleware ay pinagsasama bilang isang generic type sa compile time; sinusuportahan ng response ang one-time buffering at streaming push. Ang bawat koneksyon ay nananatili sa core na tumanggap dito, at walang `Arc`, lock, `dyn` object, o boxed future sa request path.

## Mga pangunahing feature

- Zero-copy na pag-parse ng request header: ang mga field name at value ay mga byte span sa loob ng read window, at hindi kinokopya bilang `String`; ang SIMD scanning, RFC 9110 token table, at chunked decoding ay mula sa `hio_http1`, at kapwa ginagamit ang parehong security kernel ng client.
- Mahigpit na pag-iwas sa request smuggling: tinatanggihan ang sabay na pagkakaroon ng `Content-Length` at `Transfer-Encoding`, paulit-ulit na haba, obs-fold, at mga control character; nililimitahan din ang laki ng request header at bilang ng mga field.
- Sinusuportahan ang empty request body, `Content-Length`, at `Transfer-Encoding: chunked` na mga request body; lahat ay iisang-decode bilang `LocalBuf`.
- Ang `H1Conn` ay maaaring magbasa ng request body sa isang `LocalBuf`, o maglabas nito nang pa-batch; kinokolekta ng `Router` path ang buong request body bago i-distribute, kaya ang handler ay laging nakakatanggap ng kumpletong nilalaman.
- Sinusuportahan ng response ang one-time buffering at chunked streaming push; ang handle para sa streaming send ay `ChunkTx`.
- Sa default, naka-enable ang response compression (`zstd` > `br` > `gzip`); iisang set ng desisyon ang ginagamit para sa HTTP/1.1, HTTP/2, at HTTP/3, muling ginagamit ang mga encoder ayon sa core. Awtomatikong idinaragdag ang `Vary: Accept-Encoding`, pinapahina ang malakas na `ETag`, at agad na inilalabas ang mga streaming response.
- Sa default, dine-decode ang request body na may `Content-Encoding`, na may dobleng limitasyon: 8 MiB na window at `SrvCfg::max_body_len`; kapag nabigo, magbabalik ito ng `415`, `413`, o `400`.
- Sinusuportahan ng `StreamBody::deferred` at `ChunkTx::write_head` ang delayed flushing ng response header; ang synchronous na `ChunkTx::release_head` ay para gamitin ng `Drop` guard, at parehong maaaring magpatupad ng write-header barrier sa upper layer.
- Kapag nabigo ang pagsulat sa koneksyon, agad na isasara ang channel at agad ring nagkakaroon ng error ang pagpapadala ng `ChunkTx`; maaaring maghintay ang `ChunkTx::closed` sa abiso ng pagsasara ng write-end para ma-cancel agad ang upstream task.
- Magrehistro ng mga callback sa pagtatapos ng stream gamit ang `StreamBody::on_done` at `Response::on_stream_done`; kapag normal na natapos ang stream, itinigil ng kabilang panig, o nagkaroon ng error sa pagsulat, matatanggap ang huling estado, bilang ng mga naipadalang byte, at `StreamOutcome`. Kapag maraming rehistro, isasagawa ang mga ito nang sunud-sunod.
- Itinatala ng server sa pamamagitan ng `hio_srv::conn` log target ang mga connection-level handshake, timeout sa pag-parse ng header, at protocol framing errors.
- Sinusuportahan ng generic na `Router` ang `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, at `layer`.
- Opsyonal na `tls` feature, na kumukumpleto ng server-side handshake gamit ang `hio_tls`.
- Opsyonal na `h2` feature, na nagbibigay ng HTTP/2 server: HPACK, multiplexed streams, flow control, `PRIORITY` parsing, `PING`, `RST_STREAM`, at `GOAWAY`.
- Opsyonal na `h3` feature, na nagbibigay ng HTTP/3 server gamit ang `hio_quic`: RFC 9114 frames, RFC 9204 QPACK, dual-stack TCP at UDP listening sa iisang port, at `Alt-Svc` discovery. Kapag naka-off ang feature na ito, walang anumang HTTP/3 o QUIC code ang iko-compile.
- Ang mga TLS connection ay idinidistribute ayon sa ALPN; para sa mga plaintext connection, sinusuri muna ang h2c connection preamble, at ang mga HTTP/1.1 request ay hindi na kailangang maghintay sa preamble bago ipasa sa HTTP/1.1 parser.
- Ang streaming response ng HTTP/2 ay gumagamit pa rin ng `ChunkTx` at delayed-header barrier, kasama ang flow-control backpressure; kapag ni-reset ng peer ang stream, agad na itinitigil ang business-side processing.
- Ang eleganteng pag-shutdown ay isinasagawa sa pamamagitan ng Ctrl+C/SIGTERM latch na ibinibigay ng `hio_signal::ShutdownFlag` at `watch_ctrl_c`, habang hinihintay na matapos ang mga kasalukuyang koneksyon sa loob ng drain window.

## Paggamit

Ang sumusunod na halimbawa ay tumutugma sa `examples/hello.rs`.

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

Ang crate na ito ay nagbibigay lamang ng explicit receive-driven na `Server::on` at `Server::with_listener`. Ang implicit na `bind` at `with_ctrl_c` na kumukuha ng kasalukuyang runtime ay ibinibigay ng facade na [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), upang maiwasan ang reverse dependency ng protocol package sa facade.

## Mga interface

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; ang QUIC endpoint at QPACK table parameters ng `serve_h3` ay kinukuha ang connection limit at timeout mula sa `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; i-install gamit ang `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; isang layer ng compression policy sa antas ng route na maaaring mag-overwrite ng compression configuration para sa isang subtree, o mag-mount ng static na `CodecStack` na binubuo ng mga custom na `Codec`.
- `StreamBody`, `ChunkTx`, at mga completion callback: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; bago ipadala ang delayed header, maaari pa ring tawagin ang `header`, `set_cookie`, at `set_status`. Sa pagtatapos ng stream, ipapasa sa callback ang `StreamDone` at `StreamOutcome`.
- `Layer` at `Service`: middleware contract na nagwa-wrap ng inner service ayon sa value.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: mga limitasyon sa request header at request body, persistent connection, timeout sa bawat read, kabuuang budget para sa buong header, flush window, `with_max_stream_limit`, at `with_compress`; itinatag ng `with_head_timeout` ang `head_timeout` na kabuuang budget para sa header, na kumokontrol sa TLS handshake, plaintext HTTP/2 detection, preface pagkatapos ng handshake, at mula sa unang header byte hanggang sa kumpletong request header; ang isang request header sa HTTP/3 ay napapailalim din sa parehong budget. Ang idle wait para sa keep-alive sa isang naitatag na koneksyon ay sumasailalim pa rin lamang sa `read_timeout`.
## Layout ng file

- `src/server.rs`: binding, listening, eleganteng pag-shutdown, at protocol distribution ng `Server`.
- `src/router.rs`, `src/layer.rs`: generic routing, method matching, at middleware layers.
- `src/ctx.rs`, `src/body.rs`, `src/http.rs`: mga karaniwang type para sa request context, request body, at bersyon ng HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: desisyon sa compression, pool ng mga encoder, at layer ng policy sa antas ng route.
- `src/response.rs`, `src/write.rs`: buffered response, `StreamBody`, `ChunkTx`, at write-header barrier.
- `src/h1/`: koneksyon at header view para sa HTTP/1.1; ang frame grammar, field splitting, at chunked decoding ay galing sa `hio_http1`, habang ang `scan.rs` ay nagpapanatili lamang ng mga espesyalisasyon para sa server.
- `src/h2/`: koneksyon at stream table para sa HTTP/2; ang `conn/` ay hinati ayon sa dispatch, frame, lifecycle, pump, at state.
- `src/h3/`: header view at write coroutine para sa HTTP/3.

## Compression

Sa default, naka-enable ang `compress` feature. Para sa bawat response, pipiliin sa server ang isang encoding mula sa `zstd`, `br`, at `gzip` ayon sa `Accept-Encoding`; mananatiling plaintext ang mga response na mas maliit sa `min_len`, mayroon nang encoding, range response, media type na naka-compress na, at mga response na may markang `no_compress`. Hangga't sumasailalim ang response sa content negotiation (hindi naka-disable, hindi empty ang preference table, umabot sa `min_len`, at maaaring i-encode ang status at media type), idadagdag ang `Vary: Accept-Encoding` anuman ang deklarasyon o pagtutugma ng request sa mga supported na encoding ng server; hindi isinusulat ang field na ito para sa mga response na mas maliit sa `min_len`, hindi ma-encode na media type, `no_compress`, at `disabled()`. Sa aktwal na compression, pinapahina ang malakas na `ETag`.

Ang `CompressLayer` ay binabago lamang ang policy ng isang subtree: pinapatay ng `CompressCfg::disabled()` ang compression at hindi na nagpapadala ng `Vary: Accept-Encoding`; ino-overwrite ng `min_len`, `pref_li`, at mga parameter ng encoding ang configuration ng server. Ang `with_stack` ay nagmo-mount ng custom na `CodecStack`; ang layer na ito ang mag-negotiate ng kaukulang encoding at mag-encode mismo ng buffered at streaming response, habang pinapahina rin ang malakas na `ETag` at minamarkahan ang response; kapag nakita na ng write pipeline na mayroon nang encoding, lalaktawan nito ang pangalawang compression. Kapag hindi tinanggap ng client ang encoding at nanatiling plaintext, isusulat pa rin ang `Vary: Accept-Encoding`. Bago i-release ang delayed header, maaari pa ring baguhin ang status at mga header, kaya't direktang ipinapasa ang custom encoding nang walang pagbabago: hindi isinusulat ang `Content-Encoding`, hindi isinusulat ang `Vary`, at hindi pinapahina ang `ETag`.

Ini-compress ang buong buffered response bilang isang bloke; kung hindi ito lumiliit pagkatapos ng compression, ibabalik ang orihinal na data. Para sa streaming response, sa tuwing may matatanggap na isang block, uubusin ang channel, ilalabas ang encoder, at agad itong isusulat; hindi kailangang hintayin ng maliliit na chunk na mapuno ang internal block buffer. Kapag ganap nang isinara ng sender ang delayed-header stream, pagsasamahin ito sa isang bloke at isusulat ang eksaktong `Content-Length`.

Ang request body na may `Content-Encoding` ay dine-decode bago pumasok sa `Ctx::body()`. Hanggang dalawang layer ang tinatanggap at dine-decode nang pabaliktad; hindi dapat lumampas sa 8 MiB ang deklaradong window, at hindi dapat lumampas sa `SrvCfg::max_body_len` ang output ng decoding. Magbabalik ng `415` ang hindi kilala o masyadong nested na encoding, `413` ang pag-expand na lumampas sa limitasyon, at `400` ang sira na frame; pagkatapos ng error sa HTTP/1.1, isasara ang koneksyon, habang sa HTTP/2 at HTTP/3, i-reset lamang ang kasalukuyang stream.

## TLS

Kapag naka-enable ang `tls` feature, ipasa ang `hio_tls::TlsAcceptor` sa `Server::with_tls`. Kapag hindi naka-enable, hindi idadagdag ang TLS dependency.

## HTTP/2

I-enable ang `h2` feature. Ang default build ay naglalaman pa rin lamang ng HTTP/1.1, at walang idadagdag na dependency kapag hindi naka-enable.

I-distribute ang mga TLS connection batay sa ALPN: kung `h2` ang na-negotiate, pumasok sa HTTP/2 connection; kung `http/1.1` ang na-negotiate o walang protocol na na-negotiate, pumasok sa HTTP/1.1; kung ibang protocol, isara agad. Idinideklara ng server ang listahan ng mga sinusuportahang protocol gamit ang built-in na constant:

```rust
// Inililista ng server configuration ng rustls ang mga ALPN protocol na sinusuportahan ng serbisyong ito.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Ang mga plaintext connection ay magde-detect ng HTTP/2 connection preamble, ikukumpara ito byte by byte, at hihinto sa unang hindi pagkakatugma. Dahil dito, hindi na kailangang maghintay ng maikling HTTP/1.1 request sa mga susunod na byte bago ito ipasa sa HTTP/1.1 parser; ang mga byte na nabasa habang nagde-detect ay direktang i-replay sa parser na iyon.

Kapag nabasa ng handler function ang `Version::Http2` sa isang HTTP/2 request, ipagpapatuloy nito ang paggamit ng parehong `Ctx`, `Router`, `Response`, `StreamBody`, at `ChunkTx`. Iko-encode ang buffered response bilang isang `HEADERS` frame at mga `DATA` frame na limitado ng flow control; sa streamed response, susunod ang delayed header barrier bago maipadala ang mga header, at pagkatapos ay hahatiin ang bawat data block ayon sa laki ng frame ng peer at sa send window sa antas ng koneksyon at stream. Kapag nagpadala ang peer ng `RST_STREAM`, agad na ititigil ang stream na iyon; sa susunod na `ChunkTx::send` sa business side, magbabalik ito ng `StreamClosed`. Itinatakda ng `SrvCfg::with_max_stream_limit` ang publicly exposed na hangganan ng concurrent streams.

Sa pag-shutdown, magpapadala ang koneksyon ng `GOAWAY` na naglalaman ng unang refused stream number, tatanggihan ang mga bagong stream, at maghihintay na makumpleto ang mga natanggap na stream; pagkatapos malinis ang stream table o mag-expire ang drain window, isasara ang koneksyon.

## HTTP/3

Sa pag-enable ng `h3` feature, maaaring ipag-ugnay ang QUIC transport at HTTP/3 protocol stack; kapag hindi naka-enable, walang HTTP/3 o QUIC code sa build.

Ibinibigkis ng `Server::serve_h3` ang isang UDP socket sa parehong address na pinapansin ng TCP listener, at sabay na pinapatakbo ang dalawang transport. Ang mga koneksyong HTTP/1.1 at HTTP/2 ay dumadaan sa TCP, habang ang mga koneksyong QUIC ay dumadaan sa UDP at kino-convert sa mga HTTP/3 request stream. Parehong ginagamit ng dalawang transport ang iisang `Router`, iisang shutdown switch, at iisang set ng `Ctx`, `Response`, `StreamBody`, at `ChunkTx`: kapag nabasa ng handler function ang `Version::Http3`, ang natitirang gawi ay eksaktong kapareho ng sa HTTP/1.1 at HTTP/2. Ang delayed response header at streamed response body ay gumagamit pa rin ng parehong write-header barrier at cancellation semantics.

Sa pagtatapos ng anumang loop, ititigil ng `serve_h3` ang mga natitirang transport at ibabalik ang error na naging sanhi ng pagtatapos. Ang normal na shutdown at pagkumpleto ng QUIC drain ay magbabalik ng `Ok`.

Dapat isama sa TLS configuration ng QUIC ang `hio_h3::ALPN_H3`. Matapos malaman ng client ang endpoint sa pamamagitan ng `Alt-Svc`, kokonekta ito sa parehong port gamit ang UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

Idadagdag ng `Server::with_alt_svc` at `Response::with_alt_svc` ang `Alt-Svc: h3=":PORT"; ma=86400` sa mga response ng HTTP/1.1, HTTP/2, at HTTP/3. Kung mayroon nang `alt-svc` field ang response, pananatilihin ang orihinal na value; kung 0 ang port, babalewalain ito. Kung ang reverse proxy ang nagte-terminate ng QUIC, ipasa lang ang sariling port ng proxy.

Kapag nagpadala ang client ng `STOP_SENDING` sa response stream, agad na magigising ang HTTP/3 write coroutine. Itatapon ng write coroutine ang receiver ng response body, at sa susunod na `ChunkTx::send` sa business side, agad itong magbabalik ng `StreamClosed`; hindi na kailangang maghintay ang streamed RPC generator sa isang request na hindi na talaga makakumpleto.

Sa panahon ng hot restart, dala ng QUIC endpoint ang generation at core number sa DCID na inilabas ng server. Ibinabalik ng eBPF `SK_REUSEPORT` program ang mga short-header packet mula sa lumang generation sa socket na may hawak ng key nito, habang ang mga bagong Initial packet ay
