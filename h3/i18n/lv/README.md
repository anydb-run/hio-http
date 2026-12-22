# hio_h3

HTTP/3 un QPACK, kas īstenots, balstoties uz [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transporta slāni.

Šajā crate ir īstenoti RFC 9114 kadrī, vadības plūsmās un divvirzienu pieprasījuma plūsmās, kā arī RFC 9204 QPACK statiskajā tabulā un visos pieprasījumos vienā savienojumā kopīgajā ierobežotajā dinamiskajā tabulā. Katrs savienojums aizņem tikai vienu QUIC savienojumu, visas plūsmas paliek piešķirtajā kodolā, un pieprasījumu ceļā nav `Arc`, slēdžu, `dyn` objektu vai iepakotu future.

## Veiktspējas novērtējums

Galuskārtu salīdzinājums tiek veikts, izmantojot [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) divkāršās protokola kaudzes serveri. Tiek paldīts lokālajā ierīcē, un visas terminālī norādītās vērtības ir faktiski izmērītas:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Galvenās īpašības

- Īsteno RFC 9114 kadrus `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` un `MAX_PUSH_ID`.
- Vadības plūsmas pirmais kadrs obligāti ir `SETTINGS`; atkārtotas svarīgas vienvirziena plūsmas tiek noraidītas, un jauni pieprasījumi tiek noraidīti atbilstoši plūsmas numuram `GOAWAY` kadra.
- Klienta puse nekad nedeklarē `MAX_PUSH_ID`; saņemot `PUSH_PROMISE` vai push plūsmu, savienojums tiek aizvērts ar `H3_ID_ERROR`; servera puse, saņemot `PUSH_PROMISE`, to noraida ar `H3_FRAME_UNEXPECTED`.
- Nezināmi kadru veidi, GREASE kadru veidi un nezināmi iestatījumi tiek droši ignorēti; HTTP/2 rezervētie kadru numuri tiek noraidīti ar `H3_FRAME_UNEXPECTED`.
- QPACK statiskā tabula, prefiksa veseli skaitļi, ar [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) kopīgās Hufmana kodēšanas virknes, kodētāja un dekodētāja vienvirziena plūsmas, dinamiskās tabulas ievietošana, kopēšana, apļveida izspiešana, segmentu apstiprināšana, plūsmas atcelšana un ievietošanas skaitītāja palielināšana. Garie ne-Hufmana lauka nosaukumi un lauka vērtības tieši norāda uz HEADERS kadra buferi, vairs katru lauku nekopējot.
- Kad lauka segmentam nepieciešamais ievietošanas skaitītājs vēl nav sasniegts, tiek gaidīta pretējās puses kodētāja plūsma; tiklīdz ieraksti ierodas, tos nekavējoties dekodē, ievērojot deklarēto bloķēto plūsmu robežu.
- Kodētājs, apstiprinot segmentus, palielina saņemto ievietošanas skaitu, un, kad šis skaitlis kopā ar dinamiskās tablas ierakstu logu ir izsmelts, vairs netiek ievietots dinamiskajā tablā; Required Insert Count pretējā puse neuztvers kā pārplūšanas vērtību.
- Servera un klienta savienojuma tipi nodrošina pieprasījuma galvenes, straumētu pieprasījuma ķermeni, trailerus, straumētu atbildi un `GOAWAY`.
- Serveris katram pieprasījuma plūsmas virzienam atsevišķi parsē pieprasījuma galvenes; lēnas galvenes nebloķē vēlāk pieņemtās plūsmas.
- Ja nepilnībā izlasīts pieprasījuma vai atbildes ķermenis tiek noraidīts, pretējai pusei tiek nosūtīts `STOP_SENDING`, atbrīvojot plūsmu un savienojuma plūsmas kontroles kvotu.
- `read_timeout` ierobežo tikai vienvirziena plūsmas saskaņošanu un vienu lasīšanas darbību pieprasījuma vai atbildes plūsmā; jau izveidotās vadības plūsmas un QPACK plūsmas var ilgstoši palikt klusās, tāpēc tas nav savienojuma neaktivitātes laika pārsniegums.
- `head_timeout` ierobežo kopējo laiku, kas nepieciešams pilnīgas galvenes izlasīšanai — no lasīšanas sākuma (ieskaitot pirmā baita gaidīšanu) līdz lauku dekodēšanas pabeigšanai —, tostarp QPACK bloķēšanas gaidīšanu; lēnas vai bloķētas galvenes ilgstoši neaizņem galvenes uzdevumu; body lasīšanu joprojām ierobežo tikai `read_timeout`.
- Atbildes rakstīšanas laikā, gaidot nākano bloku, vienlaikus tiek uzraudzīta pretējās puses `STOP_SENDING`; plūsmas atcelšanas gadījumā ražotājs tiek nekavējoties modināts, lai tas izietu.
- Pieprasījuma galvenes tiek validētas saskaņā ar RFC 9114: galvenes nosaukumiem jābūt mazajiem burtiem, lauka vērtībām nedrīkst sākties ar SP vai HTAB un nedrīkst beigties ar tiem, pseidogalvenēm jābūt pirms parastajiem laukiem, pseidogalvenes nedrīkst atkārtoties, starpstacijas lauki ir aizliegti, un tiek pārbaudīts `content-length`.

## Izmantošana

Pilnu darbojošos piemēru skatiet `examples/echo.rs`: tas palaiž pašparakstītu QUIC galapunktu, apstrādā vienu pieprasījumu un izdrukā atbildi.

Serveris pēc QUIC saskaņošanas pabeigšanas:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Klients:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

QUIC TLS konfigurācijā `alpn_protocols` obligāti jābūt norādītam `hio_h3::ALPN_H3`.

## Saskarne

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: iestatījumi pretējās puses `SETTINGS` kadrā.
- `QpackEncoder` un `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` un `static_entry`: dinamiskā tabula un RFC statiskie ieraksti.
- `HeaderField`, `RequestHead`, `ResponseHead` un `validate_field`: dekodēto galvenes tipu un lauku sintakses validācija.
- `response_from_field` un `trailer_from_field`: analizē atbildes galvenes un trailer segmentus; katrs lauks tiek gramatiski skenēts tikai vienu reizi, un `content-length` tiek analizēts tajā pašā skenēšanas reizē.
- `Error`, `Result`, `code` un `ALPN_H3`: kļūdu tipi un protokola konstantes.
