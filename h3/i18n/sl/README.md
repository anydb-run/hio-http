# hio_h3

HTTP/3 in QPACK, implementirana na podlagi prenosne plasti [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate implementira okvire, nadzorne tokove in dvosmerne zahtevne tokove iz RFC 9114 ter statično tabelo in omejeno dinamično tabelo, ki jo delijo vse zahteve znotraj iste povezave, iz RFC 9204 QPACK. Vsaka povezava zasede le eno povezavo QUIC, vsi tokovi ostanejo na svojem jedru, v poti zahteve pa ni `Arc`, zaklepov, objektov `dyn` ali zapakiranih futurejev.

## Meritve zmogljivosti

Končna do končne primerjava se izvede z dvosteklnim strežnikom [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Testi se izvajajo lokalno; navedene vrednosti v terminalu so dejanske meritve:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Ključne značilnosti

- Implementirani so okviri `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` in `MAX_PUSH_ID` iz RFC 9114.
- Prvi okvir nadzornega toka mora biti `SETTINGS`; podvojeni ključni enosmerni tokovi se zavrnejo, nove zahtevke pa zavrnemo glede na številko toka v `GOAWAY`.
- Odjemalec nikoli ne določi `MAX_PUSH_ID`; ob prejemu `PUSH_PROMISE` ali potisnjenega toka povezavo zapre s `H3_ID_ERROR`. Strežnik `PUSH_PROMISE` prav tako zavrne s `H3_FRAME_UNEXPECTED`.
- Neznane vrste okvirjev, vrste okvirjev GREASE in neznane postavke nastavitev se varno prezrejo; ohranjene številke okvirjev iz HTTP/2 pa se zavrnejo s `H3_FRAME_UNEXPECTED`.
- QPACK statična tabela, predponni celi števili, skupni Huffmanovi nizi prek [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), enosmerni tokovi kodirnika in dekodirnika, vstavljanje v dinamično tabelo, kopiranje, krožno izrinjanje, potrditve segmentov, preklic toka in povečevanje števca vstavitev. Dolga imena polj in vrednosti polj, ki niso Huffmanovo kodirane, neposredno sklicujejo predpomnilnik okvira HEADERS, brez polju po polje kopiranja.
- Ko število vstavitev, potrebnih za segment polj, še ni doseženo, se čaka na kodirni tok druge strani; ko vnos prispe, se takoj dekodira, pri čemer velja že določena zgornja meja zablokiranih tokov.
- Kodiralec ob potrditvi odseka napreduje števec prejetih vstavitev; ko je okno vstopov dinamične tabele za to številko izčrpano, v dinamično tabelo ne vstavlja več, Required Insert Count pa se na drugi strani ne bo razumel kot navrtana vrednost.
- Vrste strežniške in odjemalske povezave omogočajo zahtevne glave, tokovno zahtevno telo, trailer, tokovni odziv in `GOAWAY`.
- Strežnik za vsak zahtevni tok ločeno analizira zahtevne glave, zato počasne zahtevne glave ne zadržujejo tokov, sprejetih pozneje.
- Ko se neizbrano zahtevno ali odzivno telo zavrne, se drugi strani pošlje `STOP_SENDING`, kar sprosti tok in kvoto za nadzor toka povezave.
- `read_timeout` omejuje le rokovalni postopek enosmernih tokov ter eno samo branje zahtevnega ali odzivnega toka; vzpostavljeni nadzorni tokovi in tokovi QPACK lahko dolgo ostanejo neaktivni, zato ta časovni omejnik ni omejnik neaktivnosti povezave.
- `head_timeout` omejuje skupno trajanje branja celotne glave, od začetka branja (vključno s čakanjem na prvi bajt) do dokončanega dekodiranja polj, vključno s čakanjem zaradi blokade QPACK; počasne ali zablokirane glave zato dolgotrajno ne zasedajo opravila za glave; branje telesa še vedno omejuje le `read_timeout`.
- Med zapisovanjem odziva se ob čakanju na naslednji blok hkrati spremlja `STOP_SENDING` druge strani; ko je tok preklican, se proizvajalec nemudoma prebudi in konča.
- Zahtevne glave se preverjajo v skladu z RFC 9114: imena glav morajo biti z majhnimi črkami, vrednosti polj se ne smejo začeti ali končati s SP ali HTAB, psevdoglave morajo biti pred običajnimi polji, psevdoglave se ne smejo ponavljati, polja hop-by-hop so prepovedana, preverja pa se tudi `content-length`.

## Uporaba

Celoten delujoč primer je v `examples/echo.rs`: zažene QUIC končno točko s samopodpisanim certifikatom, obravnava eno zahtevo in izpiše odziv.

Strežnik po zaključku QUIC rokovalnega postopka:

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

Odjemalec:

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

Konfiguracija TLS za QUIC mora v `alpn_protocols` navajati `hio_h3::ALPN_H3`.

## Vmesniki

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: postavke iz okvirja `SETTINGS` druge strani.
- `QpackEncoder` in `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` in `static_entry`: dinamična tabela in statični vnosi iz RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` in `validate_field`: vrste dekodiranih glavic in sintaktično preverjanje polj.
- `response_from_field` in `trailer_from_field`: razčlenjevanje odseka glave odziva in odseka trailerja; vsako polje se obravnava le enkrat s sintaksno analizo, `content-length` pa se razčleni v isti analizi.
- `Error`, `Result`, `code` in `ALPN_H3`: vrste napak in konstante protokola.
