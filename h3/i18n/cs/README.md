# hio_h3

HTTP/3 a QPACK implementované na transportní vrstvě [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Tato crate implementuje snímky, řídicí toky a obousměrné toky požadavků podle RFC 9114, stejně jako statickou tabulku a omezenou dynamickou tabulku sdílenou všemi požadavky v rámci jednoho spojení podle RFC 9204 QPACK. Každé spojení využívá pouze jedno QUIC spojení, všechny toky zůstávají na svém jádře a cesta zpracování požadavku neobsahuje `Arc`, zámky, objekty `dyn` ani zabalené future.

## Hodnocení výkonu

Pro end-to-end srovnání se používá dvoustackový server [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Všechny hodnoty uvedené v terminálu byly naměřeny při provozu na místním stroji:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Klíčové vlastnosti

- Implementace snímků `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` a `MAX_PUSH_ID` podle RFC 9114.
- Prvním snímkem řídicího toku musí být `SETTINGS`; opakované klíčové jednosměrné toky jsou odmítnuty a nové požadavky se odmítají podle čísel toků uvedených v `GOAWAY`.
- Klient nikdy nehlásí `MAX_PUSH_ID`; při obdržení `PUSH_PROMISE` nebo push toku uzavře spojení s chybou `H3_ID_ERROR`. Server při obdržení `PUSH_PROMISE` odmítne s chybou `H3_FRAME_UNEXPECTED`.
- Neznámé typy snímků, typy snímků GREASE i neznámé položky nastavení se bezpečně ignorují; čísla snímků rezervovaná pro HTTP/2 se odmítají s chybou `H3_FRAME_UNEXPECTED`.
- Statická tabulka QPACK, prefixová celá čísla, Huffmanovy řetězce sdílené prostřednictvím [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), jednosměrné toky enkodéru a dekodéru, vkládání do dynamické tabulky, kopírování, kruhové vytlačování, potvrzování segmentů, zrušování toků a inkrementace počtu vkládání. Dlouhé názvy polí a hodnoty polí, které nejsou Huffmanovské, se přímo odkazují na vyrovnávací paměť snímku HEADERS, takže se již nekopírují pole po poli.
- Je-li požadovaný počet vkládání pro segment polí ještě nedosažen, čeká se na tok enkodéru druhé strany; po doručení položek se ihned provede dekódování, přičemž se dodržuje již deklarovaný limit počtu blokových toků.
- Kódovač s každým potvrzením segmentu posouvá přijatý počet vložených položek a po vyčerpání okna položek dynamické tabulky pro daný počet do dynamické tabulky již nic dalšího nevkládá; hodnota Required Insert Count nebude protistranou interpretována jako překlopená hodnota.
- Typy spojení serveru i klienta poskytují hlavičky požadavku, proudové tělo požadavku, trailery, proudové odpovědi a `GOAWAY`.
- Server analyzuje hlavičky požadavku pro každý tok samostatně, takže pomalé hlavičky neblokovají toky přijaté později.
- Když se zahodí neúplně přečtené tělo požadavku nebo odpovědi, odešle se druhé straně `STOP_SENDING` a uvolní se kvóta řízení toku pro daný tok i pro spojení.
- `read_timeout` omezuje pouze jednání ruky jednosměrného toku a jednotlivé čtení toku požadavku nebo odpovědi; již navázané řídicí toky a toky QPACK mohou dlouhodobě zůstat nečinné, nejde tedy o časový limit nečinnosti spojení.
- `head_timeout` omezuje celkovou dobu přečtení celé hlavičky od započátku čtení (včetně čekání na první bajt) po dokončení dekódování polí, zahrnující i čekání při blokování QPACK; pomalé či blokované hlavičky tedy nebudou dlouhodobě zabírat úlohu zpracování hlaviček. Čtení těla nadále omezuje pouze `read_timeout`.
- Při zápisu odpovědi se během čekání na další blok současně monitoruje `STOP_SENDING` od druhé strany; po zrušení toku se producent okamžitě probudí a ukončí práci.
- Hlavičky požadavku se validují podle RFC 9114: názvy hlaviček musí být v malém písmě, hodnoty polí nesmí začínat ani končit znakem SP nebo HTAB, pseudohlavičky musí předcházet běžným polím, nesmí se opakovat, pole Hop-by-Hop jsou zakázána a ověřuje se také `content-length`.

## Použití

Úplný spustitelný příklad najdete v `examples/echo.rs`: spustí QUIC endpoint s vlastním podpisem, zpracuje jeden požadavek a vypíše odpověď.

Po dokončení QUIC jednání ruky server:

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

Konfigurace TLS pro QUIC musí v `alpn_protocols` uvádět `hio_h3::ALPN_H3`.

## Rozhraní

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Nastavení ze snímku `SETTINGS` druhé strany.
- `QpackEncoder` a `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` a `static_entry`: Dynamická tabulka a statické položky podle RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` a `validate_field`: typy dekódovaných hlaviček a validace syntaxe polí.
- `response_from_field` a `trailer_from_field`: analyzují segment hlaviček odpovědi a trailerový segment; každé pole je gramaticky proseknuto pouze jednou a `content-length` je vyhodnoceno v rámci téhož prohledání.
- `Error`、`Result`、`code` a `ALPN_H3`: typy chyb a konstanty protokolu.
