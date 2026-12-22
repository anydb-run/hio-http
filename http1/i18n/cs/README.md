[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Zjednodušená čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Společné rozdělování datových rámů na bajtové úrovni HTTP/1.1 pro klienty i servery hio.

Oba směry analyzují stejný formát řádků, takže bezpečnostně citlivé jádro analyzátoru existuje pouze jednou: rozdělování řádků s poli, okno předčítání, dekódování přenosu chunked a skládání polí spojení a rozdělování rámů. Tabulka tokenů a skenování řídicích bajtů podle RFC 9110 pocházejí z [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) a jsou sdíleny s HTTP/2 a HTTP/3. Každá protokolková vrstva si ponechává pouze vlastní výchozí řádek, strategii směru a mapování chyb.

## Klíčové vlastnosti

- Sdílené skenování řídicích bajtů při každém kroku zpracuje osm bajtů podle velikosti strojového slova a tabulka tokenů se generuje v době kompilace.
- Název i hodnota pole představují rozsah bajtů v okně pro čtení a při rozdělování polí se jejich obsah nekopíruje.
- Okno pro čtení pouze posouvá ukazatel na již spotřebovaná data, aniž by přemisťovalo bajty, takže kompletní hlavička se přímo rozděluje na nulkopírovací pohledy na stejné bloky.
- Jediný inkrementální skener hlaviček udržuje kurzor řádku, stavové informace o CRLF a prázdných řádcích, počet polí a dvě horní meze; klient a server poskytují pouze výchozí řádek, strategii směru a konstrukci chyb.
- Skládání polí `Connection`, `Content-Length` a `Transfer-Encoding` se v tomto crate provádí pouze jednou; obě strany pak pouze volí strategii pro opakovanou délku a neznámé kódování.
- Dekódovač chunked si uchovává pouze stavový automat; okno pro čtení, přenos a časové limity poskytuje spojení.
- Jediný typ chyby rozlišuje pašování, chyby protokolu, polí, překročení limitů, EOF, časové limity a selhání přenosu; obě strany si tyto chyby mapují na vlastní typy.
- Závisí pouze na `hio_buf`, `hio_exec` a `hio_trait` a není vázán na konkrétní přenos ani eventovou smyčku.

## Použití

Rozdělení řádku na pole:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name i field.val půjčují bajty ze vstupu.
```

Přečtení hlavičky z libovolného přenosu `AsyncReadRent` a následné přečtení chunked těla:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Neustále doplňujte okno pro čtení, dokud nebude obsahovat kompletní hlavičku, a poté ji oddělte.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Předdejte bajty volajícímu kódu a poté je spotřebujte.
  body.consume(cnt);
}
```

## Rozhraní

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Rozsahy: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Skládání rozdělování rámů: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Okno pro čtení: `Recv`.
- Skenování hlaviček: `HeadScan`, `HeadLine`.
- Tělo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Chyby: `FrameErr`, `TXT_BARE_LF` a textové zprávy `text` sdílené klientem a serverem.
