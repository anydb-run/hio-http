# hio_h3

HTTP/3 û QPACK ku li ser qata veguhastinê ya [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md) hatine pêkanîn.

Crate çarçoveyên RFC 9114, herikîna kontrolê û herikînên daxwazê yên du-alî, herwiha tabloya statîk a RFC 9204 QPACK û tabloya dînamîk a sînordarkirî ku hemû daxwazên di heman girêdanê de parve dikin, pêk tîne. Her girêdan tenê yek girêdana QUIC digire, hemû herikîn li ser navika xwe dimînin, û di rêça daxwazê de `Arc`, kilît, objeya `dyn` an future-a pakêtkirî tune ye.

## Nirxandina performansê

Bi servera du-stack a [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md) berawirdkirina dawiya-bi-dawî tê kirin. Test li ser makîneya herêmî tên xebitandin û nirxên di terminalê de hemû encamên pîvandina rastîn in:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Taybetmendiyên bingehîn

- Çarçoveyên `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` û `MAX_PUSH_ID` yên RFC 9114 pêk tîne.
- Çarçoveya pêşîn a herikîna kontrolê divê `SETTINGS` be; herikînên yek-alî yên sereke yên dubare tên redkirin û daxwazên nû li gorî hejmara herikînê ya di `GOAWAY` de tên redkirin.
- Kliant qet `MAX_PUSH_ID` nadeklare; dema `PUSH_PROMISE` yan herikîna pushê distîne, têkiliyê bi `H3_ID_ERROR` digire; server jî dema `PUSH_PROMISE` distîne, bi `H3_FRAME_UNEXPECTED` red dike.
- Tîpên çarçoveyê yên nenas, tîpên çarçoveyê yên GREASE û maddên sazkeriyê yên nenas bi ewle tên paşguhkirin; hejmarên çarçoveyê yên ji bo HTTP/2 veqetandî bi `H3_FRAME_UNEXPECTED` tên redkirin.
- Tabloya statîk a QPACK, hejmarên pêşgirê, zincîrên Huffman ên bi rêya [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) tên parvekirin, herikên yekalî yên kodker û vekodker, têxistina tabloya dînamîk, kopîkirin, derxistina çerxî, piştrastkirina parçeyan, betalkirina herikê û zêdekirina jimara têxistinê. Navên qadên dirêj û nirxên qadên ku Huffman nînin rasterast referansa tampona çarçoveya HEADERS dikin û êdî qad bi qad nayên kopîkirin.
- Dema ku jimara têxistinê ya ji bo parçeyên qadê hîn negihîştiye, li benda herikê kodker ê aliyê din dimîne; piştî ku ketin digihîjin, yekser tên vekodkirin û bi sînorê herikên astengkirî yên hatine deklarekirin tên sînordarkirin.
- Enkoder bi erêkirina parçeyan hejmartina îxalekirinên wergirtî pêşve dike, û piştî ku kombûna vê hejmarê bi pencereya beşên tabloya dînamîk qebîh bû, dîsa beş di tabloya dînamîk de naxale; Required Insert Count ji aliyê hemberî ve wekî nirxa vegerînê naxwê.
- Tîpên têkiliyê yên server û kliant serserdanên daxwazê, laşê daxwazê yê herikbar, trailer, bersiva herikbar û `GOAWAY` peyda dikin.
- Server ji bo her herikê daxwazê serserdanên daxwazê bi serê xwe analîz dike; serserdanên daxwazê yên hêdî herikên paşê tên pejirandin asteng nakin.
- Dema ku laşê daxwazê yan bersivê yê nexwendî tê avêtin, `STOP_SENDING` ji aliyê din tê şandin û kapasîteya kontrola herikê ya herikê û têkiliyê tên berdan.
- `read_timeout` tenê destpêkirina herikên yekalî û xwendina yekcarî ya herikên daxwazê yan bersivê sînordar dike; herikên kontrolê yên avakirî û herikên QPACK dikarin demeke dirêj bêdeng bimînin, ji ber vê yekê ew dema bêkarbûna têkiliyê nîne.
- `head_timeout` dema giştî ya serserdanekê yekpare ji destpêka xwendinê (bi bendana byte-a yekem re) heta temamkirina vekodkirina qadan sînordar dike; ev dema bendana QPACK a astengkirî jî dihewîne. Serserdanên hêdî yan astengkirî demeke dirêj karûbarê serserdanan dagir nakin; xwendina bodyê hîn tenê bi `read_timeout` tê sînordarkirin.
- Di dema nivîsandina bersivê de, li benda parçeya din de herikê `STOP_SENDING` ê aliyê din jî tê şopandin; dema herik tê betalkirin, hilberîner yekser tê hişyarkirin û derkeve.
- Serserdanên daxwazê li gorî RFC 9114 tên kontrolkirin: navên serserdanan divê bi tîpên biçûk bin, nirxên qadan divê bi SP an HTAB dest pê nekin û bi wan biqedin, serserdanên pseudo divê berî qadên asayî bin, serserdanên pseudo divê dubare nebin, qadên hop-by-hop qedexe ne, û `content-length` jî tê kontrolkirin.

## Bikaranîn

Mînakeke temam û karbar di `examples/echo.rs` de ye: ew xaleke QUIC a bi îmzeya xwe dest pê dike, daxwazekê derdixe û bersivê çap dike.

Piştî ku destpêkirina QUICê bi ser ket, server:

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

Konfigurasyona TLS ya QUIC divê di `alpn_protocols` de `hio_h3::ALPN_H3` rêz bike.

## Navgîn

- `H3ServerConn`：`accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`：`connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`：`peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`：`next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`：`write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`：`recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`：`status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`：`max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`：Mîhengên di çarçoveya `SETTINGS` ya aliyê din de.
- `QpackEncoder` û `QpackDecoder`：`new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` û `static_entry`：Tabloya dînamîk û ketinên statîk ên RFC.
- `HeaderField`、`RequestHead`、`ResponseHead` û `validate_field`: cureyên serlêdana deşîfkirî û kontrolkirina rêzimanê qadan.
- `response_from_field` û `trailer_from_field`: parzûnkirina beşa sernavên bersiv û beşa trailer, her beş tenê carinan qonaxeke gramerê dike, `content-length` di heman qonaxê de tê parzûnkirin.
- `Error`、`Result`、`code` û `ALPN_H3`: cureyên xeletiyê û sabîteyên protokolan.
