[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Simpligita ĉina](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Kadrigado de la bajta nivelo por HTTP/1.1, komune uzata de la hio-kliento kaj -servilo.

Ambaŭ direktoj analizas la saman linian formaton, do la sekurecsentema analiza kerno estas konservita nur unufoje: divido de kampaj linioj, antaŭlegada fenestro, malkodigo de chunked-transsendo kaj kunfaldado de konekta/kadriga kampoj. La tabelo de tokenoj laŭ RFC 9110 kaj la skanado de kontrolbajtoj devenas de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), komune uzataj de HTTP/2 kaj HTTP/3. Ĉiu protokola tavolo konservas nur sian propran komenca linion, direktran strategion kaj mapadon de eraroj.

## Ĉefaj trajtoj

- La komuna skanado de kontrolbajtoj kontrolas ok bajtojn samtempe laŭ maŝinvorto; la tabelo de tokenoj estas generata dum kompilado.
- Kampnomoj kaj kampvaloroj estas bajtaj intervaloj sur la legadofenestro; divido de kampoj ne kopias enhavon.
- La legadofenestro antaŭenigas nur la jam konsumitan pozicion sen movi bajtojn; la kompleta kapo estas rekte dividita en nul-kopiajn rigardojn de la sama bloko.
- La unika inkrementa kaposkanilo tenas la linian kursoron, la detekton de CRLF kaj malplenaj linioj, la nombron de kampoj kaj du supremojn limojn; la kliento kaj servilo provizas nur la komenca linion, direktran strategion kaj konstruadon de eraroj.
- La kunfaldado de la kampoj `Connection`, `Content-Length` kaj `Transfer-Encoding` estas efektivigita unufoje en ĉi tiu crate; ambaŭ flankoj nur elektas strategiojn por ripeta longo kaj nekonata kodado.
- La malkodilo de chunked konservas nur la ŝtatan maŝinon; la legadofenestro, transsendo kaj tempolimo estas provizataj de la konekto.
- Unu erartipo distingas kontrabandadon, protokolan eraron, kampa eraron, limtranspaŝon, EOF, tempolimon kaj transsendan malsukceson; ambaŭ flankoj mapas ĝin al sia propra eraro.
- Ĝi dependas nur de `hio_buf`, `hio_exec` kaj `hio_trait`, kaj ne ligiĝas al specifa transsendo aŭ eventa ciklo.

## Uzo

Dividi la kampojn de unu linio:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name kaj field.val pruntedonas la enirajn bajtojn.
```

Legi la kapon sur ajna `AsyncReadRent`-transsendo, poste legi la chunked-korpon:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Daŭre plenigu la legadofenestron ĝis ĝi enhavas la kompletan kapon, poste eltiru la kapon.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Transdonu la bajtojn al la vokanto, poste konsumu ilin.
  body.consume(cnt);
}
```

## Interfacoj

- Gramatiko: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervaloj: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Kadriga kunfaldado: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Legadofenestro: `Recv`.
- Kaposkano: `HeadScan`, `HeadLine`.
- Korpo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Eraro: `FrameErr`, `TXT_BARE_LF`, kaj la klient-servere komuna teksto `text`.
