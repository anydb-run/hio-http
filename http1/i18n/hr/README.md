[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Pojednostavljeni kineski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio klijent i poslužitelj dijele isti HTTP/1.1 bajtni sloj za fragmentaciju.

Oba smjera analiziraju isti format linija, pa sigurnosno osjetljivo jezgro za analizu čuva se samo jednom: razdvajanje poljskih redova, prozor za predčitanje, dekodiranje chunked prijenosa te spajanje polja veze i fragmentacije. Tablica tokena i skeniranje kontrolnih bajtova iz RFC 9110 preuzete su iz [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) i dijele se s HTTP/2 i HTTP/3. Svaki protokolni sloj zadržava samo vlastiti početni redak, strategiju smjera i preslikavanje pogrešaka.

## Ključne značajke

- Zajedničko skeniranje kontrolnih bajtova provjerava osam bajtova odjednom prema veličini stroja, a tablica tokena generira se u vremenu kompilacije.
- Imena i vrijednosti polja predstavljaju raspone bajtova u prozoru za čitanje; pri razdvajanju polja sadržaj se ne kopira.
- Prozor za čitanje samo pomakne poziciju već potrošenih bajtova bez premještanja, pa se cijeli zaglavlak izravno razdvoji na prikaz bez kopiranja u istom bloku.
- Jedini inkrementalni skener zaglavlja čuva kursor retka, odluke o CRLF-u i praznim redovima, broj polja te dva gornja ograničenja; klijent i poslužitelj pružaju samo početni redak, strategiju smjera i konstrukciju pogrešaka.
- Spajanje polja `Connection`, `Content-Length` i `Transfer-Encoding` provodi se jednom u ovom crateu, dok obje strane biraju samo strategiju za ponavljane duljine i nepoznata kodiranja.
- Chunked dekodiraloč čuva samo konačni automat; prozor za čitanje, prijenos i vremenski limit osigurava veza.
- Jedinstvena vrsta pogreške razlikuje krijumčarenje, pogrešku protokola, pogrešku polja, prekoračenje granice, EOF, istek vremena i neuspjeh prijenosa, a obje strane preslikavaju je u vlastite pogreške.
- Oslanja se isključivo na `hio_buf`, `hio_exec` i `hio_trait` te nije vezan uz konkretan prijenos niti ciklus događaja.

## Upotreba

Razdvajanje polja iz jednog retka:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name i field.val posuđuju ulazne bajtove.
```

Čitanje zaglavlja putem bilo kojeg prijenosa koji implementira `AsyncReadRent`, a zatim čitanje chunked tijela:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Nastavite popunjavati prozor za čitanje sve dok ne sadrži cijelo zaglavak, zatim ga izdvojte.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Predajte bajtove pozivatelju, a zatim ih potrošite.
  body.consume(cnt);
}
```

## Sučelja

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Rasponi: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Spajanje fragmentacije: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Prozor za čitanje: `Recv`.
- Skeniranje zaglavlja: `HeadScan`, `HeadLine`.
- Tijelo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Pogreške: `FrameErr`, `TXT_BARE_LF` te tekstualne poruke `text` koje dijele klijent i poslužitelj.
