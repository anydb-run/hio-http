[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglų k.](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Paprastąja kinų k.](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio kliento ir serverio bendram naudojimui skirtas HTTP/1.1 baitų sluoksnio skaidymas į kadrus.

Abi kryptys analizuoja tą patį linijų formatą, todėl saugumo požiūriu jautri analizės branduolio versija išlieka tik viena: laukų eilučių skaidymas, išankstinio skaitymo langas, chunked perdavimo dekodavimas ir ryšio bei kadravimo laukų suspaudimas. RFC 9110 žetonų lentelė ir kontrolinių baitų nuskaitymas perimti iš [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ir yra bendri HTTP/2 bei HTTP/3. Kiekvienas protokolo sluoksnis išlaiko tik savo pradinę eilutę, krypties strategiją ir klaidų atvaizdavimą.

## Pagrindinės savybės

- Bendras kontrolinių baitų nuskaitymas vieno mašininio žodžio operacija patikrina aštuonis baitus, o žetonų lentelė generuojama kompiliacijos metu.
- Lauko pavadinimas ir vertė yra baitų intervalai skaitymo lange, o skaidant laukus duomenys nekopijuojami.
- Skaitymo langas tik juda pirmyn pagal jau suvartotas pozicijas, neperkeliant baitų, todėl visa antraštė tiesiogiai suskaidoma į tos pačios srities nulinio kopijavimo vaizdą.
- Vienintelis inkrementinis antraščių skaitytuvas saugo eilučių žymeklį, nustato CRLF ir tuščią eilutę, skaičiuoja laukus bei laiko dvi viršutines ribas; klientas ir serveris pateikia tik pradinę eilutę, krypties strategiją bei klaidų konstravimą.
- `Connection`, `Content-Length` ir `Transfer-Encoding` laukų suspaudimas šiame crate įgyvendinamas tik vieną kartą, o abiejose pusėse parenkama tik pasikartojančio ilgio ir nežinomo kodavimo strategija.
- chunked dekodavimo priemonė saugo tik būsenos mašiną; skaitymo langą, perdavimą ir laukimo laiką suteikia ryšys.
- Vienintelis klaidų tipas skiria kontrabandinį perdavimą, protokolo, laukų, ribos viršijimo, EOF, laukimo laiko ir perdavimo klaidas, o abiejose pusėse jos atvaizduojamos į savo vietines klaidas.
- Priklauso tik nuo `hio_buf`, `hio_exec` ir `hio_trait`, nesusiejamas su konkrečiu perdavimu ar įvykių ciklu.

## Naudojimas

Suskaidyti vienos eilutės laukus:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ir field.val perima nuorodas į įvesties baitus.
```

Skaityti antraštes naudojant bet kurį `AsyncReadRent` perdavimą, o tada – chunked kūną:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Nuolat papildyti skaitymo langą, kol jame bus visa antraštė, tada išskirti antraštę.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Atiduoti baitus kviečiančiam kodui ir juos suvartoti.
  body.consume(cnt);
}
```

## Sąsajos

- Gramatika: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalai: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Kadravimo suspaudimas: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Skaitymo langas: `Recv`.
- Antraščių nuskaitymas: `HeadScan`, `HeadLine`.
- Kūnas: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Klaidos: `FrameErr`, `TXT_BARE_LF` ir abiejose pusėse bendras `text` tekstas.
