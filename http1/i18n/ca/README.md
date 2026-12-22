[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Anglès](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![xinès simplificat](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Segmentació de trames a nivell de bytes HTTP/1.1 compartida entre el client i el servidor de hio.

Les dues direccions analitzen el mateix format de línia; per tant, el nucli d'anàlisi sensible a la seguretat només manté una única còpia: divisió de les línies de camp, finestra de prelectura, decodificació de transferència chunked i plegament dels camps de connexió i segmentació. La taula de tokens i l'escaneig dels bytes de control de l'RFC 9110 provenen de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) i es comparteixen amb HTTP/2 i HTTP/3. Cada capa de protocol només conserva la seva pròpia línia inicial, la política de direcció i el mapeig d'errors.

## Característiques principals

- L'escaneig compartit dels bytes de control processa vuit bytes alhora segons la paraula de màquina, i la taula de tokens es genera en temps de compilació.
- Tant els noms com els valors dels camps són intervals de bytes sobre la finestra de lectura; la divisió dels camps no copia el contingut.
- La finestra de lectura només avança la posició ja consumida sense desplaçar bytes; el capçal complet es divideix directament en vistes sense còpia del mateix bloc.
- L'únic escanejador incremental de capçal manté el cursor de línia, el detecte de CRLF i de línia buida, el recompte de camps i dos límits màxims; el client i el servidor només proporcionen la línia inicial, la política de direcció i la construcció d'errors.
- El plegament dels camps `Connection`, `Content-Length` i `Transfer-Encoding` s'implementa una sola vegada en aquest crate; ambdós extrems només trien la política per a longituds duplicades i codificacions desconegudes.
- El decodificador chunked només conserva la màquina d'estats; la finestra de lectura, la transferència i els temps d'espera els proporciona la connexió.
- Un únic tipus d'error distingeix entre smugling, protocol, camp, límit, EOF, temps d'espera i fallada de transferència; cada extrem el mapeja als seus propis errors.
- Només depèn de `hio_buf`, `hio_exec` i `hio_trait`, sense vincular-se a cap transport ni bucle d'esdeveniments concret.

## Ús

Dividir els camps d'una línia:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name i field.val prenen els bytes d'entrada per referència.
```

Llegir el capçal sobre qualsevol transport `AsyncReadRent` i, a continuació, llegir el cos amb chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Omplir contínuament la finestra de lectura fins que contingui el capçal complet i, després, extreure'l.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Lliurar els bytes al cridant i, tot seguit, consumir-los.
  body.consume(cnt);
}
```

## Interfícies

- Gramàtica: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervals: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Plegament de segmentació: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Finestra de lectura: `Recv`.
- Escanejament de capçaleres: `HeadScan`, `HeadLine`.
- Cos: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Errors: `FrameErr`, `TXT_BARE_LF`, i els textos de `text` compartits pel client i el servidor.
