[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angol](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Egyszerűsített kínai](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

A hio kliens- és szerveroldali közös HTTP/1.1 bájtszintű csomagolása.

Mindkét irány ugyanazt a vonalformátumot elemzi, ezért a biztonsági szempontból érzékeny elemzőmagból csak egyetlen példányt tartunk: a mezősorok felosztása, az előolvasási ablak, a chunked átviteli dekódolás és a kapcsolat- illetve csomagolási mezők összecsukása. Az RFC 9110 tokenlistája és a vezérlőbájtok szkennelése a [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) modulból származik, és közös a HTTP/2-vel, valamint a HTTP/3-mal. Az egyes protokollrétegek csak a saját kezdősorukat, iránystratégiájukat és hibatérképüket tartják meg.

## Főbb jellemzők

- A közös vezérlőbájtskennelés gépi szavanként egyszerre nyolc bájtot értékel, a tokenlistát fordításkor generáljuk.
- A mezőnevek és mezőértékek egyaránt az olvasási ablak bájttartományai; a mezők felosztásakor nem kerül sor tartalommásolásra.
- Az olvasási ablak csak a már elfogyasztott pozíciót tolja előre, bájtokat nem mozgat, így a teljes fejléc közvetlenül ugyanazon a tömbön belüli nullamásolásos nézettel osztható fel.
- Az egyetlen inkrementális fejlécskennelő tartja a sorkurzort, a CRLF- és üresorsor-azonosítást, a mezőszámolást és két felső határt; a kliens- és szerveroldal csak a kezdősort, az iránystratégiát és a hibaalkotást biztosítja.
- A `Connection`, a `Content-Length` és a `Transfer-Encoding` mezők összecsukását ebben a crate-ben egyszer hajtjuk végre; a két végpont csak az ismétlődő hosszra és
- A chunked dekódoló csak az állapotgépet tárolja; az olvasási ablakot, a továbbítást és az időtúllépést a kapcsolat biztosítja.
- Egyetlen hibatípus választ szét a csempészés, protokollhiba, mezőhiba, határérték-túllépés, EOF, időtúllépés és továbbítási hiba között; mindkét oldal saját hibáira leképezi őket.
- Kizárólag a `hio_buf`, `hio_exec` és a `hio_trait` függőségekre támaszkodik, nem kötődik konkrét továbbításhoz vagy eseményhurokhoz.

## Használat

Egy sor mezőinek felosztása:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// A field.name és a field.val az input bájtokat kölcsönzi.
```

Olvassa le a fejlécet bármely `AsyncReadRent` továbbításon, majd a chunked törzsanyagot:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Folyamatosan töltse az olvasási ablakot, amíg teljes fejlécet nem tartalmaz, majd vágja ki a fejlécet.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Adja át a bájtokat a hívónak, majd használja fel.
  body.consume(cnt);
}
```

## Interfész

- Nyelvtan: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Tartományok: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Keretezési összecsukás: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Olvasási ablak: `Recv`.
- Fejlécek szkennelése: `HeadScan`, `HeadLine`.
- Törzsanyag: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Hibák: `FrameErr`, `TXT_BARE_LF`, valamint az ügyfél és a szerver által közösen használt `text` üzenetek.
