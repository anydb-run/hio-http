[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Einfalt ítskt](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Sameiginleg HTTP/1.1 bitastigsrammameðferð fyrir hio-biðil og hio-þjón.

Báðar stefnur greina sömu línusnið, þannig að öryggiskennuga greiningarkjarninn er aðeins einn: sundurgreining reitalína, forskoðunargluggi, afkóðun chunked-flutnings og samþjöppun tengis- og rammareita. Orðalisti RFC 9110 og skönnun stýribita koma frá [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), sameiginlegur fyrir HTTP/2 og HTTP/3. Hvert samskiptalag varðveitir aðeins eigin upphafsl

## Aðaleiginleikar

- Sameiginleg stýribátauppgötvun metur átta báta í einu eftir vélarorðstærð; token-talvan er búin til á þýðingartíma.
- Sviðsnefni og sviðsgildi eru báðir bátabil á lestrarglugganum; við sviðsskiptingu er ekkert efni afritað.
- Lestrarglugginn færist aðeins áfram um neytt staðsetningu án þess að færa báta; heilt höfuð er beint skipt í núl-afritunarsýn í sama blokk.
- Eina aukningahöfuðaröðunin heldur utan um línuvísun, CRLF- og tömlínugreiningu, sviðstelju og tvö hámark; viðskiptavinur og þjónn veita aðeins upphafslínu, stefnu og villuuppbyggingu.
- Samantekt `Connection`, `Content-Length` og `Transfer-Encoding` sviða er framkvæmð einu sinni í þessum crate; báðir endarnir velja aðeins stefnu varðandi endurteknar lengdir og óþekktar kóðunar.
- Chunked-afkóðarinn varðveitir aðeins ástandavélina; lestrargluggi, flutningur og tímatakmarkið eru veitt af tengingunni.
- Einn villutýpur greinir á milli smygl, samskiptareglna, sviða, yfirþreks, EOF, tímataka og flutningsvilla; báðir endarnir vörpa þeim á eigin villur.
- Er aðeins háð `hio_buf`, `hio_exec` og `hio_trait` og er ekki bundið við tiltekinn flutning eða atburðarhring.

## Notkun

Sviðsskipting á einni línu:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name og field.val lána báta úr inntakinu.
```

Lesa höfuð á hvaða `AsyncReadRent`-flutningi sem er, og síðan chunked-efnið:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Fylla lestrargluggann stöðugt þar til hann inniheldur heilt höfuð og skera það út.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Gefa báta til kallarans og neyta þeirra síðan.
  body.consume(cnt);
}
```

## Viðmót

- Málfræði: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Bil: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Flamingssamantekt: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Lestrargluggi: `Recv`.
- Höfuðaröðun: `HeadScan`, `HeadLine`.
- Efni: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Villur: `FrameErr`, `TXT_BARE_LF`, auk `text`-textans sem er sameiginlegur viðskiptavinum og þjóni.
