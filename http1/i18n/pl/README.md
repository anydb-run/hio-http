[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angielski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Chiński uproszczony](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Wspólna dla klienta i serwera hio warstwa bajtowa fragmentacji HTTP/1.1.

Oba kierunki parsują ten sam format linii, dlatego wrażliwe na bezpieczeństwo jądro parsowania zachowywane jest w pojedynczej instancji: podział linii pól, okno wstępnej rejestracji, dekodowanie transferu chunked oraz składanie pól połączenia/fragmentacji. Tabela tokenów i skanowanie bajtów kontrolnych z RFC 9110 pochodzą z [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) i są współdzielone z HTTP/2 oraz HTTP/3. Każda warstwa protokołu zachowuje jedynie własną linię początkową, strategię kierunku i mapowanie błędów.

## Główne cechy

- Wspólne skanowanie bajtów kontrolnych sprawdza osiem bajtów naraz w operacji na słowie maszynowym, a tabela tokenów jest generowana w czasie kompilacji.
- Nazwy pól i ich wartości są zakresami bajtów w oknie odczytu; podział pól nie kopiuje zawartości.
- Okno odczytu przesuwa jedynie pozycję zużycia, nie przenosząc bajtów; pełny nagłówek jest bezpośrednio dzielony na widoki zero-copy tego samego bloku.
- Pojedynczy inkrementalny skaner nagłówków przechowuje kursor linii, wyznaczanie CRLF i pustych linii, licznik pól oraz dwa limity; klient i serwer dostarczają jedynie linię początkową, strategię kierunku oraz konstrukcję błędów.
- Składanie pól `Connection`, `Content-Length` i `Transfer-Encoding` jest realizowane raz w tym crate; obie strony wybierają jedynie strategię powtarzania długości i obsługi nieznanego kodowania.
- Dekoder chunked przechowuje jedynie maszynę stanów; okno odczytu, transfer i przekroczenie czasu są zapewniane przez połączenie.
- Pojedynczy typ błędu rozróżnia przemyt, błąd protokołu, błąd pola, przekroczenie limitu, EOF, przekroczenie czasu i awarię transferu; każda strona mapuje go na własne błędy.
- Zależności wyłącznie od `hio_buf`, `hio_exec` i `hio_trait`; brak powiązania z konkretnym transportem ani pętlą zdarzeń.

## Użycie

Podział linii na pola:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name i field.val pożyczają bajty z danych wejściowych.
```

Odczyt nagłówka z dowolnego transportu `AsyncReadRent`, a następnie odczyt treści chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Ciągle uzupełniaj okno odczytu, aż zawiera pełny nagłówek, a następnie go wydziel.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Przekaż bajty wywołującemu, a następnie je zużyj.
  body.consume(cnt);
}
```

## Interfejsy

- Gramatyka: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Zakresy: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Składanie fragmentacji: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Okno odczytu: `Recv`.
- Skanowanie nagłówków: `HeadScan`, `HeadLine`.
- Treść: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Błędy: `FrameErr`, `TXT_BARE_LF` oraz współdzielone przez klienta i serwer komunikaty tekstowe `text`.
