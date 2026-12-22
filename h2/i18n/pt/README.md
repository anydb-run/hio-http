[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chinês Simplificado](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Primitivas de formato de linha HTTP/2 compartilhadas entre o cliente e o servidor do hio.

Reúne as partes que ambos os lados devem manter consistentes: HPACK do RFC 7541, codificação e decodificação de quadros do RFC 9113, e o portão de transmissão por geração em um único núcleo. Os buffers utilizam uniformemente `hio_buf::LocalBuf`; os campos decodificados e as cargas úteis dos quadros apontam para a janela de leitura da transmissão, sem cópias adicionais. Os módulos são independentes entre si; o chamador importa apenas as partes de que precisa.

## Principais características

- A tabela estática do HPACK é gerada em tempo de compilação; a codificação de campos comuns requer apenas uma consulta à tabela, sem varredura nem alocação.
- A tabela Huffman vem de `hio_http_base`; a decodificação usa uma tabela rápida de 12 bits para resolver de um a dois símbolos de uma só vez, com códigos longos retornando à decodificação bit a bit conforme a especificação; bits de preenchimento, EOS incorporado e o limite de expansão são todos verificados.
- A tabela dinâmica concentra os bytes das entradas em um único `LocalBufMut`, mantendo um índice circular apenas para os descritores; a cadeia de hash dos nomes permite que tanto a correspondência exata quanto a correspondência apenas pelo nome sejam feitas em uma única passagem.
- O decodificador, mesmo que ultrapasse o limite do chamador, consome o bloco de cabeçalho completo, garantindo que a tabela dinâmica compartilhada permaneça sincronizada com o par; o estouro do limite faz apenas com que o fluxo correspondente falhe.
- O leitor de quadros reutiliza a mesma janela de leitura; quadros completos são diretamente divididos em visões da janela, e quadros pequenos não aumentam o número de leituras nem geram alocações separadas.
- O portão de transmissão por geração usa `Cell<u64>` para registrar a geração; os aguardantes primeiro substituem a geração e depois se registram, de modo que mudanças de estado ocorridas entre a verificação e o registro não perdem a notificação.
- Cada espera mantém um nó independente; múltiplas esperas que compartilham o mesmo despertador de tarefa não se despertam nem cancelam mutuamente.
- Depende apenas de `hio_buf`, `hio_sync` e `hio_trait`, sem vincular a uma implementação específica de transporte ou loop de eventos.

## Uso

Os três módulos podem ser importados separadamente. Para ler um quadro:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx é qualquer transporte que implemente AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id e frame.payload
}
```

Decodificar o bloco de cabeçalho da requisição:

```rust
use hio_h2::hpack::HpackDecoder;

// raw é o LocalBuf contendo o bloco de cabeçalho completo.
let mut dec = HpackDecoder::new();
// max_list_size corresponde ao header list size definido na seção 6.5.2 do RFC 9113.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name e field.val são visões sobre LocalBuf.
  }
}
```

Codificar um campo:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Aguardar alterações no estado compartilhado:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfaces

- `frame`: `Frame` e `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, além dos tipos de quadro, flags, códigos de erro, identificadores de configuração e constantes de tamanho.
- `head`: `PendingHead`, `HeadFragErr` e `MAX_EMPTY_FRAG` — concatenação incremental de blocos de cabeçalho `CONTINUATION` por limite de bytes e orçamento de quadros vazios.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` e `ENTRY_OVERHEAD`, a verificação do segmento de rodapé `trailer_ok`, e a codificação/decodificação Huffman, reexportadas por `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` e `wait`.
- `mux`: máquina de estados de multiplexação de conexão compartilhada entre cliente e servidor (`conn::{Conn, Slot, Role, Fail}`), janela de recepção e medição de crédito (`flow::{ConnFlow, StreamFlow}`), espaço de identificadores de fluxo (`id::StreamId`), fila de quadros de saída (`out::{Out, MAX_PENDING_CTRL}`), tarefas de escrita em lote (`pump::{Writer, write_pump}`, com retrocesso sequencial automático para `Unsupported`) e envio do corpo com controle de fluxo (`send::{Env, SendSlot, SendEnd, send_body}`).
