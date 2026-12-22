[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chinês simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Segmentação de quadros na camada de bytes HTTP/1.1, compartilhada entre o cliente e o servidor hio.

Ambas as direções analisam o mesmo formato de linha, de modo que o núcleo de análise sensível à segurança é mantido em uma única instância: divisão de linhas de campo, janela de pré-leitura, decodificação de transferência chunked e compactação de campos de conexão/segmentação. A tabela de tokens do RFC 9110 e a varredura de bytes de controle vêm de [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) e são compartilhadas com HTTP/2 e HTTP/3. Cada camada de protocolo mantém apenas sua linha inicial, política de direção e mapeamento de erros.

## Principais características

- A varredura compartilhada de bytes de controle examina oito bytes por vez, conforme o tamanho da palavra da máquina; a tabela de tokens é gerada em tempo de compilação.
- Tanto os nomes quanto os valores dos campos são intervalos de bytes na janela de leitura; a divisão de campos não copia o conteúdo.
- A janela de leitura avança apenas a posição consumida, sem deslocar bytes; o cabeçalho completo é dividido diretamente em visualizações sem cópia do mesmo bloco.
- O único scanner incremental de cabeçalhos mantém o cursor da linha, a verificação de CRLF e de linhas em branco, a contagem de campos e dois limites; o cliente e o servidor fornecem apenas a linha inicial, a política de direção e a construção de erros.
- A compactação dos campos `Connection`, `Content-Length` e `Transfer-Encoding` é implementada uma única vez neste crate; ambas as extremidades selecionam apenas a política de comprimento repetido e de codificação desconhecida.
- O decodificador chunked armazena apenas a máquina de estados; a janela de leitura, a transferência e o tempo limite são fornecidos pela conexão.
- Um único tipo de erro distingue smuggling, violação de protocolo, campo inválido, excesso de limite, EOF, tempo limite esgotado e falha de transferência; cada lado mapeia o erro para o seu próprio tipo.
- Depende apenas de `hio_buf`, `hio_exec` e `hio_trait`, sem vinculação a uma implementação específica de transferência ou a um loop de eventos.

## Uso

Dividir os campos de uma linha:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name e field.val emprestam bytes da entrada.
```

Ler o cabeçalho em qualquer transporte `AsyncReadRent` e, em seguida, ler o corpo chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Continue preenchendo a janela de leitura até que contenha o cabeçalho completo e, em seguida, extraia o cabeçalho.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Entregue os bytes ao chamador e, em seguida, consuma-os.
  body.consume(cnt);
}
```

## Interfaces

- Gramática: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Intervalos: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Compactação de segmentação: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Janela de leitura: `Recv`.
- Varredura de cabeçalho: `HeadScan`, `HeadLine`.
- Corpo: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Erros: `FrameErr`, `TXT_BARE_LF` e as mensagens de texto `text` compartilhadas entre cliente e servidor.
