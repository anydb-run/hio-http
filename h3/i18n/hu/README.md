# hio_h3

Az [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) transzportrétegen alapuló HTTP/3 és QPACK megvalósítás.

A crate megvalósítja a RFC 9114 szerinti kereteket, vezérlési folyamatokat és kétirányú kérési folyamatokat, valamint a RFC 9204 QPACK statikus táblázatát és az ugyanazon a kapcsolaton belüli összes kérés által megosztott, korlátos dinamikus táblázatot. Minden kapcsolathoz csupán egyetlen QUIC-kapcsolat tartozik, az összes folyamat a hozzá tartozó magon marad, a kérés útvonalán pedig nincs `Arc`, zár, `dyn` objektum vagy dobozolt future.

## Teljesítményértékelés

Végponttól végpontig terjedő összehasonlítást végzünk a [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) kettős protokollokú szerverével. A teszteket helyben futtattuk, a terminálban látható értékek mind tényleges mérésekből származnak:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Főbb jellemzők

- Megvalósítja a RFC 9114 szerinti `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` és `MAX_PUSH_ID` kereteket.
- A vezérlési folyamat első kerete kötelezően `SETTINGS` kell legyen; a duplikált kulcsfontosságú egyirány
- A kliens soha nem deklarálja a `MAX_PUSH_ID`-t; `PUSH_PROMISE` üzenet vagy pushfolyam érkezése esetén `H3_ID_ERROR` hibaüzenettel zárja le a kapcsolatot. A szerver `PUSH_PROMISE` üzenet kapása esetén továbbra is `H3_FRAME_UNEXPECTED` hibaüzenettel utasítja el.
- Az ismeretlen kerettípusokat, a GREASE kerettípusokat és az ismeretlen beállítási elemeket biztonságosan figyelmen kívül hagyják; az HTTP/2 által fenntartott keretszámozásokat `H3_FRAME_UNEXPECTED` hibaüzenettel utasítják el.
- QPACK statikus tábla, előtagolt egész számok, a [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) révén közös Huffman-karakterláncok, kódoló és dekódoló egyirányú folyamok, dinamikus táblába való beillesztés, másolás, körkörös kizárás, szakaszeres visszaigazolás, folyamatmegszakítás és beillesztési szám növelése. A Huffman-kódolást nem használó hosszú mezőneveket és mezőértékeket közvetlenül a HEADERS-keret pufferére hivatkozva kezelik, mezőről mezőre másolás nélkül.
- Amikor a mezőszakaszhoz szükséges beillesztési szám még nem érkezett meg, a másik oldali kódoló folyamára vár; az elem megérkezése után azonnal dekódol, miközben a deklarált blokkoltfolyamat-felső határhoz igazodik.
- A kódoló a szakaszok megerősítésével előrehalad a fogadott beillesztési számlálóban, és ha ez a számláló plusz a dinamikus táblázat bejegyzésablaka kimerül, már nem illeszt be elemeket a dinamikus táblázatba; a Required Insert Count értéket a másik fél nem értelmezi átfordult számként.
- A szerver- és klienskapcsolat-típusok kérésfejléceket, folyamatos kéréstestet, trailert, folyamatos választ és `GOAWAY` üzenetet biztosítanak.
- A szerver minden kérésfolyamot külön elemzve dolgoz fel kérésfejléceket; a lassú kérésfejléc nem blokkolja a később fogadott folyamatokat.
- Amikor egy befejezetlen kéréstest vagy választestet eldobják, a másik oldalnak `STOP_SENDING` üzenetet küldenek, felszabadítva a folyamati és kapcsolati áramszabályozási keretet.
- A `read_timeout` kizárólag az egyirányú folyamat-kezelést és a kérés- vagy válaszfolyam egyetlen olvasási műveletét korlátozza; a már létező vezérlő- és QPACK-folyamok hosszú ideig néma állapotban maradhatnak, ezért ez nem a kapcsolat inaktivitási időtúllépését jelenti.
- A `head_timeout` egy teljes fejléc olvasásának megkezdésétől (az első bájt várakozásával együtt) a mezők dekódálásának befejezéséig tartó teljes időtartamát korlátozza, QPACK-blokkolási várakozással együtt; a lassú vagy blokkolt fejlécek nem foglalják el hosszú ideig a fejlécfeldolgozást. A test olvasását továbbra is kizárólag a `read_timeout` korlátozza.
- A válaszírás a következő adagra várakozás közben egyidejűleg figyelik a másik oldali `STOP_SENDING` üzenetet; a folyamat megszűnésére azonnal felébreszik a termelőt a kilépéshez.
- A kérésfejléceket az RFC 9114 szerint ellenőrzik: a fejlécnév kisbetűs legyen, a mezőérték ne kezdődhessen és ne végződhessen SP-vel vagy HTAB-bal, a pszeudo-fejléceknek a szabályos mezők előtt kell szerepelniük, a pszeudo-fejlécek nem ismétlődhetnek, a hop-by-hop mezők tiltottak, valamint ellenőrzik a `content-length`-ot is.

## Használat

Teljes, futtatható példa az `examples/echo.rs`-ben található: önhitelesített QUIC-pontot indít, feldolgoz egy kérést, és kiírja a választ.

A szerver a QUIC-kezelés befejezése után:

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

A kliens:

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

A QUIC TLS-beállításának az `alpn_protocols` listában tartalmaznia kell a `hio_h3::ALPN_H3`-t.

## Interfész

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: a másik oldali `SETTINGS`-keretben szereplő beállítások.
- `QpackEncoder` és `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` és `static_entry`: dinamikus tábla és RFC szerinti statikus bejegyzések.
- `HeaderField`, `RequestHead`, `ResponseHead` és `validate_field`: a dekódolt fejléctípusok és mezőszintaxis-ellenőrzés.
- `response_from_field` és `trailer_from_field`: a válasz fejléceinek és trailer szakaszainak feldolgozásakor minden mezőt egyetlen nyelvtani átvizsgálással dolgoznak fel, a `content-length` pedig ugyanabban az átvizsgálási menetben kerül értelmezésre.
- `Error`, `Result`, `code` és `ALPN_H3`: hibatípusok és protokollállandók.
