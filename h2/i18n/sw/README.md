[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Kiingereza](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Kichina Kiarifu](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

Vipimo vya msingi vya muundo wa mstari wa HTTP/2 vinavyoshirikiwa na kiyombo na seva ya hio.

Huvikoa pamoja sehemu ambazo pande zote lazima ziwe sawa: RFC 7541 HPACK, ufasili na ufanyaji wa fremu wa RFC 9113, pamoja na mlango wa utangazaji wa vizazi kwenye kiini kimoja. Kumbukumbu zote hutumia `hio_buf::LocalBuf`; viwango vilivyofasiliwa na mzigo wa fremu huviringia kwenye dirisha la usomaji wa uhamisho bila kunakili tena. Moduli zinatenganiana, na mpiga anaingiza sehemu anazohitaji tu.

## Sifa kuu

- Meza tuli ya HPACK huzalishwa wakati wa uundaji; ufasili wa viwango vinavyotumiwa mara kwa mara unahitaji tu utafutaji mmoja kwenye meza, bila kusafu wala kugawanya kumbukumbu.
- Meza ya Huffman hutoka kwenye `hio_http_base`; wakati wa ufasili, meza ya haraka ya biti 12 hutoa alama moja au mbili kwa mara moja, huku misimbo mirefu ikirudi kwenye ufasili wa kawaida biti kwa biti; biti za kujaza, EOS iliyofungwa ndani na kikomo cha upanuzi vyote hupimwa.
- Meza hai hukusanya baiti za vigezo katika `LocalBufMut` moja, huku inahifadhi fahirisi ya duaradufu kwa ajili ya maelezo pekee; mnyororo wa hashi ya majina hufanya uthabiti sahihi na uthabiti wa majina pekee vyote vihitimishwe kwa kupita mara moja tu.
- Hata kama inapovuka kikomo kilichowekwa na mpiga, kifasili huchukua bloku nzima ya vichwa ili kuhakikisha meza hai inayoshiriki inasawazishwa na upande mwingine; kuvuka kikomo hufanya mtiririko husika tu kushindwa.
- Msomaji wa fremu hutumia tena dirisha hilo lilelile la usomaji; fremu nzima hugawanywa moja kwa moja kuwa maoni ya dirisha, na fremu ndogo haziongezi idadi ya usomaji wala kugawanya kumbukumbu tofauti.
- Mlango wa utangazaji wa vizazi hutumia `Cell<u64>` kurekodi kizazi; wanaosubiri huchukua kizazi kwanza kisha kujisajili, hivyo mabadiliko ya hali yanayotokea kati ya ukaguzi na usajili hayapotezi wito wa kuamsha.
- Kila anayesubiri hushikilia kiini chake; wanaosubiri wengi wanaoshiriki chanzo kimoja cha kuamsha kazi hawataamshana wala kughairiana.
- Hutegemea tu `hio_buf`, `hio_sync` na `hio_trait`, bila kujazimishwa na uhamisho mahususi wala mzunguko wa matukio.

## Matumizi

Moduli hizi tatu zinaweza kuingizwa kila moja peke yake. Kusoma fremu moja:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx ni uhamisho wowote wa AsyncReadRent.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id na frame.payload
}
```

Kufasili bloku ya vichwa vya ombi:

```rust
use hio_h2::hpack::HpackDecoder;

// raw ni LocalBuf yenye bloku nzima ya vichwa.
let mut dec = HpackDecoder::new();
// max_list_size ni header list size ya RFC 9113 6.5.2.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name na field.val ni maoni ya LocalBuf.
  }
}
```

Kufasili kiwango kimoja:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Kusubiri mabadiliko ya hali inayoshiriki:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Vizio

- `frame`: `Frame` na `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, pamoja na aina za fremu, alama, msimbo wa makosa, vitambulisho vya mipangilio na vigezo vya ukubwa.
- `head`: `PendingHead`, `HeadFragErr` na `MAX_EMPTY_FRAG`; upakiaji kwa hatua za kubadilisha bloki za kichwa zinazopita `CONTINUATION` kulingana na mipaka ya baite na bajeti ya fremu tupu.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` na `ENTRY_OVERHEAD`, pamoja na ukaguzi wa sehemu ya mwisho `trailer_ok`; ufasili na ufasili wa Huffman hutopelekwa upya kutoka `hio_http_base`: `huffman_encode`, `huffman_encode_into`, `huffman_len`, `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` na `wait`.
- `mux`: mashine ya hali ya kugawanya muunganisho inayoshirikiwa kati ya kiyanga na seva (`conn::{Conn, Slot, Role, Fail}`), dirisha la kupokea na kipimo cha mkopo (`flow::{ConnFlow, StreamFlow}`), nafasi ya utambulisho wa mtiririko (`id::StreamId`), foleni ya fremu zinazotumwa (`out::{Out, MAX_PENDING_CTRL}`), kazi za kuandika kwa wingi (`pump::{Writer, write_pump}`, ikiwa na kurudi nyuma kwa mpangilio kiotomatiki kwa `Unsupported`), na utumaji wa maudhui ya udhibiti wa mtiririko (`send::{Env, SendSlot, SendEnd, send_body}`).
