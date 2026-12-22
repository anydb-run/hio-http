# hio_h3

Implementacja HTTP/3 i QPACK oparta o warstwę transportową [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Crate implementuje ramki, strumienie sterujące i dwustronne strumienie żądań z RFC 9114 oraz tabelę statyczną i ograniczoną tabelę dynamiczną QPACK z RFC 9204, współdzieloną przez wszystkie żądania w ramach jednego połączenia. Każde połączenie zajmuje tylko jedno połączenie QUIC, wszystkie strumienie pozostają na przypisanych im rdzeniach, a ścieżka żądania nie zawiera `Arc`, blokad, obiektów `dyn` ani opakowanych future.

## Ocena wydajności

Porównanie end-to-end przeprowadzono za pomocą dwustekowego serwera [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Testy wykonano lokalnie; wartości w terminalu pochodzą z rzeczywistych pomiarów:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Główne cechy

- Implementacja ramek `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` i `MAX_PUSH_ID` z RFC 9114.
- Pierwsza ramka strumienia sterującego musi to być `SETTINGS`; powtarzające się kluczowe strumienie jednokierunkowe są odrzucane, a nowe żądania odrzucane są na podstawie numeru strumienia z `GOAWAY`.
- Klient nigdy nie deklaruje `MAX_PUSH_ID`; po otrzymaniu `PUSH_PROMISE` lub strumienia pusha zamyka połączenie z kodem `H3_ID_ERROR`. Serwer po otrzymaniu `PUSH_PROMISE` odrzuca go z kodem `H3_FRAME_UNEXPECTED`.
- Nieznane typy ramek, typy ramek GREASE i nieznane ustawienia są bezpiecznie ignorowane; numery ramek zarezerwowane przez HTTP/2 są odrzucane z kodem `H3_FRAME_UNEXPECTED`.
- Tabela statyczna QPACK, liczby prefiksowe, ciągi Huffmana współdzielone przez [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), jednokierunkowe strumienie kodera i dekodera, wstawianie do tabeli dynamicznej, kopiowanie, cykliczne usuwanie, potwierdzanie segmentów, anulowanie strumieni i zwiększanie licznika wstawień. Długie nazwy pól i wartości pól niekodowane metodą Huffmana odwołują się bezpośrednio do bufora ramki HEADERS, bez ponownego kopiowania każdego pola.
- Gdy wymagany dla segmentu pól licznik wstawień nie został jeszcze osiągnięty, oczekuje się na strumień kodera po drugiej stronie; po dotarciu wpisu jest on natychmiast dekodowany, z uwzględnieniem zadeklarowanego limitu zablokowanych strumieni.
- Enkoder postępuje zgodnie z potwierdzeniem segmentu, zwiększając licznik przyjętych wstawek; po wyczerpaniu okna wpisów w tabeli dynamicznej (licznik + okno) przestaje wstawiać wpisy do tabeli dynamicznej, dzięki czemu wartość Required Insert Count nie zostanie odczytana przez stronę przeciwną jako wartość z przepełnienia.
- Typy połączeń serwerowych i klienckich zapewniają nagłówki żądania, strumieniowe ciała żądań, trailery, strumieniowe odpowiedzi oraz `GOAWAY`.
- Serwer parsuje nagłówki żądania niezależnie dla każdego strumienia żądania; powolne nagłówki nie blokują później przyjmowanych strumieni.
- Przy odrzuceniu nieprzeczytanego w całości ciała żądania lub odpowiedzi wysyłane jest `STOP_SENDING` do strony przeciwnej, zwalniając zasoby strumienia i limity kontroli przepływu połączenia.
- `read_timeout` ogranicza wyłącznie uzgadnianie strumieni jednokierunkowych oraz pojedynczy odczyt w strumieniu żądania lub odpowiedzi; już ustanowione strumienie sterujące i strumienie QPACK mogą pozostawać bezczynne przez długi czas, dlatego nie jest to limit bezczynności połączenia.
- `head_timeout` ogranicza całkowity czas odczytu pełnego nagłówka — od rozpoczęcia odczytu (włącznie z oczekiwaniem na pierwszy bajt) do zakończenia dekodowania pól — łącznie z blokadą QPACK; powolne lub zablokowane nagłówki nie zajmują na długo zadania nagłówkowego; odczyt ciała podlega nadal wyłącznie `read_timeout`.
- Zapis odpowiedzi podczas oczekiwania na kolejny fragment równolegle nasłuchuje `STOP_SENDING` od strony przeciwnej; po anulowaniu strumienia producent jest natychmiast budzony i kończy działanie.
- Nagłówki żądania są walidowane zgodnie z RFC 9114: nazwy nagłówków muszą być małe, wartości pól nie mogą zaczynać się ani kończyć znakiem SP lub HTAB, pseudonagłówki muszą poprzedzać zwykłe pola, nie mogą się powtarzać, pola hop-by-hop są zabronione, a `content-length` jest weryfikowane.

## Użycie

Pełny, działający przykład znajduje się w `examples/echo.rs`: uruchamia on punkt końcowy QUIC z podpisem własnym, obsługuje jedno żądanie i wypisuje odpowiedź.

Serwer po zakończeniu uzgadniania QUIC:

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

Klient:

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

Konfiguracja TLS dla QUIC musi zawierać `hio_h3::ALPN_H3` w `alpn_protocols`.

## Interfejs

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: ustawienia z ramki `SETTINGS` strony przeciwnej.
- `QpackEncoder` i `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` i `static_entry`: tabela dynamiczna oraz wpisy statyczne z RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` oraz `validate_field`: typy nagłówków po dekodowaniu i walidacja składni pól.
- `response_from_field` i `trailer_from_field`: analizują nagłówek odpowiedzi oraz segment trailer; każde pole jest skanowane gramatycznie tylko raz, a `content-length` jest analizowane w ramach tego samego skanowania.
- `Error`, `Result`, `code` oraz `ALPN_H3`: typy błędów i stałe protokołu.
