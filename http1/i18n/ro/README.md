[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Engleză](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chineză simplificată](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Stratul de bytes HTTP/1.1, împărțit în cadre, partajat între clientul și serverul hio.

Aceleași format de linii este analizat în ambele direcții, astfel încât nucleul de analiză, sensibil la securitate, este păstrat într-o singură copie: divizarea liniilor de câmpuri, fereastra de pre-citire, decodarea transferului chunked și comprimarea câmpurilor de conexiune/cadrare. Tabelul de token-uri RFC 9110 și scanarea bytes-urilor de control provin din [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) și sunt partajate cu HTTP/2 și HTTP/3. Fiecare strat de protocol păstrează doar propria sa linie de început, politica de direcție și maparea erorilor.

## Caracteristici principale

- Scanarea bytes-urilor de control partajată determină opt bytes odată, pe lățimea unui cuvânt de mașină, iar tabelul de token-uri este generat în timpul compilării.
- Numele și valorile câmpurilor sunt intervale de bytes din fereastra de citire; divizarea câmpurilor nu copiază conținutul.
- Fereastra de citire avansează doar poziția deja consumată, fără a muta bytes-urile; antetul complet este divizat direct în vizualizări zero-copy ale aceluiași bloc.
- Singurul scaner incremental de antete deține cursorul de linie, determinarea CRLF și a liniilor goale, numărul de câmpuri și două limite superioare; clientul și serverul furnizează doar linia de început, politica de direcție și construcția erorilor.
- Comprimarea câmpurilor `Connection`, `Content-Length` și `Transfer-Encoding` este implementată o singură dată în acest crate; ambele capete aleg doar politica de lungime repetată și de codare necunoscută.
- Decodorul chunked păstrează doar mașina de stări; fereastra de citire, transferul și timeout-urile sunt furnizate de conexiune.
- Un singur tip de eroare distinge smuggling-ul, erorile de protocol, de câmp, depășirea limitelor, EOF, timeout-ul și eșecul de transfer; fiecare parte le mapează la propriile erori.
- Depinde doar de `hio_buf`, `hio_exec` și `hio_trait`, fără a se lega de un anumit transport sau buclă de evenimente.

## Utilizare

Divizarea câmpurilor dintr-o linie:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name și field.val împrumută bytes-urile de intrare.
```

Citirea antetului pe orice transport `AsyncReadRent`, urmată de citirea corpului chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Se umple continuu fereastra de citire până când conține antetul complet, apoi se extrage antetul.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Se predau bytes-urile apelantului, apoi se consumă.
  body.consume(cnt);
}
```

## Interfețe

- Gramatică: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervale: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Comprimare de cadrare: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Fereastră de citire: `Recv`.
- Scanare antet: `HeadScan`, `HeadLine`.
- Corp: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Erori: `FrameErr`, `TXT_BARE_LF`, precum și textul `text` partajat între client și server.
