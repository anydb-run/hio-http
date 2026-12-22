[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Ingelesa](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/README.md) [![Txineraz sinplifikatua](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/h2/i18n/zh/README.md)

# hio_h2

hio bezeroaren eta zerbitzariaren artean partekatutako HTTP/2 linearen formatuko primitiboak.

Bi aldeek batera mantendu behar dituzten atalak elkarrekin biltzen ditu: RFC 7541 HPACK, RFC 9113 markoen kodetzea eta deskodetzea, baita nukleo bakarreko belaunaldien difusio-ataria ere. Buferrak bateratuta kudeatzen dira `hio_buf::LocalBuf` erabiliz; deskodetutako atalak eta markoen gorputzak transmisioaren irakurketa-leihora seinalatzen dute, kopiorik egin gabe. Moduluek elkarrengandik independenteak dira, eta deitzaileak behar dituen atalak soilik sartzen ditu.

## Ezaugarri nagusiak

- HPACK taula estatikoa konpilazioan sortzen da; ohiko atalen kodeak taulan behin bakarrik egiten du bilaketa, gogoratze-zerrendarik edo esleipenik egin gabe.
- Huffman taula `hio_http_base`-tik dator; deskodetzean, 12 biteko taula azkar batek ikur bat edo bi deskodetzen ditu aldi bakarrean, eta kode luzeetarako, berriz, arauaren arabera bit bitan deskodetzen dira; betetze-bitak, barneko EOSak eta zabaltze-mugak egiaztatzen dira.
- Taula dinamikoak sarrera-byteak `LocalBufMut` bakar batean biltzen ditu; deskriptoreetarako soilik mantentzen du eraztun-formako indizea. Izenen hash-zerrendari esker, doitasunezko parekatzeak eta izen bakarretiko parekatzeak ibilaldi bakar bat besterik ez dute behar.
- Deskodetzaileak, deitzailearen muga gaindituta ere, goiburu-bloke osoa kontsumitzen du, partekatutako taula dinamikoaren eta urruneko aldearen arteko sinkronizazioa bermatzeko; muga gainditzeak fluxu hori soilik huts egiten du.
- Markoen irakurgailuak irakurketa-leiho bera berrerabiltzen du; marko osoak zuzenean banatzen dira leihoaren ikuspegi gisa, marko txikiek irakurketa-aldi gehigarriak eragin gabe eta esleipen bereizirik egin gabe.
- Belaunaldien difusio-atariak `Cell<u64>` bat erabiltzen du belaunaldia erregistratzeko; itxaronekoek lehenik belaunaldia ordezkatu eta gero erregistratzen dira, eta egiaztapenaren eta erregistroaren artean gertatutako egoera-aldaketek ez dute esnatze-sigla galduko.
- Itxaronaldi bakoitzak nodo independente bat dauka; zereginaren esnatze-sigla bera partekatzen duten itxaronaldi anitzek ez dute elkar esnatzen edo bertan behera uzten.
- `hio_buf`, `hio_sync` eta `hio_trait` soilik ditu mendekotasuntzat; ez dago transmisio edo gertaera-begizta jakin batera lotuta.

## Erabilera

Hiru moduluei banaka egin dakieke erreferentzia. Marko bat irakurtzeko:

```rust
use hio_h2::frame::{FrameReader, read_frame};

let mut reader = FrameReader::new();
// rx edozein AsyncReadRent transmisio da.
while let Some(frame) = read_frame(&mut rx, &mut reader).await? {
  // frame.kind, frame.flag, frame.id eta frame.payload
}
```

Eskatze-goiburu-blokea deskodetzeko:

```rust
use hio_h2::hpack::HpackDecoder;

// raw goiburu-bloke osoaren LocalBuf bat da.
let mut dec = HpackDecoder::new();
// max_list_size RFC 9113 6.5.2 ataleko goiburu-zerrendaren tamaina da.
let decoded = dec.decode_buf(&raw, max_list_size, max_header_cnt)?;
if !decoded.oversize {
  for field in &decoded.field_li {
    // field.name eta field.val LocalBuf ikuspegiak dira.
  }
}
```

Atal bat kodetzeko:

```rust
use hio_h2::hpack::HpackEncoder;

let mut enc = HpackEncoder::new();
let buf = enc.encode_header_buf("content-type", "text/plain");
```

Partekatutako egoeraren aldaketa baten zain egoteko:

```rust
use hio_h2::gate::Gate;

let gate = Gate::new();
let seen = gate.ver();
if !ready() {
  gate.wait(seen).await;
}
```

## Interfazeak

- `frame`: `Frame` eta `FrameReader`, `read_frame`, `read_frame_bounded`, `body_range`, `read_u32`, `frame_buf`, `head_buf`, `data_head`, `goaway_payload`, `setting_frame`, baita marko moten, ikurraldeen, akats-kodeen, ezarpen-identifikatzaileen eta tamaina-konstanteen definizioak ere.
- `head`: `PendingHead`, `HeadFragErr` eta `MAX_EMPTY_FRAG`; byte-muga eta marko hutsen aurrekontuaren arabera, `CONTINUATION`-ek zehar buru-blokeak gehikuntzaz osatzen dira.
- `hpack`: `HpackEncoder`, `HpackDecoder`, `DecodedBlock`, `HpackField`, `HpackError`, `MAX_DYNAMIC_TABLE_SIZE` eta `ENTRY_OVERHEAD`; amaierako atalaren egiaztapena `trailer_ok` bidez egiten da. Huffman kodetzea eta deskodetzea `hio_http_base`-tik birkaleratzen dira: `huffman_encode`, `huffman_encode_into`, `huffman_len` eta `huffman_decode`.
- `gate`: `Gate::new`, `ver`, `bump` eta `wait`.
- `mux`: bezeroaren eta zerbitzariaren artean partekatutako konexioaren multiplexazio-egoera-makina (`conn::{Conn, Slot, Role, Fail}`), jasotze-leihoak eta kreditu-neurgaia (`flow::{ConnFlow, StreamFlow}`), fluxu-identifikatzaileen espazioa (`id::StreamId`), irteerako marko-ilarak (`out::{Out, MAX_PENDING_CTRL}`), idazketa-bulketako zereginak (`pump::{Writer, write_pump}`, `Unsupported`-ek automatikoki segida-atzeraegitea onartuz) eta fluxu-kontrolaren gorputz-bidaketa (`send::{Env, SendSlot, SendEnd, send_body}`).
