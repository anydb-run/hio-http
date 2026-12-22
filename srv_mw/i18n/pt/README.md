[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Inglês](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chinês Simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Middleware HTTP genérico do [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): IP de clientes confiáveis, CORS, limitação do tamanho do corpo da requisição e log de tempo de processamento.

O middleware lê apenas os cabeçalhos da requisição, o peer da conexão e os atributos da requisição; ele não reconhece fragmentação de RPC, cookies de dispositivo nem códigos de verificação, permitindo que aplicações de servidor comuns e o kernel de RPC compartilhem a mesma camada.

## Recursos

- `RealIp` analisa o endereço do cliente, nessa ordem, a partir de `CF-Connecting-IP`, `X-Real-IP` e do último valor de `X-Forwarded-For`, suportando `ip:port` e `[ipv6]:port`. Os cabeçalhos de proxy só são lidos quando a confiança é explicitamente ativada; um cabeçalho de valor único deve aparecer exatamente uma vez e ser analisado como um valor inteiro — repetições ou vírgulas resultam em rejeição. O primeiro cabeçalho existente na ordem acima é o único analisado; na ausência de cabeçalho candidato ou em caso de falha de análise, o fallback é o peer da conexão. Para analisar um cabeçalho isoladamente, chame `RealIp::parse_head`.
- `set_real_ip` armazena o `IpAddr` já analisado nos atributos da requisição; `real_ip_of` / `real_ip_of_attr` o leem e, na ausência, fazem o fallback para o peer. `Ip` encapsula o endereço como um valor da requisição.
- `Cors` responde com `204` às requisições pré-via `OPTIONS` que contêm `Access-Control-Request-Method`, divulgando os métodos e cabeçalhos de requisição permitidos; as requisições `OPTIONS` normais prosseguem para o roteamento. `Cors::new` permite, por padrão, qualquer origem e não inclui credenciais, de modo que a resposta traz `*` e nenhum campo de credencial; as credenciais são ativadas explicitamente com `with_credential(true)`, e a partir daí a política de curinga reflete a origem da requisição em vez de `*`. Políticas que dependem da origem da requisição sempre enviam `Vary: Origin`, mesmo que a requisição não contenha origem. Valores duplicados de `Origin` são rejeitados: não participam da pré-via nem são refletidos. `CorsOrigin` suporta qualquer origem, reflexão da origem e listas fixas. Por padrão, apenas `content-type` é permitido como cabeçalho de requisição; outros cabeçalhos devem ser adicionados explicitamente com `allow_header`.
- `BodyLimit` rejeita com `413` quando o comprimento declarado ou o corpo da requisição já recebido ultrapassa o limite.
- `TraceLog` utiliza o `log` para registrar no alvo `hio_srv_mw::trace` o método, o caminho, o código de status final, o endereço do cliente resolvido e o tempo decorrido, além de incluir, em formato KV estruturado, o número de bytes da resposta `byte` e o desfecho anormal do fluxo `outcome`. Para respostas não streamadas e bufferizadas, `byte` recebe o valor de `Response::body_len` no momento em que o middleware retorna, antes da compressão nativa do servidor e da codificação realizada por `CompressLayer::new` / `with_cfg` durante a fase de escrita; ao utilizar a pilha personalizada `CompressLayer::with_stack` e desejar incluir o comprimento após a codificação da resposta em buffer, `CompressLayer::with_stack` deve ser posicionado na camada interna do `TraceLog`. Para respostas streamadas comuns e com cabeçalhos escritos de forma adiada, o log é emitido apenas após o término ou a interrupção do fluxo, e o tempo decorrido, o código de status e `byte` são registrados com base nos bytes efetivamente enviados após a compressão; o nível de log é determinado automaticamente conforme o código de status e o desfecho do fluxo: `Info`, `Warn` (4xx ou `aborted`) ou `Error` (5xx ou `io_err`). Quando o alvo não tem `Error` habilitado, o tempo decorrido não é medido.

## Uso

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Origens com credenciais e cabeçalhos de código de verificação precisam ser explicitamente liberados
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // As camadas registradas posteriormente ficam na camada externa; o RealIp resolve primeiro o endereço, permitindo que o TraceLog registre o IP real do cliente
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Essas camadas também podem ser anexadas diretamente ao roteador do `hio_srv`.

`Ip` se integra ao kernel de RPC por meio de um extrator:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfaces

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementa `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funções tipadas para escrita e leitura; a chave do atributo é uma constante interna e só pode armazenar `IpAddr`.
- `Ip`: `get`, bem como o campo público de endereço; implementa `hix::Extract`, e as funções de negócio o recebem como `Ext<Ip>`.
- `Cors` e `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
