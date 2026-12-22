[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angielski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Chiński uproszczony](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Prymitywy formatu liniowego HTTP/2 współdzielone przez klienta i serwer hio.

Łączy w jednym miejscu elementy, które obie strony muszą utrzymywać spójne: HPACK z RFC 7541, kodowanie i dekodowanie ramek z RFC 9113 oraz bramki rozgłoszeniowe generacji na pojedynczym rdzeniu. Bufory są ujednolicone i wykorzystują `hio_buf::LocalBuf`; zdekodowane pola oraz ładunki ramek wskazują na okno odczytu transmisji, bez dodatkowego kopiowania. Moduły są od siebie niezależne, a wywołujący importuje tylko potrzebne fragmenty.

## Główne cechy

- Statyczna tabela HPACK jest generowana w czasie kompilacji; kodowanie często używanych pól wymaga jedynie jednorazowego wyszukiwania w tabeli, bez skanowania i alokacji.
- Tabela Huffmana pochodzi z `hio_http_base`; podczas dekodowania 12-bitowa tabela szybka pozwala jednorazowo rozkodować jeden lub dwa symbole, a w przypadku długich kodów następuje powrót do specyfikacyjnego dekodowania bit po bicie; sprawdzane są bity uzupełniające, osadzony znak EOS oraz górna granica rozszerzania.
- W tabeli dynamicznej bajty wpisów są skoncentrowane w jednym `LocalBufMut`, a dla deskryptorów utrzymywany jest jedynie wskaźnik cykliczny; łańcuch haszujący nazw sprawia, że zarówno dokładne dopasowanie, jak i dopasowanie wyłącznie według nazwy wymagają tylko jednego przebiegu.
- Nawet po przekroczeniu limitu narzuconego przez wywołującego dekoder przetwarza cały blok nagłówków, zapewniając synchronizację współdzielonej tabeli dynamicznej z drugą stroną; przekroczenie limitu powoduje jedynie niepowodzenie odpowiedniego strumienia.
- Czytnik ramek ponownie wykorzystuje to samo okno odczytu; pełne ramki są bezpośrednio dzielone na widoki okna, a małe ramki nie zwiększają liczby operacji odczytu ani nie wymagają osobnej alokacji.
- Bramka rozgłoszeniowa generacji zapisuje numer generacji w `Cell<u64>`; oczekujący najpierw aktualizują numer generacji, a następnie się rejestrują, dzięki czemu zmiany stanu, które nastąpią między sprawdzeniem a rejestracją, nie spowodują utraty powiadomienia.
- Każde oczekiwanie posiada własny węzeł; wiele oczekiwań współdzielących ten sam budzik zadania nie będzie się wzajemnie budzić ani anulować.
- Opiera się wyłącznie na `hio_buf`, `hio_sync` i `hio_trait`, bez wiązania z konkretną transmisją czy pętlą zdarzeń.

## Użycie

Trzy moduły można importować oddzielnie. Odczyt jednej ramki:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx to dowolna transmisja AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id oraz frame.payload
}
```

Dekodowanie bloku nagłówków żądania:

```rust
use hio_h2::hpack::HpackDecoder;

// raw to kompletny blok nagłówków w LocalBuf.
let mut dec = HpackDecoder::new();
// max_list_size to header list size z RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name i field.val to widoki LocalBuf.
  }
}
```

Kodowanie pola:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Czekanie na zmianę współdzielonego stanu:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfejsy

- `frame`: `Frame` i `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` oraz stałe określające typy ramek, flagi, kody błędów, identyfikatory ustawień i rozmiary.
- `head`: `PendingHead`, `HeadFragErr` oraz `MAX_EMPTY_FRAG` — stopniowe składanie bloków nagłówkowych rozciągających się na `CONTINUATION` zgodnie z limitem bajtowym i przydziałem pustych ramek.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` i `ENTRY_OVERHEAD`, sprawdzanie segmentu końcowego `trailer_ok` oraz kodowanie i dekodowanie Huffmana eksportowane ponownie z `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` i `wait`.
- `mux`: wspólna dla klienta i serwera maszyna stanów multipleksowania połączeń (`conn::{Conn, Slot, Role, Fail}`), okno odbioru i rozliczanie kredytów (`flow::{ConnFlow, StreamFlow}`), przestrzeń identyfikatorów strumieni (`id::StreamId`), kolejka ramek wychodzących (`out::{Out, MAX_PENDING_CTRL}`), zadania masowego zapisu (`pump::{Writer, write_pump}`, z automatycznym sekwencyjnym cofnięciem przy `Unsupported`) oraz wysyłanie treści z kontrolą przepływu (`send::{Env, SendSlot, SendEnd, send_body}`).
