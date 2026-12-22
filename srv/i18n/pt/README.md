# hio_srv

O servidor HTTP do hio, que oferece HTTP/1.1 por padrão e permite ativar HTTP/2 e HTTP/3 por meio de recursos.

Os cabeçalhos de requisição são analisados in situ na janela de leitura; o roteamento e os middlewares são combinados em tipos genéricos em tempo de compilação; as respostas suportam buffering em lote e envio em fluxo contínuo. Cada conexão permanece no núcleo que a aceitou, e no caminho da requisição não há `Arc`, travas, objetos `dyn` nem futures caixoteados.

## Principais características

- Análise de cabeçalhos sem cópia: nomes de campos e valores são faixas de bytes dentro da janela de leitura, sem serem copiados para `String`; a varredura SIMD, a tabela de tokens do RFC 9110 e a decodificação chunked vêm do `hio_http1`, compartilhando com o cliente o mesmo núcleo de segurança.
- Proteção rigorosa contra request smuggling: rejeita coexistência de `Content-Length` e `Transfer-Encoding`, comprimentos duplicados, obs-fold e caracteres de controle, além de limitar o tamanho dos cabeçalhos e o número de campos.
- Suporta corpos de requisição vazios, com `Content-Length` ou com `Transfer-Encoding: chunked`, todos decodificados uniformemente para `LocalBuf`.
- O `H1Conn` pode ler o corpo da requisição para um `LocalBuf` ou produzi-lo bloco a bloco; o caminho do `Router` coleta o corpo completo antes da distribuição, de modo que a função de tratamento sempre recebe o conteúdo integral.
- As respostas suportam buffering em lote e envio em fluxo por blocos; o handle de envio em fluxo é `ChunkTx`.
- A compressão de resposta é ativada por padrão (`zstd` > `br` > `gzip`); HTTP/1.1, HTTP/2 e HTTP/3 compartilham o mesmo conjunto de decisões. Os codificadores são reutilizados por núcleo, `Vary: Accept-Encoding` é adicionado automaticamente, o `ETag` forte é enfraquecido e as respostas em streaming são enviadas de imediato.
- O corpo da requisição com `Content-Encoding` é decodificado por padrão, sujeito a um limite duplo de janela de 8 MiB e `SrvCfg::max_body_len`. Em caso de falha, são retornados `415`, `413` ou `400`, respectivamente.
- `StreamBody::deferred` e `ChunkTx::write_head` permitem adiar a emissão dos cabeçalhos da resposta; o método síncrono `ChunkTx::release_head` é usado por guardas de `Drop`, e ambos podem implementar uma barreira de escrita de cabeçalho no nível superior.
- Quando a escrita na conexão falha, o canal é fechado imediatamente e o envio do `ChunkTx` gera um erro. `ChunkTx::closed` pode suspender a execução e aguardar a notificação de fechamento do lado da escrita, a fim de cancelar prontamente as tarefas upstream.
- Registre callbacks de finalização de fluxo com `StreamBody::on_done` e `Response::on_stream_done` para receber o estado final, a quantidade de bytes escritos e o `StreamOutcome` quando o fluxo for concluído normalmente, interrompido pelo par ou ocorrer um erro de escrita. Múltiplos registros são executados em sequência.
- O servidor registra no destino de log `hio_srv::conn` eventos de nível de conexão: handshake, timeout na análise de cabeçalhos e erros de fragmentação do protocolo.
- O `Router` genérico suporta `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge` e `layer`.
- Recurso opcional `tls` para realizar o handshake do servidor com base no `hio_tls`.
- Recurso opcional `h2` que fornece um servidor HTTP/2: HPACK, multiplexação de fluxos, controle de fluxo, análise de `PRIORITY`, `PING`, `RST_STREAM` e `GOAWAY`.
- Recurso opcional `h3` que, com base em `hio_quic`, fornece um servidor HTTP/3: quadros RFC 9114, QPACK RFC 9204, escuta em pilha dupla TCP e UDP na mesma porta e descoberta por `Alt-Svc`. Com esse recurso desativado, nenhum código HTTP/3 ou QUIC é compilado.
- Conexões TLS são distribuídas por ALPN; conexões em texto claro detectam primeiro o preface de conexão h2c, e requisições HTTP/1.1 são encaminhadas ao analisador HTTP/1.1 sem aguardar o preface.
- Respostas em streaming do HTTP/2 continuam a usar `ChunkTx` e a barreira de cabeçalho adiado, com backpressure de controle de fluxo; quando a contraparte reinicia um fluxo, o lado da aplicação é interrompido imediatamente.
- Desligamento gracioso via latches Ctrl+C/SIGTERM fornecidos por `hio_signal::ShutdownFlag` e `watch_ctrl_c`, aguardando que as conexões em andamento terminem dentro da janela de drenagem.

## Uso

O exemplo a seguir corresponde a `examples/hello.rs`.

```rust
use hio::{Runtime, rt::current_net_core, signal::ShutdownFlag};
use hio_srv::{Response, Router, Server};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
```

Este crate fornece apenas `Server::on` e `Server::with_listener`, ambos explícitos e orientados a recebimento. Os métodos implícitos `bind` e `with_ctrl_c`, que recuperam o runtime atual, são fornecidos pela fachada [`hio::srv::Server`](https://atomgit.com/anydb/hio/blob/main/hio/i18n/zh/README.md), de modo a evitar dependência reversa do pacote de protocolo em relação à fachada.

## Interface

- `Router`: `new`, `with_state`, `route`, `get`, `post`, `put`, `delete`, `patch`, `head`, `nest`, `merge`, `layer`.
- `Server`: `on`, `with_listener`, `cfg`, `with_shutdown_flag`, `with_alt_svc`, `with_tls`, `local_addr`, `serve`, `serve_h3`.
- `H3Cfg`: `new`, `with_qpack`; os parâmetros do endpoint QUIC e da tabela QPACK de `serve_h3`, além do limite de conexões e dos timeouts, são obtidos uniformemente de `SrvCfg`.
- `Response`: `new`, `ok`, `text`, `from_vec`, `header`, `set_cookie`, `with_alt_svc`, `stream`, `stream_deferred`, `no_compress`, `on_stream_done`.
- `CompressCfg`: `new`, `disabled`, `with_enabled`, `with_min_len`, `with_pref_li`, `with_stream_batch_max`, `with_req_decompress`, `with_zstd`, `with_br`, `with_gzip`; instalado por meio de `SrvCfg::with_compress`.
- `CompressLayer`: `new`, `with_cfg`, `with_stack`; camada de política de compressão em nível de rota, capaz de substituir a configuração de compressão de uma subárvore ou de ser associada a um `CodecStack` estático composto por `Codec` personalizados.
- `StreamBody`, `ChunkTx` e callbacks de conclusão: `channel`, `deferred`, `on_done`, `send`, `try_send`, `write_head`, `release_head`, `closed`; antes do envio dos cabeçalhos adiados, ainda é possível chamar `header`, `set_cookie` e `set_status`. Ao final do fluxo, o callback recebe `StreamDone` e `StreamOutcome`.
- `Layer` e `Service`: contrato de middleware, encapsula o serviço interno por valor.
- `Ctx`: `peer`, `method`, `path`, `query`, `body`, `header`, `state`, `param`, `attr`.
- `SrvCfg`: limites de cabeçalho e corpo da requisição, conexões persistentes, timeout por leitura, orçamento total de cabeçalhos, janela de esvaziamento, `with_max_stream_limit` e `with_compress`; `with_head_timeout` define o orçamento total `head_timeout`, que restringe separadamente o handshake TLS, a detecção de HTTP/2 em texto simples, o preface após o handshake e o intervalo desde o primeiro byte do cabeçalho até a conclusão da requisição. No HTTP/3, um único cabeçalho de requisição também é sujeito ao mesmo orçamento. A espera ociosa do keep-alive em conexões já estabelecidas continua sendo limitada apenas por `read_timeout`.
## Estrutura de arquivos

- `src/server.rs`: vinculação do `Server`, escuta, desligamento gracioso e despacho de protocolo.
- `src/router.rs`, `src/layer.rs`: roteamento genérico, correspondência de métodos e camadas de middleware.
- `src/ctx.rs`, `src/body.rs` e `src/http.rs`: tipos comuns como contexto da requisição, corpo da requisição e versão HTTP.
- `src/compress.rs`, `src/compress_layer.rs`: decisões de compressão, pool de codificadores e camada de política em nível de rota.
- `src/response.rs` e `src/write.rs`: resposta em buffer, `StreamBody`, `ChunkTx` e barreira de escrita de cabeçalhos.
- `src/h1/`: conexão e visualização de cabeçalhos HTTP/1.1; a gramática de fragmentação, a divisão de campos e a decodificação chunked vêm de `hio_http1`, e `scan.rs` mantém apenas a especialização para o lado do servidor.
- `src/h2/`: conexão HTTP/2 e tabela de fluxos; `conn/` é dividido em despacho, quadros, ciclo de vida, bombeamento e estado.
- `src/h3/`: visualização de cabeçalhos e corrotina de escrita do HTTP/3.

## Compressão

A feature `compress` é ativada por padrão. Cada resposta negocia uma codificação entre `zstd`, `br` e `gzip` conforme a preferência do servidor, com base em `Accept-Encoding`. Respostas menores que `min_len`, já codificadas, de intervalo, com tipos de mídia que já são formatos comprimidos ou marcadas com `no_compress` permanecem em texto simples. Sempre que a resposta entra em negociação de conteúdo — ou seja, a compressão não está desativada, a tabela de preferências não está vazia, o tamanho atinge `min_len` e o status e o tipo de mídia são compatíveis com codificação —, `Vary: Accept-Encoding` é incluído, independentemente de a requisição ter declarado ou correspondido a alguma codificação suportada pelo servidor. Respostas menores que `min_len`, com tipos de mídia não codificáveis, com `no_compress` ou com `disabled()` não recebem esse campo. Durante a compressão efetiva, o `ETag` forte é enfraquecido.

`CompressLayer` altera apenas a política de uma subárvore: `CompressCfg::disabled()` desativa a compressão e impede o envio de `Vary: Accept-Encoding`, enquanto `min_len`, `pref_li` e os parâmetros de codificação substituem as configurações do servidor. `with_stack` associa um `CodecStack` personalizado, que negocia a codificação correspondente e cuida da codificação de respostas em buffer e streaming, além de enfraquecer o `ETag` forte e marcar a resposta. Se o pipeline de escrita já detectar uma codificação, a operação é pulada para evitar compressão secundária. Caso o cliente não aceite a codificação e a resposta permaneça em texto simples, `Vary: Accept-Encoding` ainda é incluído. Antes que os cabeçalhos adiados sejam liberados, ainda é possível modificar o status e os cabeçalhos; por isso, a codificação personalizada os transmite sem alterações: não escreve `Content-Encoding`, não escreve `Vary` e não enfraquece o `ETag`.

Respostas em buffer são comprimidas como um bloco inteiro; se o resultado comprimido não for menor, o conteúdo original é mantido. Em respostas em streaming, cada bloco recebido esvazia o canal, libera o codificador e é enviado de imediato, de modo que pequenos fragmentos não precisam aguardar o preenchimento do buffer interno. Para fluxos com cabeçalhos adiados, quando o lado do envio já fechou tudo, os dados são unificados em um único bloco e um `Content-Length` exato é escrito.

O corpo da requisição com `Content-Encoding` é decodificado antes de entrar em `Ctx::body()`. São aceitas no máximo duas camadas, decodificadas em ordem inversa, com uma janela declarada que não ultrapasse 8 MiB e uma saída decodificada limitada a `SrvCfg::max_body_len`. Codificações desconhecidas ou com aninhamento excessivo retornam `415`; expansão que ultrapasse o limite retorna `413`; e quadros corrompidos retornam `400`. Em caso de erro no HTTP/1.1, a conexão é fechada; no HTTP/2 e no HTTP/3, apenas o fluxo atual é reiniciado.

## TLS

Ao habilitar a feature `tls`, passe `hio_tls::TlsAcceptor` para `Server::with_tls`. Se não estiver habilitada, nenhuma dependência TLS é incluída.

## HTTP/2

Habilita a feature `h2`. A compilação padrão ainda inclui apenas HTTP/1.1 e, se a feature não estiver habilitada, nenhuma dependência adicional é adicionada.

As conexões TLS são distribuídas conforme o ALPN: se `h2` for negociado, entra-se em uma conexão HTTP/2; se `http/1.1` for negociado ou nenhum protocolo for negociado, entra-se em HTTP/1.1; outros protocolos são encerrados diretamente. O lado do servidor declara a lista de protocolos suportados por meio de constantes integradas:

```rust
// A configuração TLS do lado do servidor lista os protocolos ALPN suportados por este serviço.
server_cfg.alpn_protocols = vec![
  hio_srv::ALPN_PROTOCOL_H2.to_vec(),
  hio_srv::ALPN_PROTOCOL_HTTP11.to_vec(),
];
```

Conexões em texto simples detectam o preâmbulo de conexão HTTP/2 comparando byte a byte e parando no primeiro desalinhamento. Assim, requisições HTTP/1.1 curtas não precisam aguardar bytes subsequentes antes de serem entregues ao parser HTTP/1.1; os bytes lidos durante a detecção são retransmitidos intactos a esse parser.

Ao ler `Version::Http2` em uma requisição HTTP/2, a função de tratamento continua usando o mesmo `Ctx`, `Router`, `Response`, `StreamBody` e `ChunkTx`. A resposta em buffer é codificada como um quadro `HEADERS` e quadros `DATA` sujeitos ao controle de fluxo; respostas em streaming respeitam a barreira de atraso de cabeçalhos antes de enviar os cabeçalhos e, em seguida, dividem cada bloco de dados conforme o tamanho do quadro do par e as janelas de envio de conexão e de fluxo. Quando o par envia `RST_STREAM`, o fluxo é interrompido imediatamente, e a próxima chamada a `ChunkTx::send` do lado da aplicação retorna `StreamClosed`. `SrvCfg::with_max_stream_limit` define o limite máximo de fluxos simultâneos anunciado externamente.

Durante o desligamento, a conexão envia um `GOAWAY` cont

## HTTP/3

Ativar o recurso `h3` permite integrar a transmissão QUIC e a pilha de protocolos HTTP/3; quando não ativado, a compilação não inclui nenhum código de HTTP/3 ou QUIC.

`Server::serve_h3` vincula um socket UDP ao mesmo endereço da escuta TCP e gerencia simultaneamente as duas transmissões. As conexões HTTP/1.1 e HTTP/2 trafegam por TCP, enquanto as conexões QUIC usam UDP e são convertidas em fluxos de requisição HTTP/3. As duas transmissões compartilham o mesmo `Router`, o mesmo interruptor de desligamento e o mesmo conjunto de `Ctx`, `Response`, `StreamBody` e `ChunkTx`: quando a função de tratamento lê `Version::Http3`, todo o restante do comportamento é idêntico ao do HTTP/1.1 e do HTTP/2. Cabeçalhos de resposta com atraso e corpos de resposta em streaming seguem a mesma barreira de escrita de cabeçalho e a mesma semântica de cancelamento.

Ao término de qualquer um dos ciclos, `serve_h3` interrompe as demais transmissões e retorna o erro que causou a finalização. O desligamento normal e a conclusão do esvaziamento do QUIC retornam `Ok`.

A configuração TLS do QUIC deve listar `hio_h3::ALPN_H3`. Após o cliente descobrir o endpoint por meio de `Alt-Svc`, ele se conecta à mesma porta via UDP.

```rust
use core::net::SocketAddr;

let addr: SocketAddr = "127.0.0.1:8443".parse()?;
let app = Router::new().get("/", || async { Response::ok("hello") });
Server::on(current_net_core(), addr)?
  .with_alt_svc(addr.port())
  .serve_h3(app, H3Cfg::new(addr, quic_server_cfg))
  .await
```

`Server::with_alt_svc` e `Response::with_alt_svc` adicionam `Alt-Svc: h3=":PORT"; ma=86400` às respostas HTTP/1.1, HTTP/2 e HTTP/3. Se a resposta já possuir o campo `alt-svc`, o valor original é mantido; quando a porta for 0, o campo é ignorado. Caso o QUIC seja encerrado por um proxy reverso, basta informar a porta do próprio proxy.

Quando o cliente envia `STOP_SENDING` para um fluxo de resposta, a coroutine de escrita do HTTP/3 é desperta imediatamente. A coroutine de escrita descarta o receptor do corpo da resposta e a próxima chamada a `ChunkTx::send` no lado da aplicação retorna `StreamClosed` em seguida, de modo que o gerador de RPCs em streaming não precisa aguardar uma requisição que jamais será concluída.

Durante uma reinicialização a quente, o endpoint QUIC carrega a geração e o número do núcleo no DCID distribuído pelo servidor. O programa eBPF `SK_REUSEPORT` reencaminha os pacotes de cabeçalho curto da geração anterior para o socket que detém a respectiva chave, enquanto os novos pacotes Iniciais seguem a geração corrente. Após a ativação do interruptor de desligamento, o endpoint antigo envia `GOAWAY` com o primeiro número de fluxo rejeitado, recusa novas requisições e continua a atender todos os fluxos já aceitos, encerrando-se somente após esvaziar o endpoint.
