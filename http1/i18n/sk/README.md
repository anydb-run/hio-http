[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angličtina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Zjednodušená čínština](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Spoločná bajtová vrstva HTTP/1.1 pre klienta aj server hio, ktorá zabezpečuje segmentáciu dát.

Oba smery analyzujú rovnaký formát dátových liniek, preto bezpečnostne citlivé jadro analyzátora existuje iba v jednej verzii: rozdeľovanie riadkov polí, okno predčítania, dekódovanie chunked prenosu a zlučovanie polí spojenia/segmentácie. Tabuľka tokenov podľa RFC 9110 a skenovanie riadiacich bajtov pochádzajú z [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) a sú spoločné pre HTTP/2 aj HTTP/3. Každá protokolková vrstva si ponecháva iba vlastný počiatočný riadok, stratégiu smeru a mapovanie chýb.

## Hlavné vlastnosti

- Spoločné skenovanie riadiacich bajtov pri jednom strojovom slove overuje súčasne osem bajtov; tabuľka tokenov sa generuje v kompilačnom čase.
- Názvy aj hodnoty polí predstavujú rozsahy bajtov v okne čítania; pri rozdeľovaní polí sa obsah nekopíruje.
- Okno čítania iba posúva pozíciu spotrebovaných údajov bez presúvania bajtov; kompletná hlava sa priamo rozdelí na nulkopírovacie zobrazenia toho istého bloku.
- Jediný inkrementálny skener hlavy udržiava kurzor riadka, rozlíšenie CRLF a prázdnych riadkov, počítadlo polí a dva horné limity; klient aj server poskytujú iba počiatočný riadok, stratégiu smeru a konštrukciu chýb.
- Zlučovanie polí `Connection`, `Content-Length` a `Transfer-Encoding` sa v tomto crate realizuje iba raz; obe strany si iba vyberú stratégiu pre opakovanú dĺžku a neznáme kódovanie.
- Dekódovač chunked udržiava iba stavový automat; okno čítania, prenos a časový limit zabezpečuje spojenie.
- Jediný typ chyby rozlišuje pašovanie, chyby protokolu, polí, prekročenie limitu, EOF, časový limit a zlyhanie prenosu; obe strany si ich mapujú na vlastné chyby.
- Spolieha sa iba na `hio_buf`, `hio_exec` a `hio_trait` a nie je viazaný na konkrétny prenos ani eventový cyklus.

## Použitie

Rozdelenie riadka polí:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name a field.val požičiavajú vstupné bajty.
```

Prečítanie hlavy z ľubovoľného prenosu implementujúceho `AsyncReadRent` a následné prečítanie chunked tela:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Pokračujte v dopĺňaní okna čítania, kým nebude obsahovať kompletnú hlavu, a potom ju oddelte.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Odovzdajte bajty volajúcemu a následne ich spotrebujte.
  body.consume(cnt);
}
```

## Rozhrania

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Rozsahy: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Zlučovanie segmentácie: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Okno čítania: `Recv`.
- Skenovanie hlavy: `HeadScan`, `HeadLine`.
- Telo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Chyby: `FrameErr`, `TXT_BARE_LF` a textové hlásenia `text` spoločné pre klienta a server.
