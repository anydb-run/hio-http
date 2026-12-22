[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglés](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chinés simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Fragmentación de cadros na capa de bytes HTTP/1.1 compartida entre o cliente e o servidor de hio.

Ambas as direccións analizan o mesmo formato de liña, polo que o núcleo de análise sensible á seguridade mantén unha única copia: división das liñas de campos, xanela de prelectura, descodificación de transmisión chunked e conxunción dos campos de conexión/fragmentación. A táboa de tokens e o escaneo dos bytes de control de RFC 9110 proceden de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) e compártense con HTTP/2 e HTTP/3. Cada capa de protocolo conserva unicamente a súa liña inicial, a política de dirección e o mapeo de erros.

## Características principais

- O escaneo compartido dos bytes de control examina oito bytes por vez segundo a palabra da máquina, e a táboa de tokens xérase en tempo de compilación.
- Tanto os nomes como os valores dos campos son intervalos de bytes sobre a xanela de lectura; a división dos campos non copia o contido.
- A xanela de lectura só avanza ata a posición xa consumida, sen trasladar bytes; o encabezado completo divídese directamente en vistas de copia cero do mesmo bloque.
- O único escáner incremental de encabezados mantén o cursor da liña, a determinación de CRLF e liñas baleiras, o recuento de campos e dous límites; o cliente e o servidor só proporcionan a liña inicial, a política de dirección e a construción de erros.
- A conxunción dos campos `Connection`, `Content-Length` e `Transfer-Encoding` realízase unha soa vez neste crate; ambos os extremos só escollen a política para lonxitude repetida e codificación descoñecida.
- O descodificador chunked só garda a máquina de estados; a xanela de lectura, a transmisión e os tempos de espera son proporcionados pola conexión.
- Un único tipo de erro distingue o contrabando, os erros de protocolo, de campo, de límite excedido, EOF, tempo de espera esgotado e fallo de transmisión; cada lado mapea estes erros aos seus propios tipos.
- Só depende de `hio_buf`, `hio_exec` e `hio_trait`, sen vincularse a ningunha transmisión ou bucle de eventos concreto.

## Uso

Dividir os campos dunha liña:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name e field.val toman emprestados os bytes de entrada.
```

Ler o encabezado sobre calquera transmisión `AsyncReadRent` e, a continuación, ler o corpo chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Continuar enchendo a xanela de lectura ata que conteña o encabezado completo e, despois, extraelo.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Entregar os bytes ao chamador e, a continuación, consumilos.
  body.consume(cnt);
}
```

## Interfaz

- Gramática: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalos: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Conxunción de fragmentación: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Xanela de lectura: `Recv`.
- Escaneo de encabezados: `HeadScan`, `HeadLine`.
- Corpo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Erros: `FrameErr`, `TXT_BARE_LF` e o texto `text` compartido entre o cliente e o servidor.
