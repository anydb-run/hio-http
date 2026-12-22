# hio_h3

HTTP/3 at QPACK na ipinatupad batay sa transport layer ng [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Ipinapatupad ng crate ang mga frame, control flow, at bidirectional request flow ng RFC 9114, pati na rin ang static table ng RFC 9204 QPACK at ang bounded dynamic table na pinagsasaluhan ng lahat ng request sa iisang koneksyon. Bawat koneksyon ay gumagamit lamang ng isang QUIC connection, nananatili ang lahat ng stream sa kani-kanilang core, at walang `Arc`, lock, `dyn` object, o naka-box na future sa request path.

## Pagsusuri sa Performance

Ginagawa ang end-to-end na paghahambing gamit ang dual-stack server ng [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Pinapatakbo ito sa lokal na makina, at ang lahat ng numerong nasa terminal ay batay sa aktwal na pagsukat:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Mga Pangunahing Tampok

- Ipinapatupad ang mga frame na `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY`, at `MAX_PUSH_ID` ng RFC 9114.
- Ang unang frame ng control flow ay dapat na `SETTINGS`; tinatanggihan ang mga paulit-ulit na kritikal na unidirectional flow, at tinatanggihan ang mga bagong request ayon sa stream ID sa `GOAWAY`.
- Hindi kailanman idinedeklara ng client ang `MAX_PUSH_ID`; kapag nakatanggap ng `PUSH_PROMISE` o ng isang push stream, isinasara nito ang koneksyon gamit ang `H3_ID_ERROR`; kapag nakatanggap naman ang server ng `PUSH_PROMISE`, tinatanggihan pa rin ito gamit ang `H3_FRAME_UNEXPECTED`.
- Ligtas na binabalewala ang mga hindi kilalang uri ng frame, GREASE frame type, at hindi kilalang setting item; ang mga frame number na reserba sa HTTP/2 ay tinatanggihan gamit ang `H3_FRAME_UNEXPECTED`.
- Kasama sa QPACK ang static table, prefix integer, Huffman string na pinagsasaluhan sa pamamagitan ng [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), unidirectional flow para sa encoder at decoder, pagpasok sa dynamic table, pagkopya, circular eviction, segment acknowledgment, pagkansela ng stream, at pagtaas ng insertion count. Ang mga long field name at field value na hindi Huffman ay direktang tumutukoy sa buffer ng HEADERS frame, kaya hindi na kailangang kopyahin ang bawat field nang paisa-isa.
- Kapag hindi pa sapat ang insertion count na kailangan para sa field segment, hinihintay nito ang encoder flow ng kabilang panig; kapag dumating na ang entry, agad itong dine-decode at napapasailalim sa itinakdang limitasyon ng mga blocked stream.
- Patuloy na itinatulok ng encoder ang bilang ng mga natanggap na insertion bawat may kumpirmasyon ng segment, at kapag naubos na ang window ng mga entry sa dynamic table ay base sa bilang na iyon, hindi na ito mag-iinsert sa dynamic table. Hindi mababasa ng kabilang panig ang Required Insert Count bilang isang wrapped-around value.
- Ang mga uri ng koneksyon sa server at client ay nagbibigay ng request header, streamed request body, trailer, streamed response, at `GOAWAY`.
- Hihiwalay na ini-parse ng server ang request header para sa bawat request flow, kaya hindi haharangan ng mabagal na request header ang mga stream na tinanggap pagkatapos nito.
- Kapag itinapon ang hindi pa nababasang request body o response body, nagpapadala ng `STOP_SENDING` sa kabilang panig at pinapakawalan ang flow at ang flow-control quota ng koneksyon.
- Ang `read_timeout` ay sumasaklaw lamang sa unidirectional flow handshake at sa bawat pagbasa ng request o response flow; ang mga naitatag nang control flow at QPACK flow ay maaaring manatiling tahimik nang matagal, kaya hindi ito koneksyon idle timeout.
- Ang `head_timeout` ay sumasaklaw sa kabuuang tagal mula sa pagsisimula ng pagbasa ng isang kumpletong header (kasama ang paghihintay sa unang byte) hanggang sa makumpleto ang pag-decode ng mga field, kasama na ang paghihintay dahil sa QPACK blocking; ang mabagal o na-block na header ay hindi mananatiling kumukuha ng header task nang matagal; ang pagbasa ng body ay nananatiling sumasailalim lamang sa `read_timeout`.
- Habang naghihintay sa susunod na block, sabay na nakikinig ang pagsulat ng response sa `STOP_SENDING` mula sa kabilang panig; kapag kinansela ang stream, agad na ginigising ang producer para umalis.
- Ang request header ay nabe-verify ayon sa RFC 9114: dapat lowercase ang header name, hindi maaaring magsimula o magtapos sa SP o HTAB ang field value, dapat nauna ang mga pseudo-header sa mga regular na field, hindi maaaring magkaroon ng duplicate na pseudo-header, ipinagbabawal ang mga hop-by-hop field, at sinusuri ang `content-length`.

## Paggamit

Ang kumpletong halimbawang maaaring patakbuhin ay nasa `examples/echo.rs`: naglunsad ito ng isang self-signed QUIC endpoint, humahawak ng isang request, at nagpi-print ng response.

Pagkatapos makumpleto ng server ang QUIC handshake:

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

Client:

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

Dapat nakalista sa `alpn_protocols` ang `hio_h3::ALPN_H3` sa TLS configuration ng QUIC.

## Mga Interface

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: Ang mga setting mula sa `SETTINGS` frame ng kabilang panig.
- `QpackEncoder` at `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE`, at `static_entry`: Ang dynamic table at mga static entry ng RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` at `validate_field`: mga uri ng header at syntax validation ng mga field matapos i-decode.
- `response_from_field` at `trailer_from_field`: sinusuri ang response header segment at trailer segment; isang beses lang isinasagawa ang grammar scan sa bawat field, at pinaproseso ang `content-length` sa iisang iyan na scan.
- `Error`, `Result`, `code` at `ALPN_H3`: mga uri ng error at mga protocol constant.
