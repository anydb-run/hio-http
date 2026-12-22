[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![İngiliscə](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Sadələşdirilmiş Çincə](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio müştərisi və serveri tərəfindən ortaq istifadə olunan HTTP/2 xətt formatı primitivləri.

O, hər iki tərəfin mütləq eyni qalması lazım olan hissələri bir araya gətirir: RFC 7541 HPACK, RFC 9113 çərçivə kodlaşdırma və kodu açma, həmçinin bir nüvədə nəsillər üzrə yayım qapıları. Tamponlar üçün vahid şəkildə `hio_buf::LocalBuf` istifadə olunur; kodu açılmış sahələr və çərçivə yükləri artıq köçürülmədən ötürmə oxu pəncərəsinə istinad edir. Modullar bir-birindən müstəqildir və çağırıcı yalnız ehtiyac duyduğu hissələri daxil edir.

## Əsas xüsusiyyətlər

- HPACK statik cədvəli kompilyasiya zamanı yaradılır; tez-tez istifadə olunan sahələrin kodlaşdırılması üçün yalnız bir dəfə cədvəl axtarışı və uyğunlaşdırma aparılır, skanlama və ya ayırma tələb olunmur.
- Huffman cədvəli `hio_http_base` modulundan gəlir; kodu açma zamanı 12 bitlik sürətli cədvəllə bir anda bir və ya iki simvol çözülür, uzun kodlar isə standart uyğun bit-bit kodu açma üsuluna keçir; doldurma bitləri, inteqrasiya olunmuş EOS və genişləndirmə limiti yoxlanılır.
- Dinamik cədvəl maddələrin baytlarını bir `LocalBufMut` daxilində cəmləyir və yalnız təsviredicilər üçün dairəvi indeks saxlayır; ad hash zənciri dəqiq uyğunlaşdırma və yalnız ada əsaslanan uyğunlaşdırma hallarının hər ikisində cəmi bir keçid tələb edir.
- Kodu açan, çağırıcının qoyduğu limiti aşsa belə, başlıq blokunu tam şəkildə emal edir və beləliklə ortaq dinamik cədvəlin qarşı tərəflə sinxron qalmasını təmin edir; limitin aşılması yalnız müvafiq axının uğursuz olmasına səbəb olur.
- Çərçivə oxuyucusu eyni oxu pəncərəsindən yenidən istifadə edir; tam çərçivələr birbaşa pəncərə görünüşünə bölünür, kiçik çərçivələr əlavə oxu əməliyyatı tələb etmir və ayrıca ayırma aparılmır.
- Nəsillər üzrə yayım qapısı nəsli `Cell<u64>` ilə qeyd edir; gözləyənlər əvvəlcə nəsli götürüb sonra qeydiyyatdan keçir, buna görə yoxlama ilə qeydiyyat arasındakı vəziyyət dəyişiklikləri oyandırma siqnalını itirmir.
- Hər gözləmə müstəqil düyün saxlayır; eyni tapşırıq oyandırıcısını paylaşan bir neçə gözləmə bir-birini oyatmır və ya ləğv etmir.
- Yalnız `hio_buf`, `hio_sync` və `hio_trait` modullarından asılıdır, konkret ötürmə və ya hadisə dövrünə bağlanmır.

## İstifadə

Üç modul ayrıca daxil edilə bilər. Bir çərçivəni oxumaq:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx — istənilən AsyncReadRent ötürməsidir.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id və frame.payload
}
```

Tələb başlıq blokunu kodu açmaq:

```rust
use hio_h2::hpack::HpackDecoder;

// raw — tam başlıq blokunun LocalBuf versiyasıdır.
let mut dec = HpackDecoder::new();
// max_list_size — RFC 9113 6.5.2 bölməsindəki header list size-dir.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name və field.val — LocalBuf görünüşləridir.
  }
}
```

Bir sahəni kodlaşdırmaq:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Ortaq vəziyyət dəyişikliyini gözləmək:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## İnterfeyslər

- `frame`: `Frame` və `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, həmçinin çərçivə növləri, bayraqlar, xəta kodları, ayar identifikatorları və ölçü sabitləri.
- `head`: `PendingHead`, `HeadFragErr` və `MAX_EMPTY_FRAG` — bayt limiti və boş çərçivə büdcəsi əsasında `CONTINUATION`-lar arasında başlıq bloklarını artımlı şəkildə birləşdirir.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` və `ENTRY_OVERHEAD`; sonlama seqmentinin yoxlanılması üçün `trailer_ok`; Huffman kodlaşdırma və kodu açma `hio_http_base` vasitəsilə yenidən ixrac olunur: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` və `wait`.
- `mux`: müştəri və server tərəfindən ortaq istifadə olunan bağlantı multipleksinqi vəziyyət maşını (`conn::{Conn, Slot, Role, Fail}`), qəbuletmə pəncərəsi və kredit ölçüsü (`flow::{ConnFlow, StreamFlow}`), axın identifikator məkanı (`id::StreamId`), çıxış çərçivələri növbəsi (`out::{Out, MAX_PENDING_CTRL}`), toplu yazma tapşırıqları (`pump::{Writer, write_pump}`, `Unsupported` üçün avtomatik ardıcıllıq ilə geri qayıtma) və axın idarəetməsi üzrə gövdə göndərilməsi (`send::{Env, SendSlot, SendEnd, send_body}`).
