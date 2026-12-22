[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Englanti](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Yksinkertaistettu kiina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

HTTP/1.1-baittikerroksen kehyksitys, jota hion asiakas- ja palvelinpuoli käyttävät yhteisesti.

Molemmat suunnat analysoivat samaa merkkimuotoa, joten turvallisuudelle herkkä analyysiydin säilytetään vain yhdessä: kenttärivien jakaminen, ennakolukuikkuna, chunked-siirron dekoodaus sekä yhteys- ja kehyksyskenttien taittaminen. RFC 9110:n token-taulukko ja ohjausmerkkien skannaus perustuvat [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) -moduuliin, ja niitä käytetään yhteisesti HTTP/2:n ja HTTP/3:n kanssa. Jokainen protokollakerros säilyttää vain omat aloitusrivinsä, suuntapolitiikan ja virhekartoituksensa.

## Keskeiset ominaisuudet

- Yhteinen ohjausmerkkien skannaus tarkistaa kerrallaan kahdeksan baittia koneen sanan koossa, ja token-taulukko generoidaan käännösaikana.
- Kentännimet ja -arvot ovat lukuikkunassa sijaitsevia baittivälejä, eikä kenttien jakaminen kopioi sisältöä.
- Lukuikkunan kulutettu kohta etenee, mutta baitteja ei siirretä; täydellinen otsikko jaetaan suoraan saman muistilohkon nollakopiointinäkymiksi.
- Ainoa inkrementaalinen otsikkoskanneri hallitsee rivikursorin, CRLF:n ja tyhjän rivin tunnistuksen, kenttien luvut sekä kaksi ylärajaa. Asiakas- ja palvelinpuoli tarjoavat vain aloitusrivin, suuntapolitiikan ja virherakenteen.
- `Connection`-, `Content-Length`- ja `Transfer-Encoding`-kenttien taittaminen toteutetaan tässä crate-kirjastossa kerran; molemmat päät valitsevat vain toistuvan pituuden ja tuntemattoman koodauksen politiikan.
- Chunked-dekooderi tallentaa vain tilakoneen; lukuikkunan, siirron ja aikakatkaisun tarjoaa yhteys.
- Yksi virhetyyppi erottaa response smugglingin, protokollavirheet, kenttävirheet, rajaylitykset, EOF:n, aikakatkaisun ja siirtovirheet; kumpikin pää kartoittaa ne omiin virhetyyppeihinsä.
- Riippuu vain moduuleista `hio_buf`, `hio_exec` ja `hio_trait`; ei sido tiettyyn siirto- tai tapahtumasykliin.

## Käyttö

Kenttien jakaminen yhdeltä riviltä:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ja field.val lainaavat syötteen baitteja.
```

Otsikon luku mistä tahansa `AsyncReadRent`-siirrosta, jonka jälkeen chunked-sisällön luku:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Täytetään lukuikkunaa, kunnes se sisältää täydellisen otsikon, ja eritellään sitten otsikko.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Baitit luovutetaan kutsujalle ja kulutetaan sen jälkeen.
  body.consume(cnt);
}
```

## Rajapinnat

- Grammatiikka: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Välit: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Kehyksistystaittaminen: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lukuikkuna: `Recv`.
- Otsikkoskannaus: `HeadScan`, `HeadLine`.
- Sisältö: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Virheet: `FrameErr`, `TXT_BARE_LF` sekä asiakas- ja palvelinpuolen yhteiset `text`-tekstit.
