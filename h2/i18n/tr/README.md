[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Basitleştirilmiş Çince](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio istemcisi ve sunucusu tarafından ortak kullanılan HTTP/2 hat formatı primitifleri.

Her iki tarafın da tutarlı tutması gereken kısımları bir araya getirir: RFC 7541 HPACK, RFC 9113 çerçeve kodlama/çözme ve tek çekirdek üzerindeki nesil yayın kapıları. Tamponlar için tek tip olarak `hio_buf::LocalBuf` kullanılır; çözülen alanlar ve çerçeve yükleri artık kopyalanmaz, doğrudan aktarım okuma penceresini işaret eder. Modüller birbirinden bağımsızdır; çağıran taraf yalnızca ihtiyaç duyduğu kısımları dahil eder.

## Temel özellikler

- HPACK statik tablosu derleme zamanında oluşturulur; sık kullanılan alanların kodlanması yalnızca bir kez tablo eşleştirme gerektirir, tarama veya tahsis yapılmaz.
- Huffman tablosu `hio_http_base` modülünden gelir; çözümlemede 12 bitlik hızlı tablo ile bir veya iki sembol tek seferde çözülür, uzun kodlar için standart bit-bit çözümlemeye geri dönülür; dolgu bitleri, gömülü EOS ve genişletme üst sınırı denetlenir.
- Dinamik tablo, girdi baytlarını tek bir `LocalBufMut` içinde toplar; yalnızca tanımlayıcılar için döngüsel bir indeks tutar. Ad hash zinciri sayesinde hem tam eşleşmeler hem de yalnızca ad eşleşmeleri tek bir dolaşım işlemiyle gerçekleştirilir.
- Çözücü, çağıran tarafın belirlediği üst sınırı aşsa bile başlık bloğunun tamamını tüketerek paylaşılan dinamik tablonun karşı tarafla senkronize kalmasını sağlar; sınır aşımı yalnızca ilgili akışın başarısız olmasına neden olur.
- Çerçeve okuyucu aynı okuma penceresini yeniden kullanır; tam çerçeveler doğrudan pencere görünümlerine bölünür, küçük çerçeveler ek okuma işlemi gerektirmez ve ayrı tahsis yapılmaz.
- Nesil yayın kapısı, nesil sayısını bir `Cell<u64>` ile kaydeder; bekleyenler önce nesil sayısını günceller ve ardından kaydolarak kontrol ile kayıt arasında meydana gelen durum değişikliklerinin uyandırma mesajını kaybetmemesini sağlar.
- Her bekleme işlemi bağımsız bir düğüm tutar; aynı görev uyandırıcısını paylaşan birden fazla bekleyen, birbirini uyandırmaz veya iptal etmez.
- Sadece `hio_buf`, `hio_sync` ve `hio_trait` modüllerine bağımlıdır; belirli bir aktarım veya olay döngüsüne bağlanmaz.

## Kullanım

Üç modül ayrı ayrı dahil edilebilir. Bir çerçeve okuma:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx, herhangi bir AsyncReadRent aktarımıdır.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id ve frame.payload
}
```

Talep başlık bloğunu çözme:

```rust
use hio_h2::hpack::HpackDecoder;

// raw, tam başlık bloğunu içeren bir LocalBuf'tur.
let mut dec = HpackDecoder::new();
// max_list_size, RFC 9113 6.5.2 bölümündeki header list size değeridir.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name ve field.val, LocalBuf görünümleridir.
  }
}
```

Bir alan kodlama:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Paylaşılan durum değişikliğini bekleme:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Arayüz

- `frame`: `Frame` ve `FrameReader`; `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame` ile çerçeve türleri, bayraklar, hata kodları, ayar tanımlayıcıları ve boyut sabitleri.
- `head`: `PendingHead`, `HeadFragErr` ve `MAX_EMPTY_FRAG`; bayt üst sınırı ve boş çerçeve tahsisine göre `CONTINUATION` boyunca uzanan başlık bloklarını kademeli olarak birleştirir.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` ve `ENTRY_OVERHEAD`; sonda doğrulama için `trailer_ok`; Huffman kodlama/çözme işlemleri `hio_http_base` modülünden yeniden dışa aktarılır: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` ve `wait`.
- `mux`: istemci ve sunucu tarafından ortak kullanılan bağlantı çoklama durum makinesi (`conn::{Conn, Slot, Role, Fail}`), alım penceresi ve kredi ölçümü (`flow::{ConnFlow, StreamFlow}`), akış tanımlayıcı uzayı (`id::StreamId`), giden çerçeve kuyruğu (`out::{Out, MAX_PENDING_CTRL}`), toplu yazma görevi (`pump::{Writer, write_pump}`, `Unsupported` durumunda otomatik sıralı geri dönüş destekler) ve akış kontrollü gövde gönderimi (`send::{Env, SendSlot, SendEnd, send_body}`).
