# hio_h3

HTTP/3 ja QPACK, jotka on toteutettu [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) -siirtokerroksen pohjalta.

Crate toteuttaa RFC 9114:n kehykset, hallintavirrat ja kaksisuuntaiset pyyntövirrat sekä RFC 9204:n QPACK:n staattisen taulukon ja saman yhteyden kaikkien pyyntöjen yhteisesti käyttämän rajallisen dynaamisen taulukon. Jokainen yhteys käyttää vain yhtä QUIC-yhteyttä, kaikki virrat pysyvät omilla ytimillään, eikä pyyntöpolussa ole `Arc`-viittauksia, lukkoja, `dyn`-olioita tai pakattuja futureita.

## Suorituskykyarvio

Vertailu tehdään päästä päähän [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) -kaksipinoisella palvelimella. Testit suoritetaan paikallisesti, ja terminaalissa näkyvät arvot ovat kaikki mitattuja:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Keskeiset ominaisuudet

- Toteuttaa RFC 9114:n `DATA`-, `HEADERS`-, `CANCEL_PUSH`-, `SETTINGS`-, `PUSH_PROMISE`-, `GOAWAY`- ja `MAX_PUSH_ID`-kehykset.
- Hallintavirran ensimmäisen kehyksen on oltava `SETTINGS`. Toistuvat avainyksisuuntaiset virrat hylätään, ja uudet pyynnöt hylätään `GOAWAY`-kehyksessä ilmoitetun virranumeron perusteella.
- Asiakas ei koskaan ilmoita `MAX_PUSH_ID`-arvoa, ja vastaanotettaessa `PUSH_PROMISE`-kehys tai lähetettäessä lähetysvirta yhteys suljetaan `H3_ID_ERROR`-virheellä. Palvelin hylkää vastaanottamansa `PUSH_PROMISE`-kehyksen virheellä `H3_FRAME_UNEXPECTED`.
- Tuntemattomat kehystyypit, GREASE-kehystyypit ja tuntemattomat asetukset sivuutetaan turvallisesti. HTTP/2:lle varatut kehysnumerot hylätään virheellä `H3_FRAME_UNEXPECTED`.
- QPACK:n staattinen taulukko, etuliitteen kokonaisluvut, [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) kautta jaetut Huffman-koodatut merkkijonot, koodaaja- ja dekoodaajan yksisuuntaiset virrat, dynaamisen taulukon sisällytykset, kopioinnit, rengasmuotoinen poistaminen, segmenttien vahvistukset, virran peruutukset sekä sisällytyslukujen lisäämiset. Huffman-koodaamattomat pitkät kenttänimet ja -arvot viittaavat suoraan HEADERS-kehyksen puskuriin, eikä niitä kopioida enää kenttä kerrallaan.
- Kun kenttäsegmentin vaatima sisällytysmäärä ei ole vielä täyttynyt, odotetaan vastaanottavan osapuolen koodausvirtaa. Kun tietue saapuu, se dekoodataan välittömästi, ja prosessi on rajoitettu jo ilmoitetun estyneiden virtojen enimmäismäärällä.
- Kooderi etenee vastaanotettujen lisäysten laskennassa segmenttien vahvistuessa eikä enää lisää dynaamiseen taulukkoon, kun luku yhdessä dynaamisen taulukon lisäysikkunan kanssa on käytetty loppuun. Required Insert Countia ei vastapuolella tulkita kierroslukuarvoksi.
- Palvelin- ja asiakasyhteyden tyypit tarjoavat pyyntöotsakkeet, virtaavat pyyntöruumiit, trailerit, virtaavat vastaukset sekä `GOAWAY`-toiminnon.
- Palvelin lukee jokaisen pyyntövirran otsakkeet erikseen, joten hitaat otsakkeet eivät estä myöhemmin vastaanotettuja virtoja.
- Kun lukematta jäänyttä pyyntö- tai vastausruumista hylätään, vastaanottavalle osapuolelle lähetetään `STOP_SENDING`, jolloin virran ja yhteyden virtakontrollin varaus vapautetaan.
- `read_timeout` rajoittaa vain yksisuuntaisen virran käsittelyä sekä pyyntö- tai vastausvirran yksittäistä lukemista. Jo muodostuneet hallintavirrat ja QPACK-virrat voivat pysyä pitkään hiljaisina, joten kyseessä ei ole yhteyden joutilaanaolon aikakatkaisu.
- `head_timeout` rajoittaa kokonaisen otsakkeen lukemisen aloittamisesta (myös ensimmäisen tavun odotus) kenttien dekoodauksen valmistumiseen kuluvaa kokonaisaikaa, mukaan lukien QPACK:n esteen aiheuttama odotus. Hitaat tai estyneet otsakkeet eivät varaa otsakketehtävää pitkäksi aikaa. Ruumiin lukemiseen vaikuttaa edelleen vain `read_timeout`.
- Vastauksen kirjoittamisen aikana seuraavaa osaa odotettaessa tarkkaillaan samanaikaisesti vastaanottavan osapuolen `STOP_SENDING`-viestiä. Kun virta peruutetaan, tuottaja herätetään välittömästi poistumaan.
- Pyyntöotsakkeet tarkistetaan RFC 9114:n mukaisesti: otsikonimien on oltava pieniä kirjaimia, kenttäarvot eivät saa alkaa tai päättyä SP- tai HTAB-merkkeihin, pseudo-otsakkeiden on tultava ennen tavallisia kenttiä, pseudo-otsakkeita ei saa toistaa, hop-by-hop-kentät ovat kiellettyjä ja `content-length` tarkistetaan.

## Käyttö

Täydellinen toimiva esimerkki on tiedostossa `examples/echo.rs`: se käynnistää itsevarmenteisen QUIC-päätepisteen, käsittelee yhden pyynnön ja tulostaa vastauksen.

Kun QUIC-kättely on valmis, palvelin:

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

Asiakas:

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

QUIC:n TLS-määrityksen on sisällettävä `hio_h3::ALPN_H3` `alpn_protocols`-luettelossa.

## Rajapinnat

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: vastaanottavan osapuolen `SETTINGS`-kehyksen asetukset.
- `QpackEncoder` ja `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` ja `static_entry`: dynaaminen taulukko sekä RFC:n staattiset tietueet.
- `HeaderField`, `RequestHead`, `ResponseHead` ja `validate_field`: Dekoodattujen päällystyyppien ja kenttäsyntaksin validointi.
- `response_from_field` ja `trailer_from_field`: purkavat vastausotsakeen ja trailer-segmentin; jokainen kenttä skannataan grammatiikin mukaan vain kerran, ja `content-length` puretaan samassa skannauksessa.
- `Error`, `Result`, `code` ja `ALPN_H3`: Virhetyypit ja protokollan vakiot.
