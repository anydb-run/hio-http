# hio_h3

HTTP/3 a QPACK implementované na základe transportnej vrstvy [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate implementuje rámce, riadiace toky a obojsmerné toky požiadaviek podľa RFC 9114, ako aj statickú tabuľku QPACK z RFC 9204 a ohraničenú dynamickú tabuľku zdieľanú medzi všetkými požiadavkami v rámci jedného spojenia. Každé spojenie využíva iba jedno spojenie QUIC, všetky toky zostávajú na svojom jadre a cesta požiadavky neobsahuje `Arc`, zámky, `dyn` objekty ani zabalené future.

## Vyhodnotenie výkonu

End-to-end porovnanie sa vykonáva pomocou dvojtokového servera [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Testy sa spúšťajú lokálne a všetky hodnoty v termináli sú výsledkami priameho merania:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Hlavné vlastnosti

- Implementuje rámce `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` a `MAX_PUSH_ID` podľa RFC 9114.
- Prvý rámec riadiaceho toku musí byť `SETTINGS`, opakované kľúčové jednosmerné toky sa odmietajú a nové požiadavky sa odmietajú podľa čísel tokov uvedených v `GOAWAY`.
- Klient nikdy neoznamuje `MAX_PUSH_ID`; pri prijatí `PUSH_PROMISE` alebo push toku uzavrie spojenie s chybou `H3_ID_ERROR`. Server pri prijatom `PUSH_PROMISE` rovnako odmietne spojenie s chybou `H3_FRAME_UNEXPECTED`.
- Neznáme typy rámcov, typy rámcov GREASE a neznáme položky nastavení sa bezpečne ignorujú; rámce s číslami rezervovanými pre HTTP/2 sa odmietajú s chybou `H3_FRAME_UNEXPECTED`.
- QPACK zahŕňa statickú tabuľku, prefixové celé čísla, Huffmanove reťazce zdieľané prostredníctvom [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), jednosmerné toky enkódera a dekódera, vkladanie do dynamickej tabuľky, kopírovanie, kruhové vyraďovanie, potvrdenia segmentov, zrušenie toku a zvyšovanie počtu vložení. Dlhé názvy polí a hodnoty polí, ktoré nie sú Huffmanovo kódované, sa priamo odkazujú na vyrovnávaciu pamäť rámca HEADERS, čím sa eliminovalo kopírovanie po jednotlivých poliach.
- Ak požadovaný počet vložení pre segmenty polí ešte nebolo dosiahnuté, čaká sa na tok enkódera na druhej strane; po doručení položiek sa okamžite dekodujú a proces podlieha už deklarovanému limitu blokovacích tokov.
- Kodér postupne zvyšuje počítadlo prijatých vložení podľa potvrdení segmentov a po vyčerpaní (počítadlo + okno položiek dynamickej tabuľky) do dynamickej tabuľky už žiadne položky nevkladá; Required Insert Count nebude na druhej strane interpretovaný ako preklopená hodnota.
- Typy spojení servera aj klienta poskytujú hlavičky požiadavky, prúdové telá požiadaviek, trailere, prúdové odpovede a `GOAWAY`.
- Server analyzuje hlavičky požiadavky pre každý tok samostatne, takže pomalé hlavičky neblokujú neskôr prijaté toky.
- Ak sa nedočítané telo požiadavky alebo odpovede zahodí, na druhú stranu sa odošle `STOP_SENDING` a uvoľnia sa kvóty riadenia toku a spojenia.
- `read_timeout` obmedzuje iba rukojemný jednosmerného toku a jednotlivé čítania toku požiadavky alebo odpovede; nadviazané riadiace toky a toky QPACK môžu dlho zostať nečinné, preto nejde o časový limit nečinnosti spojenia.
- `head_timeout` obmedzuje celkovú dobu od začiatku čítania celej hlavičky (vrátane čakania na prvý bajt) až po dokončenie dekodovania polí, vrátane čakania pri blokovací QPACK. Pomalé alebo blokované hlavičky tak dlhodobo nezaberajú hlavičkovú úlohu; čítanie tela naďalej podlieha iba `read_timeout`.
- Pri písaní odpovede sa počas čakania na ďalší blok súčasne monitoruje `STOP_SENDING` z druhej strany; po zrušení toku sa výrobca okamžite prebudí a ukončí činnosť.
- Hlavičky požiadavky sa overujú podľa RFC 9114: názvy hlavičiek musia byť malými písmenami, hodnoty polí nesmú začínať ani končiť znakmi SP alebo HTAB, pseudohlavičky musia predchádzať bežným poliam, nesmú sa opakovať, hop-položky sú zakázané a overuje sa aj `content-length`.

## Použitie

Úplný spustiteľný príklad nájdete v `examples/echo.rs`: spustí QUIC endpoint s vlastným podpisom, spracuje jednu požiadavku a vytlačí odpoveď.

Server po dokončení rukojemného postupu QUIC:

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

Klient:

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

Konfigurácia TLS pre QUIC musí v `alpn_protocols` uviesť `hio_h3::ALPN_H3`.

## Rozhrania

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Nastavenia z rámcov `SETTINGS` na druhej strane.
- `QpackEncoder` a `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` a `static_entry`: Dynamická tabuľka a statické položky podľa RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` a `validate_field`: typy dekódovaných hlavičiek a syntaxná kontrola polí.
- `response_from_field` a `trailer_from_field`: analyzujú segment hlavičky odpovede a segment trailera; každé pole sa gramaticky skenuje iba raz a `content-length` sa analyzuje počas toho istého skenovania.
- `Error`, `Result`, `code` a `ALPN_H3`: typy chýb a konštanty protokolu.
