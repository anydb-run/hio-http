# hio_h3

HTTP/3 и QPACK, реализованные на основе транспортного слоя [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate реализует кадры, потоки управления и двунаправленные потоки запросов из RFC 9114, а также статическую таблицу и ограниченную динамическую таблицу, общую для всех запросов в одном соединении, из RFC 9204 QPACK. Каждое соединение занимает лишь одно QUIC-соединение; все потоки остаются на своих ядрах, а на пути обработки запросов отсутствуют `Arc`, блокировки, объекты `dyn` или упакованные future.

## Оценка производительности

Сквозное сравнение выполняется с помощью двухстекового сервера из [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Тесты запускаются локально; все значения в терминале получены в ходе измерений:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Основные особенности

- Реализованы кадры `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` и `MAX_PUSH_ID` из RFC 9114.
- Первым кадром потока управления должен быть `SETTINGS`; дублирующиеся ключевые однонаправленные потоки отклоняются, а новые запросы отклоняются в соответствии с номером потока в `GOAWAY`.
- Клиент никогда не объявляет `MAX_PUSH_ID`; при получении `PUSH_PROMISE` или потока push-запроса соединение закрывается с кодом `H3_ID_ERROR`. Сервер при получении `PUSH_PROMISE` отклоняет его с кодом `H3_FRAME_UNEXPECTED`.
- Неизвестные типы кадров, типы кадров GREASE и неизвестные параметры настраиваются на безопасное игнорирование; номера кадров, зарезервированные в HTTP/2, отклоняются с кодом `H3_FRAME_UNEXPECTED`.
- Статическая таблица QPACK, целочисленные префиксы, строки Хаффмана, совместно используемые через [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), однонаправленные потоки кодировщика и декодировщика, вставка в динамическую таблицу, копирование, кольцевая замена, подтверждение сегментов, отмена потока и увеличение счётчика вставок. Длинные имена полей и значения полей, не использующие Хаффмана, напрямую ссылаются на буфер кадра HEADERS без пополевого копирования.
- Если счётчик вставок, необходимый для сегментов полей, ещё не достиг нужного значения, ожидается поток кодировщика на стороне получателя; после поступления записи она немедленно декодируется с учётом уже объявленного лимита на заблокированные потоки.
- Кодировщик продвигает счётчик принятых вставок по мере подтверждения сегментов и прекращает вставку в динамическую таблицу после исчерпания окна записей динамической таблицы, приплюсованного к этому счётчику; значение Required Insert Count не будет прочитано удалённой стороной как переполненное.
- Типы соединений для сервера и клиента предоставляют заголовки запроса, потоковое тело запроса, trailer, потоковый ответ и `GOAWAY`.
- Сервер разбирает заголовки запроса для каждого потока запроса отдельно, поэтому медленные заголовки не блокируют последующие принятые потоки.
- При отбрасывании непрочитанного тела запроса или ответа на сторону отправляется `STOP_SENDING`, что освобождает поток и квоту управления потоком соединения.
- `read_timeout` ограничивает только согласование однонаправленного потока и одно чтение в потоке запроса или ответа; уже установленные потоки управления и потоки QPACK могут долгое время оставаться без активности, поэтому это не таймаут простоя соединения.
- `head_timeout` ограничивает общее время от начала чтения полного заголовка (включая ожидание первого байта) до завершения декодирования полей, включая ожидание при блокировке QPACK; медленные или заблокированные заголовки не занимают задачу обработки заголовков длительное время; чтение body по-прежнему ограничивается только `read_timeout`.
- При записи ответа в ожидании следующего блока одновременно отслеживается `STOP_SENDING` от получателя; при отмене потока производитель немедленно пробуждается и завершает работу.
- Заголовки запроса проверяются в соответствии с RFC 9114: имена заголовков должны быть в нижнем регистре, значения полей не должны начинаться или заканчиваться SP или HTAB, псевдо-заголовки должны идти перед обычными полями, псевдо-заголовки не должны дублироваться, полевые заголовки hop-by-hop запрещены, также проверяется `content-length`.

## Использование

Полный рабочий пример см. в `examples/echo.rs`: он запускает QUIC-эндпоинт с самоподписанным сертификатом, обрабатывает один запрос и выводит ответ.

После завершения QUIC-рукопожатия сервер:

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

Клиент:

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

Конфигурация TLS для QUIC должна включать `hio_h3::ALPN_H3` в `alpn_protocols`.

## Интерфейсы

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: параметры из кадра `SETTINGS` на стороне получателя.
- `QpackEncoder` и `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` и `static_entry`: динамическая таблица и статические записи из RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` и `validate_field`: типы заголовков после декодирования и проверка синтаксиса полей.
- `response_from_field` и `trailer_from_field`: разбирают заголовочный сегмент ответа и сегмент trailer; каждое поле проходит синтаксический анализ только один раз, а `content-length` разбирается в рамках того же сканирования.
- `Error`、`Result`、`code` и `ALPN_H3`: типы ошибок и константы протокола.
