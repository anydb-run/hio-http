# hio_h3

HTTP/3 i QPACK implementirani na temelju sloja prenosa [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

crate implementira okvire, upravljačke tokove i duplosmjerni tokove zahtjeva iz RFC 9114 te statičku tablicu QPACK-a iz RFC 9204 i ograničenu dinamičku tablicu koju dijele svi zahtjevi unutar iste veze. Svaka veza zauzima samo jednu QUIC vezu, svi tokovi ostaju na pripadnoj jezgri, a u stazi zahtjeva nema `Arc`, zaključaka, `dyn` objekata ni ukutiranih future-a.

## Procjena učinka

Završna usporedba provodi se poslužiteljem s dvostrukim stackom [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Pokrenuto na lokalnom stroju; sve vrijednosti u terminalu su stvarno izmjerene:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Ključna značajka

- Implementirani su okviri `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` i `MAX_PUSH_ID` prema RFC 9114.
- Prvi okvir upravljačkog toka mora biti `SETTINGS`, odbijaju se ponovljeni ključni jednosmjerni tokovi, a novi zahtjevi odbijaju se prema broju toka navedenom u `GOAWAY`.
- Klijent nikada ne deklarira `MAX_PUSH_ID`; primljeni `PUSH_PROMISE` ili guraći tok zatvara vezu s `H3_ID_ERROR`, a poslužitelj koji primi `PUSH_PROMISE` odbija s `H3_FRAME_UNEXPECTED`.
- Nepoznati tipovi okvira, GREASE tipovi okvira i nepoznate postavke sigurno se ignoriraju; brojevi okvira rezervirani za HTTP/2 odbijaju se s `H3_FRAME_UNEXPECTED`.
- Statička tablica QPACK-a, prefiksni cijeli brojevi, Huffmanove niske zajedničke s [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), jednosmjerni tokovi kodača i dekodera, umetanje u dinamičku tablicu, kopiranje, kružno isključivanje, potvrde segmenata, poništavanje toka i povećanje brojača umetanja. Duga polja imena i vrijednosti polja koja nisu Huffman-irana direktno se referencir
- Kada broj umetanja potreban za segment polja još nije dostignut, čeka se kodirni tok suprotne strane; čim stavke stignu, odmah se dekodiraju, uz poštivanje navedenog gornjeg praga za blokirane tokove.
- Kodirer s potvrdom segmenta povećava brojčani pokazatelj primljenih umetanja, a nakon što se iscrpi prozor stavki dinamičke tablice uz taj pokazatelj, više ne umetka stavke u dinamičku tablicu; Required Insert Count neće biti protumačen na drugom kraju kao vrijednost s prelijevanjem.
- Tipovi veza servera i klijenta pružaju zaglavlja zahtjeva, tijelo zahtjeva u toku, trailere, odgovore u toku i `GOAWAY`.
- Server zasebno parsira zaglavlja zahtjeva za svaki tok zahtjeva, pa spora zaglavlja ne blokiraju tokove prihvaćene nakon njih.
- Kada se nepročitano tijelo zahtjeva ili odgovora odbaci, suprotnoj strani šalje se `STOP_SENDING`, a oslobađaju se kvote za kontrolu toka tokova i veze.
- `read_timeout` ograničava samo rukovanje jednosmjernim tokom te pojedinačno čitanje toka zahtjeva ili odgovora; uspostavljeni upravljački tokovi i QPACK-ovi tokovi mogu dugo ostati neaktivni, pa to nije vremenski rok neaktivnosti veze.
- `head_timeout` ograničava ukupno vrijeme od početka čitanja jednog potpunog zaglavlja (uključujući čekanje prvog bajta) do dovršetka dekodiranja polja, uključujući i čekanje zbog QPACK-ove blokade; spora ili blokirana zaglavlja neće dugo zauzimati zadatak obrade zaglavlja, dok se čitanje tijela i dalje ograničava samo s `read_timeout`.
- Prilikom pisanja odgovora, dok se čeka sljedeći blok, istodobno se prati `STOP_SENDING` suprotne strane; kada se tok otkaže, proizvođač se odmah buši i izlazi.
- Zaglavlja zahtjeva provjeravaju se prema RFC 9114: nazivi polja moraju biti malim slovima, vrijednosti polja ne smiju započinjati niti završavati s SP-om ili HTAB-om, pseudozaglavlja moraju prethoditi redovitim poljima, pseudozaglavlja se ne smiju ponavljati, polja na svakom skoku su zabranjena, a provjerava se i `content-length`.

## Korištenje

Potpuni ispravan primjer nalazi se u `examples/echo.rs`: pokreće QUIC krajnju točku s vlastitim potpisom, obrađuje jedan zahtjev i ispisuje odgovor.

Nakon dovršetka QUIC-ovog rukovanja, server:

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

Klijent:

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

TLS konfiguracija za QUIC mora uključivati `hio_h3::ALPN_H3` u `alpn_protocols`.

## Sučelja

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: postavke iz okvira `SETTINGS` suprotne strane.
- `QpackEncoder` i `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` i `static_entry`: dinamička tablica i statičke stavke iz RFC-a.
- `HeaderField`, `RequestHead`, `ResponseHead` i `validate_field`: dekodirani tipovi zaglavlja i provjera sintakse polja.
- `response_from_field` i `trailer_from_field`: analiziraju odjeljak s zaglavljem odgovora i odjeljak trailer; svako polje podliježe samo jednoj gramatičkoj skeniranju, a `content-length` analizira se unutar istog skeniranja.
- `Error`, `Result`, `code` i `ALPN_H3`: tipovi pogrešaka i konstante protokola.
