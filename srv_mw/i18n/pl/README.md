[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Angielski](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![Chiński uproszczony](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

Uniwersalne middleware HTTP w [hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv): zaufane adresy IP klientów, CORS, ograniczenia rozmiaru treści żądania oraz logowanie czasu obsługi żądania.

Middleware odczytuje wyłącznie nagłówki żądania, adres sąsiada połączenia oraz atrybuty żądania; nie rozpoznaje fragmentacji RPC, plików cookie urządzeń ani kodów weryfikacyjnych, dzięki czemu zwykłe aplikacje serwerowe i jądro RPC mogą współdzielić ten sam zestaw warstw.

## Funkcje

- `RealIp` kolejno analizuje adres klienta z `CF-Connecting-IP`, `X-Real-IP` oraz ostatniego elementu `X-Forwarded-For`, obsługując formaty `ip:port` i `[ipv6]:port`. Nagłówki proxy są odczytywane tylko po jawnym włączeniu zaufania; nagłówek o pojedynczej wartości musi wystąpić dokładnie raz i zostać przeanalizowany jako całość — powtórzenia lub przecinki powodują odrzucenie. Pierwszy istniejący nagłówek w podanej kolejności jest analizowany jako jedyny; gdy żaden nagłówek nie jest dostępny lub nie można go przeanalizować, jako zapasowe źródło stosowany jest adres sąsiada połączenia. Do niezależnej analizy nagłówka należy wywołać `RealIp::parse_head`.
- `set_real_ip` zapisuje przeanalizowany `IpAddr` w atrybutach żądania, natomiast `real_ip_of` / `real_ip_of_attr` odczytują go z fallbackiem na adres sąsiada. `Ip` opakowuje adres w wartość żądania.
- `Cors` odpowiada kodem `204` na wstępne żądania `OPTIONS` zawierające `Access-Control-Request-Method`, ujawniając dozwolone metody i nagłówki; zwykłe żądania `OPTIONS` są normalnie przekazywane do routingu. `Cors::new` domyślnie zezwala na dowolne źródła bez uwierzytelnienia, dlatego odpowiedź zawiera `*` i nie zawiera pól uwierzytelniających. Uwierzytelnienie należy jawnie włączyć za pomocą `with_credential(true)`; od tego momentu strategia wieloznaczności odzwierciedla źródło żądania zamiast `*`. Strategie oparte na źródle żądania zawsze wysyłają `Vary: Origin`, nawet gdy żądanie nie zawiera źródła. Powtórzone nagłówki `Origin` są odrzucane: nie biorą udziału we wstępnej weryfikacji ani nie są odzwierciedlane. `CorsOrigin` obsługuje dowolne źródła, odzwierciedlanie źródła oraz stałe listy. Domyślnie dozwolony jest wyłącznie nagłówek `content-type`; pozostałe nagłówki należy jawnie dodać za pomocą `allow_header`.
- `BodyLimit` odrzuca żądanie kodem `413`, gdy zadeklarowana długość lub zebrana treść żądania przekracza limit.
- `TraceLog` za pośrednictwem `log` wypisuje na celu `hio_srv_mw::trace` metodę, ścieżkę, ostateczny kod statusu, sparsowany adres klienta oraz czas obsługi, dołączając w ustrukturyzowanym formacie KV liczbę bajtów odpowiedzi `byte` oraz informację o nieprawidłowym zakończeniu przepływu `outcome`. W przypadku odpowiedzi buforowanych (nie strumieniowych), wartość `byte` jest pobierana w momencie powrotu middleware z `Response::body_len`, co następuje przed wbudowaną kompresją po stronie serwera oraz kodowaniem przez `CompressLayer::new` / `with_cfg` na etapie zapisu; jeśli używany jest niestandardowy stos `CompressLayer::with_stack` i należy uwzględnić długość buforowanej odpowiedzi po zakodowaniu, `CompressLayer::with_stack` należy umieścić wewnątrz `TraceLog`. W przypadku zwykłych odpowiedzi strumieniowych oraz odpowiedzi z opóźnionym zapisem nagłówka, wpis logistyczny jest emitowany po zakończeniu lub przerwaniu przepływu; czas obsługi, kod statusu oraz `byte` są rejestrowane na podstawie faktycznej liczby bajtów zapisanych w sieci po kompresji; poziom logowania jest automatycznie dobierany na podstawie kodu statusu i wyniku przepływu: `Info`, `Warn` (4xx lub `aborted`) lub `Error` (5xx lub `io_err`); jeśli cel nie ma włączonego poziomu `Error`, czas obsługi nie jest mierzony.

## Użycie

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // Źródła z uwierzytelnieniem oraz nagłówki kodów weryfikacyjnych wymagają jawnego zezwolenia
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Warstwy zarejestrowane później znajdują się na zewnątrz; RealIp najpierw parsuje adres, dzięki czemu TraceLog może zarejestrować prawdziwy adres IP klienta
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

Te warstwy można również bezpośrednio podłączyć do routera `hio_srv`.

`Ip` integruje się z jądrem RPC za pomocą ekstraktora:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## Interfejsy

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; implementuje `Layer`.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: funkcje typowanego zapisu i odczytu; klucz atrybutu jest stałą wewnętrzną i może przechowywać wyłącznie `IpAddr`.
- `Ip`: `get` oraz publicznie dostępne pole adresu; implementuje `hix::Extract`, a funkcje biznesowe odbierają wartość jako `Ext<Ip>`.
- `Cors` i `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
