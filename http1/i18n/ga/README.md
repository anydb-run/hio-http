[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Béarla](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Sínis Shimplí](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Frámaíocht ar bharr na mbaithe do HTTP/1.1, a roinneann an cliant agus an tserbhéire hio.

Déantar an tsraith fhoirméid chéanna a anailísiú sa dá threo, agus dá bhrí sin ní choinnítear ach aon chroí amháin den anailíseoir atá íogair ó thaobh slándála de: scoilteadh línte réimsí, fuinneog réamhléithe, díchódú iompair chunked agus fillte réimsí naisc/frámaíochta. Tá táblaí token RFC 9110 agus an t-athscanadh ar bhaitheanna rialaithe bunaithe ar [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), agus roinntear iad le HTTP/2 agus HTTP/3. Coinníonn gach leibhéal prótacail a líne tosaigh, a pholasaí treo agus a mhapáil earráide amháin féin.

## Príomhthréithe

- Mheasann an t-athscanadh rialaithe comhroinnte ocht mbaithe ag an am céanna de réir fhocail mheaisín; gineadh an tábla token ag am comhdhlúthaithe.
- Is réigiúin bhaitheanna ar an bhfuinneog léitheoireachta iad ainmneacha réimsí agus luachanna réimsí araon; ní dhéantar cóipeáil agus réimsí á scoilteadh.
- Ní dhéanann an fhuinneog léitheoireachta ach an t-áit choinníilte a chur chun cinn gan na baitheanna a ghluaiseacht; scoiltear ceann iomlán go díreach ina radhairc gan chóipeáil ar an mbloch chéanna.
- Coinníonn an t-aon-scanóir méadaitheach ceann scríofa an chomhartha líne, braite CRLF agus línte folmha, comhaireamh réimsí agus dhá uasteorainn; ní soláthraíonn an cliant ná an tserbhéire ach an líne tosaigh, an polasaí treo agus an t-ardú earráide.
- Dhéantar fillte réimsí `Connection`, `Content-Length` agus `Transfer-Encoding` a chur i bhfeidhm uair amháin sa crate seo; ní roghnaíonn an dá thaobh ach polasaí fad atá ar ais agus coding anaithnid.
- Ní choinníonn an díchódóir chunked ach an meaisín-staid; soláthraíonn an nasc an fhuinneog léitheoireachta, an t-iompar agus an sármheasta ama.
- Scoiltear aon chineál amháin earráide idir smuailteacht, prótacal, réimse, sárú teorann, EOF, sármheasta ama agus teip iompair; déanann gach taobh iad a mhapáil chuig a earráidí féin.
- Ní bhraitheann sé ach ar `hio_buf`, `hio_exec` agus `hio_trait`; ní bhaineann sé le haon iompar nó timthriall imeachta ar leith.

## Úsáid

Rinneadh líne réimsí a scoilteadh:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// Glacann field.name agus field.val iasacht ar na baitheanna ionchuir.
```

Leigh ceann scríofa ar aon iompar `AsyncReadRent`, agus ansin léigh an chorp chunked:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Lean ort ag lánúin na fuinneoge léitheoireachta go dtí go mbeidh ceann iomlán inti, agus ansin scoil an ceann amach.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Tabhair na baitheanna don ghlaoiteoir, agus ansin ídí iad.
  body.consume(cnt);
}
```

## Comhéadain

- Gramadaí: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Réigiúin: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Fillte frámaíochta: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Fuinneog léitheoireachta: `Recv`.
- Scanadh ceann scríofa: `HeadScan`, `HeadLine`.
- Corp: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Earráidí: `FrameErr`, `TXT_BARE_LF`, agus an téacs `text` a roinneann an cliant agus an tserbhéire.
