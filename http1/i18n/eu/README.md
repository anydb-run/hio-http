[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingelesa](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Txineraz sinplifikatua](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio bezeroak eta zerbitzariak partekatutako HTTP/1.1 byte-geruzako markatzea.

Bi noranzkoek lerro-formatu bera analizatzen dute, beraz segurtasunari sentikorra den analisi-nukleoaren kopia bakarra gordetzen da: atalen lerro-banaketak, aurre-irakurketa-leihoa, chunked transferentziaren deskodetzea eta konexio/geruza atalen trinkotzea. RFC 9110 token-taula eta kontrol-byteen eskaneatzea [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) datoz, HTTP/2 eta HTTP/3ekin partekatuta. Protokolo-geruza bakoitzak bere hasierako lerroa, noranzko-estrategia eta errore-mapeatzea baino ez ditu gordetzen.

## Ezaugarri nagusiak

- Kontrol-byteen eskaneatze partekatuak makina-hitz bakoitzeko zortzi byte eztabaidatzen ditu; token-taula konpilazioan sortzen da.
- Atal-izenak eta atal-balioak irakurketa-leihoan dauden byte-tarteak dira; atalak banatzean ez da edukia kopiatzen.
- Irakurketa-leihoak kontsumitutako posiziora baino ez du aurrera egiten, byteak ez ditu lekualdatzen; buru osoa zuzenean bloke berbereko zero-copy ikuspegi gisa banatzen da.
- Buruen eskaneatzaile inkremental bakarrak lerroko kursorra, CRLF eta lerro-hutsen detekzioa, atal-kopurua eta bi muga gordetzen ditu; bezeroak eta zerbitzariak hasierako lerroa, noranzko-estrategia eta errore-eraikuntza baino ez dituzte ematen.
- `Connection`, `Content-Length` eta `Transfer-Encoding` atalen trinkotzea crate honetan behin bakarrik gauzatzen da; bi muturretan luzera bikoitzeko eta coding ezezaguneko estrategia aukeratu besterik ez da egin behar.
- chunked deskodetzaileak egoera-makina baino ez du gordetzen; irakurketa-leihoa, transferentzia eta denbora-muga konexioak hornitzen ditu.
- Errore-mota bakar batek bereizten ditu kontrabandoa, protokolo-errorea, atal-errorea, gainditzea, EOF, denbora-muga eta transferentzia-hutsunea; bi aldeek beren errore propioetara mapeatzen dituzte.
- `hio_buf`, `hio_exec` eta `hio_trait` baino ez ditu erabiltzen; ez dago transferentzia edo gertaera-begizta jakin batera lotuta.

## Erabilera

Lerro bateko atalak banatu:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name eta field.val sarrerako byteak mailegura hartzen dituzte.
```

Edozein `AsyncReadRent` transferentzian burua irakurri, eta ondoren chunked gorputza:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Irakurketa-leihoa betetzen da buru osoa barne hartu arte, eta ondoren burua banatu.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Byteak deitzaileari ematen zaizkio, eta ondoren kontsumitzen dira.
  body.consume(cnt);
}
```

## Interfazeak

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Tarteak: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Geruzen trinkotzea: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Irakurketa-leihoa: `Recv`.
- Buruen eskaneatzea: `HeadScan`, `HeadLine`.
- Gorputza: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Erroreak: `FrameErr`, `TXT_BARE_LF`, eta bezeroaren eta zerbitzariaren artean partekatutako `text` mezuak.
