# hio_h3

HTTP/3 e QPACK implementados com base na camada de transporte [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

A crate implementa as frames, o fluxo de controle e os fluxos de requisição bidirecionais do RFC 9114, bem como a tabela estática e a tabela dinâmica limitada compartilhada por todas as requisições em uma mesma conexão do QPACK do RFC 9204. Cada conexão ocupa apenas uma conexão QUIC, todos os fluxos permanecem em seu respectivo núcleo e o caminho da requisição não inclui `Arc`, locks, objetos `dyn` nem futures empacotados.

## Avaliação de desempenho

Realiza-se uma comparação ponta a ponta com o servidor de pilha dupla do [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Executado localmente, os valores exibidos no terminal são todos resultados de medições reais:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Principais características

- Implementa as frames `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` e `MAX_PUSH_ID` do RFC 9114.
- A primeira frame do fluxo de controle deve ser `SETTINGS`; rejeita chaves duplicadas em fluxos unidirecionais e recusa novas requisições com base no número de fluxo indicado em `GOAWAY`.
- O cliente nunca declara `MAX_PUSH_ID` e, ao receber um `PUSH_PROMISE` ou um fluxo de push, encerra a conexão com `H3_ID_ERROR`; o servidor, ao receber um `PUSH_PROMISE`, também o rejeita com `H3_FRAME_UNEXPECTED`.
- Tipos de frames desconhecidos, tipos de frame GREASE e itens de configuração desconhecidos são ignorados de forma segura; números de frames reservados do HTTP/2 são rejeitados com `H3_FRAME_UNEXPECTED`.
- Tabela estática do QPACK, inteiros de prefixo, strings Huffman compartilhadas por meio do [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), fluxos unidirecionais do codificador e decodificador, inserção na tabela dinâmica, cópia, substituição circular, confirmação de segmentos, cancelamento de fluxo e incremento da contagem de inserções. Nomes e valores de campos longos que não usam Huffman são referenciados diretamente no buffer da frame `HEADERS`, sem cópia campo a campo.
- Quando a contagem de inserções necessária para os segmentos de campo ainda não foi atingida, aguarda-se o fluxo do codificador do par; assim que as entradas chegam, são decodificadas imediatamente, sujeitas ao limite máximo de fluxos bloqueados já declarado.
- O codificador avança o contador de inserções recebidas à medida que os segmentos são confirmados e, após a janela de entradas da tabela dinâmica para esse contador ser esgotada, deixa de inserir na tabela dinâmica; o Required Insert Count não será interpretado pelo par remoto como valor de wrap-around.
- Os tipos de conexão do servidor e do cliente fornecem cabeçalhos de requisição, corpo da requisição em fluxo, trailers, resposta em fluxo e `GOAWAY`.
- O servidor analisa os cabeçalhos de requisição separadamente para cada fluxo de requisição, de modo que cabeçalhos lentos não bloqueiam os fluxos aceitos posteriormente.
- Quando um corpo de requisição ou resposta não totalmente lido é descartado, envia-se `STOP_SENDING` ao par para liberar o fluxo e a cota de controle de fluxo da conexão.
- `read_timeout` restringe apenas a negociação de fluxos unidirecionais e cada leitura individual de um fluxo de requisição ou resposta; fluxos de controle e QPACK já estabelecidos podem permanecer inativos por longos períodos, portanto, não se trata de um tempo limite de inatividade da conexão.
- `head_timeout` restringe a duração total desde o início da leitura de um cabeçalho completo (incluindo a espera pelo primeiro byte) até a conclusão da decodificação dos campos, incluindo a espera por bloqueio do QPACK; cabeçalhos lentos ou bloqueados não ocupam a tarefa de cabeçalho por tempo prolongado. A leitura do corpo continua sendo restringida apenas por `read_timeout`.
- Ao escrever uma resposta, enquanto aguarda o próximo bloco, monitora-se simultaneamente o `STOP_SENDING` do par; se o fluxo for cancelado, o produtor é despertado imediatamente para encerrar.
- Os cabeçalhos de requisição são validados conforme o RFC 9114: os nomes dos cabeçalhos devem estar em minúsculas, os valores não podem começar nem terminar com SP ou HTAB, os pseudo-cabeçalhos devem preceder os campos comuns, não podem ser duplicados, campos de salto a salto são proibidos e o `content-length` é verificado.

## Uso

Um exemplo completo e executável está em `examples/echo.rs`: ele inicia um endpoint QUIC com autoassinatura, processa uma requisição e imprime a resposta.

Após a conclusão da negociação QUIC, o servidor:

```rust
use hio_h3::{H3ConnCfg, H3ServerConn, ResponseHead};

let mut h3 = H3ServerConn::accept(conn, H3ConnCfg::default()).await?;
while let Some(req) = h3.accept_request().await? {
  let (head, mut body, writer) = req.into_part();
  let data = body.read_all(1 << 20).await?;
  writer
    .write_head(ResponseHead::new(200), false)
    .await?;
  writer.write_chunk(&data, true).await?;
}
```

Cliente:

```rust
use hio_h3::{H3ClientConn, H3ConnCfg, HeaderField, RequestHead};
use hio_buf::LocalBuf;

let h3 = H3ClientConn::connect(conn, H3ConnCfg::default()).await?;
let resp = h3
  .request(
    RequestHead {
      method: LocalBuf::from_static(b"POST"),
      scheme: Some(LocalBuf::from_static(b"https")),
      authority: Some(LocalBuf::from_static(b"localhost")),
      path: Some(LocalBuf::from_static(b"/echo")),
      field_li: vec![HeaderField::new(b"x-trace".to_vec(), b"demo".to_vec())],
      content_length: None,
    },
    b"hello",
  )
  .await?;
```

A configuração TLS do QUIC deve listar `hio_h3::ALPN_H3` em `alpn_protocols`.

## Interfaces

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Configurações presentes na frame `SETTINGS` do par.
- `QpackEncoder` e `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` e `static_entry`: tabela dinâmica e entradas estáticas do RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` e `validate_field`: tipos de cabeçalho decodificados e validação da sintaxe dos campos.
- `response_from_field` e `trailer_from_field`: analisam os segmentos de cabeçalho de resposta e de trailer; cada campo é processado com uma única varredura gramatical, e `content-length` é analisado nessa mesma varredura.
- `Error`, `Result`, `code` e `ALPN_H3`: tipos de erro e constantes de protocolo.
