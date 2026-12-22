[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angleščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Preproščina kitajščina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Skupno okvirjanje na ravni bajtov HTTP/1.1 za odjemalca in strežnik hio.

Obe smeri analizirata isti spletni format, zato se varnostno občutljivo jedro za analizo ohrani le enkrat: razdeljevanje vrstic polj, predbrkalno okno, dekodiranje prenosov v odsekih ter zlaganje polj povezave in okvirjanja. Tabela žetonov in pregled nadzornih bajtov iz RFC 9110 izhajata iz [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) in se delita s protokoloma HTTP/2 in HTTP/3. Vsaka protokolska plast ohrani le svojo začetno vrstico, strategijo smeri in preslikavo napak.

## Ključne značilnosti

- Skupni pregled nadzornih bajtov preveri osem bajtov naenkrat glede na velikost strojne besede, tabela žetonov pa se generira v času prevajanja.
- Imena in vrednosti polj so območja bajtov v bralnem oknu, pri razdeljevanju polj pa se vsebina ne kopira.
- Bralno okno se pomika le do že porabljene pozicije in ne premika bajtov, zato se celotna glava neposredno razdeli na pogled brez kopiranja znotraj istega bloka.
- Edini inkrementalni skener glave hrani kazalo vrstice, določilo CRLF in praznih vrstic, število polj ter dve zgornji meji; odjemalec in strežnik zagotavljata le začetno vrstico, strategijo smeri in konstrukcijo napak.
- Zlaganje polj `Connection`, `Content-Length` in `Transfer-Encoding` se v tem paketu izvede enkrat; obe strani izbirata le strategiji za ponavljajoče se dolžine in neznana kodiranja.
- Dekoder za prenos v odsekih hrani le stanje stroja; bralno okno, prenos in časovne omejitve zagotavlja povezava.
- Edina vrsta napake loči tihotapljenje, protokolske napake, napake polj, prekoračitve meje, EOF, časovne omejitve in neuspeh prenosa; obe strani jih preslikata v svoje lastne napake.
- Odvisen je le od `hio_buf`, `hio_exec` in `hio_trait` ter ni vezan na določen prenos ali cikel dogodkov.

## Uporaba

Razdelitev polj v eni vrstici:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name in field.val si izposojata vhodne bajte.
```

Na poljubnem prenosu, ki implementira `AsyncReadRent`, preberite glavo, nato pa še telo v odsekih:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Nenehno polnite bralno okno, dokler ne vsebuje celotne glave, nato jo izrežite.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Bajte predajte klicalcu, nato jih porabite.
  body.consume(cnt);
}
```

## Vmesniki

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Območja: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Zlaganje okvirjanja: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Bralno okno: `Recv`.
- Skeniranje glave: `HeadScan`, `HeadLine`.
- Telo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Napake: `FrameErr`, `TXT_BARE_LF` ter skupna besedila `text` za odjemalca in strežnik.
