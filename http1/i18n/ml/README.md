[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![മലയാളം](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ക്ലയന്റും സർവറും പങ്കിടുന്ന HTTP/1.1 ബൈറ്റ് ലെയറിന്റെ ഫ്രെയിം വിഭജനം.

രണ്ട് ദിശകളും ഒരേ ലൈൻ ഫോർമാറ്റ് പാർസ് ചെയ്യുന്നതിനാൽ, സുരക്ഷാപരമായി സെൻസിറ്റീവായ പാർസിങ് കോർ ഒരു പകർപ്പ് മാത്രം സൂക്ഷിക്കുന്നു: ഫീൽഡ് ലൈൻ വിഭജനം, പ്രീറീഡ് വിൻഡോ, chunked ട്രാൻസ്ഫർ ഡീകോഡിംഗ്, കണക്ഷൻ/ഫ്രെയിം ഫീൽഡ് ഫോൾഡിംഗ് എന്നിവ. RFC 9110 token പട്ടികയും കൺട്രോൾ ബൈറ്റ് സ്കാനിംഗും [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md)-ൽ നിന്നാണ്; HTTP/2, HTTP/3 എന്നിവയുമായി ഇവ പങ്കിടുന്നു. ഓരോ പ്രോട്ടോകോൾ ലെയറും സ്വന്തം സ്റ്റാർട്ട് ലൈൻ, ദിശാ നയം, എറർ മാപ്പിംഗ് എന്നിവ മാത്രം സൂക്ഷിക്കുന്നു.

## പ്രധാന സവിശേഷതകൾ

- പങ്കിടുന്ന കൺട്രോൾ ബൈറ്റ് സ്കാനിംഗ് മെഷീൻ വോർഡ് അടിസ്ഥാനത്തിൽ ഒരേസമയം എട്ട് ബൈറ്റുകൾ പരിശോധിക്കുന്നു; token പട്ടിക കമ്പൈൽ സമയത്ത് സൃഷ്ടിക്കുന്നു.
- ഫീൽഡ് പേരുകളും ഫീൽഡ് മൂല്യങ്ങളും റീഡ് വിൻഡോവിലെ ബൈറ്റ് ഇടവേളകളാണ്; ഫീൽഡുകൾ വിഭജിക്കുമ്പോൾ ഉള്ളടക്കം കോപ്പി ചെയ്യുന്നില്ല.
- റീഡ് വിൻഡോ ഉപയോഗിച്ച സ്ഥാനം മാത്രം മുന്നോട്ട് നീക്കുന്നു, ബൈറ്റുകൾ മറ്റിടത്തേക്ക് നീക്കില്ല; പൂർണ്ണ ഹെഡർ അതേ ബ്ലോക്കിലെ സീറോ-കോപ്പി വ്യൂകളായി നേരിട്ട് വിഭജിക്കുന്നു.
- ഏക ഇൻക്രിമെന്റൽ ഹെഡർ സ്കാനർ ലൈൻ കർസർ, CRLF-യും ഒഴിഞ്ഞ ലൈനും തിരിച്ചറിയൽ, ഫീൽഡ് എണ്ണം, രണ്ട് പരമാവധി പരിധികൾ എന്നിവ സൂക്ഷിക്കുന്നു; ക്ലയന്റും സർവറും സ്വന്തം സ്റ്റാർട്ട് ലൈൻ, ദിശാ നയം, എറർ നിർമ്മാണം എന്നിവ മാത്രം നൽകുന്നു.
- `Connection`, `Content-Length`, `Transfer-Encoding` എന്നീ ഫീൽഡുകളുടെ ഫോൾഡിംഗ് ഈ crate-ൽ ഒരിക്കൽ മാത്രം നടപ്പിലാക്കുന്നു; രണ്ട് വശങ്ങളും ആവർത്തിത നീളത്തിനും അജ്ഞാത coding-നുമുള്ള നയങ്ങൾ മാത്രം തിരഞ്ഞെടുക്കുന്നു.
- chunked ഡീകോഡർ സ്റ്റേറ്റ് മെഷീൻ മാത്രം സൂക്ഷിക്കുന്നു; റീഡ് വിൻഡോ, ട്രാൻസ്ഫർ, ടൈംഔട്ട് എന്നിവ കണക്ഷൻ നൽകുന്നു.
- ഒരേ എറർ തരം തന്നെ സ്മഗ്ലിംഗ്, പ്രോട്ടോകോൾ, ഫീൽഡ്, പരിധി ലംഘനം, EOF, ടൈംഔട്ട്, ട്രാൻസ്ഫർ പരാജയം എന്നിവ വേർതിരിക്കുന്നു; രണ്ട് വശങ്ങളും അവയെ സ്വന്തം എററുകളിലേക്ക് മാപ്പ് ചെയ്യുന്നു.
- `hio_buf`, `hio_exec`, `hio_trait` എന്നിവ മാത്രം ആശ്രയിക്കുന്നു; നിർദിഷ്ട ട്രാൻസ്ഫറോ ഇവന്റ് ലൂപ്പോ ബന്ധിപ്പിക്കുന്നില്ല.

## ഉപയോഗം

ഒരു ലൈനിലെ ഫീൽഡുകൾ വിഭജിക്കുക:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name-ഉം field.val-ഉം ഇൻപുട്ട് ബൈറ്റുകൾ ബോറോ ചെയ്യുന്നു.
```

ഏതെങ്കിലും `AsyncReadRent` ട്രാൻസ്ഫറിൽ ഹെഡർ വായിച്ച്, തുടർന്ന് chunked ബോഡി വായിക്കുക:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// പൂർണ്ണ ഹെഡർ ഉൾപ്പെടുന്നതുവരെ റീഡ് വിൻഡോ തുടർച്ചയായി നിറയ്ക്കുക, തുടർന്ന് ഹെഡർ വിഭജിച്ചെടുക്കുക.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ബൈറ്റുകൾ കോൾ ചെയ്യുന്നവർക്ക് നൽകി, തുടർന്ന് ഉപയോഗിക്കുക.
  body.consume(cnt);
}
```

## ഇന്റർഫേസുകൾ

- ഗ്രാമർ: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- ഇടവേളകൾ: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- ഫ്രെയിം ഫോൾഡിംഗ്: `Framing`, `FramingErr`, `ContentLenPolicy`.
- റീഡ് വിൻഡോ: `Recv`.
- ഹെഡർ സ്കാനിംഗ്: `HeadScan`, `HeadLine`.
- ബോഡി: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- എററുകൾ: `FrameErr`, `TXT_BARE_LF`, കൂടാതെ ക്ലയന്റും സർവറും പങ്കിടുന്ന `text` ടെക്സ്റ്റുകൾ.
