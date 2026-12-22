[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![ਅੰਗਰੇਜ਼ੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![ਸਧਾਰਣ ਚੀਨੀ](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

hio ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਦੋਵਾਂ ਵੱਲੋਂ ਸਾਂਝਾ ਕੀਤਾ HTTP/1.1 ਬਾਈਟ-ਸਤਹ ਫ੍ਰੇਮਿੰਗ।

ਦੋਵੇਂ ਦਿਸ਼ਾਵਾਂ ਇੱਕੋ ਲਾਈਨ-ਫਾਰਮੈਟ ਨੂੰ ਪਾਰਸ ਕਰਦੀਆਂ ਹਨ, ਇਸ ਲਈ ਸੁਰੱਖਿਆ-ਸੰਵੇਦਨਸ਼ੀਲ ਪਾਰਸਿੰਗ ਕੋਰ ਦੀ ਸਿਰਫ਼ ਇੱਕ ਕਾਪੀ ਰੱਖੀ ਗਈ ਹੈ: ਫੀਲਡ-ਲਾਈਨ ਵੰਡ, ਪ੍ਰੀ-ਰੀਡ ਵਿੰਡੋ, chunked ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਡੀਕੋਡਿੰਗ ਅਤੇ ਕਨੈਕਸ਼ਨ/ਫ੍ਰੇਮਿੰਗ ਫੀਲਡ ਫੋਲਡਿੰਗ। RFC 9110 token ਤਾਲਿਕਾ ਅਤੇ ਕੰਟਰੋਲ-ਬਾਈਟ ਸਕੈਨਿੰਗ [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) ਤੋਂ ਲਈ ਗਈ ਹੈ, ਜੋ HTTP/2 ਅਤੇ HTTP/3 ਨਾਲ ਸਾਂਝੀ ਹੈ। ਹਰੇਕ ਪ੍ਰੋਟੋਕੋਲ-ਸਤਹ ਸਿਰਫ਼ ਆਪਣੀ ਸ਼ੁਰੂਆਤੀ ਲਾਈਨ, ਦਿਸ਼ਾ-ਰਣਨੀਤੀ ਅਤੇ ਤਰੁੱਟੀ-ਮੈਪਿੰਗ ਰੱਖਦੀ ਹੈ।

## ਮੁੱਖ ਵਿਸ਼ੇਸ਼ਤਾਵਾਂ

- ਸਾਂਝੀ ਕੰਟਰੋਲ-ਬਾਈਟ ਸਕੈਨਿੰਗ ਮਸ਼ੀਨ-ਵਰਡ ਵਿੱਚ ਇੱਕੋ ਕਦਮ ਵਿੱਚ ਅੱਠ ਬਾਈਟ ਦੀ ਜਾਂਚ ਕਰਦੀ ਹੈ; token ਤਾਲਿਕਾ ਕੰਪਾਈਲ ਸਮੇਂ ਬਣਾਈ ਜਾਂਦੀ ਹੈ।
- ਫੀਲਡ ਨਾਮ ਅਤੇ ਫੀਲਡ ਮੁੱਲ ਦੋਵੇਂ ਰੀਡ ਵਿੰਡੋ ਉੱਤੇ ਬਾਈਟ-ਅੰਤਰਾਲ ਹਨ; ਫੀਲਡ ਵੰਡਣ ਨਾਲ ਕੋਈ ਕਾਪੀ ਨਹੀਂ ਹੁੰਦੀ।
- ਰੀਡ ਵਿੰਡੋ ਸਿਰਫ਼ ਖਪਤ ਕੀਤੀ ਸਥਿਤੀ ਨੂੰ ਅੱਗੇ ਵਧਾਉਂਦੀ ਹੈ, ਬਾਈਟਾਂ ਨੂੰ ਨਾਹਲਦੀ ਹੈ; ਪੂਰਾ ਹੈਡਰ ਸਿੱਧਾ ਉਸੇ ਬਲਾਕ ਦੀ ਜ਼ੀਰੋ-ਕਾਪੀ ਵਿਊ ਵਜੋਂ ਵੰਡਿਆ ਜਾਂਦਾ ਹੈ।
- ਇੱਕੋ-ਇੱਕ ਇੰਕ੍ਰੀਮੈਂਟਲ ਹੈਡਰ ਸਕੈਨਰ ਲਾਈਨ ਕਰਸਰ, CRLF ਅਤੇ ਖਾਲੀ-ਲਾਈਨ ਪਛਾਣ, ਫੀਲਡ ਗਿਣਤੀ ਅਤੇ ਦੋ ਸੀਮਾਵਾਂ ਰੱਖਦਾ ਹੈ; ਕਲਾਇੰਟ ਅਤੇ ਸਰਵਰ ਸਿਰਫ਼ ਸ਼ੁਰੂਆਤੀ ਲਾਈਨ, ਦਿਸ਼ਾ-ਰਣਨੀਤੀ ਅਤੇ ਤਰੁੱਟੀ-ਨਿਰਮਾਣ ਪ੍ਰਦਾਨ ਕਰਦੇ ਹਨ।
- `Connection`、`Content-Length` ਅਤੇ `Transfer-Encoding` ਫੀਲਡ ਫੋਲਡਿੰਗ ਇਸ crate ਵਿੱਚ ਇੱਕ ਵਾਰ ਲਾਗੂ ਕੀਤਾ ਗਿਆ ਹੈ; ਦੋਵੇਂ ਸਿਰੇ ਸਿਰਫ਼ ਦੁਹਰਾਈ ਲੰਬਾਈ ਅਤੇ ਅਣਜਾਣ coding ਲਈ ਰਣਨੀਤੀ ਚੁਣਦੇ ਹਨ।
- chunked ਡੀਕੋਡਰ ਸਿਰਫ਼ ਸਟੇਟ-ਮਸ਼ੀਨ ਸੰਭਾਲਦਾ ਹੈ; ਰੀਡ ਵਿੰਡੋ, ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਅਤੇ ਟਾਈਮਆਊਟ ਕਨੈਕਸ਼ਨ ਵੱਲੋਂ ਦਿੱਤੇ ਜਾਂਦੇ ਹਨ।
- ਇੱਕੋ ਤਰੁੱਟੀ-ਕਿਸਮ ਸਮਗਲਿੰਗ, ਪ੍ਰੋਟੋਕੋਲ, ਫੀਲਡ, ਸੀਮਾ-ਉਲੰਘਣਾ, EOF, ਟਾਈਮਆਊਟ ਅਤੇ ਟ੍ਰਾਂਸਮਿਸ਼ਨ-ਅਸਫਲਤਾ ਵਿੱਚ ਫ਼ਰਕ ਕਰਦੀ ਹੈ; ਦੋਵੇਂ ਪਾਸੇ ਆਪਣੀ-ਆਪਣੀ ਤਰੁੱਟੀ ਵਿੱਚ ਮੈਪ ਕਰਦੇ ਹਨ।
- ਸਿਰਫ਼ `hio_buf`、`hio_exec` ਅਤੇ `hio_trait` ਉੱਤੇ ਨਿਰਭਰ ਕਰਦਾ ਹੈ; ਕਿਸੇ ਖ਼ਾਸ ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਜਾਂ ਇਵੈਂਟ-ਲੂਪ ਨਾਲ ਜੁੜਿਆ ਨਹੀਂ ਹੈ।

## ਵਰਤੋਂ

ਇੱਕ ਲਾਈਨ ਦੇ ਫੀਲਡ ਵੰਡੋ:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name ਅਤੇ field.val ਇਨਪੁੱਟ ਬਾਈਟਾਂ ਨੂੰ ਬੋਰੋ ਕਰਦੇ ਹਨ।
```

ਕਿਸੇ ਵੀ `AsyncReadRent` ਟ੍ਰਾਂਸਮਿਸ਼ਨ ਉੱਤੇ ਹੈਡਰ ਪੜ੍ਹੋ, ਫਿਰ chunked ਬਾਡੀ ਪੜ੍ਹੋ:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// ਰੀਡ ਵਿੰਡੋ ਨੂੰ ਪੂਰਾ ਹੈਡਰ ਆਉਣ ਤੱਕ ਲਗਾਤਾਰ ਭਰਦਾ ਰੱਖੋ, ਫਿਰ ਹੈਡਰ ਕੱਟੋ।
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // ਬਾਈਟ ਕਾਲਰ ਨੂੰ ਸੌਂਪੋ, ਫਿਰ ਉਨ੍ਹਾਂ ਦੀ ਖਪਤ ਕਰੋ।
  body.consume(cnt);
}
```

## ਇੰਟਰਫੇਸ

- ਗ੍ਰਾਮਰ: `is_tchar`、`is_token`、`field_split`、`trim_ows`、`check_trailer`、`has_bad_ctl`、`has_bad_field_ctl`、`find_byte`、`find_lf`、`find_colon`।
- ਅੰਤਰਾਲ: `Span`、`HeaderSpan`、`HeaderView`、`Field`、`INLINE_SPAN_CNT`।
- ਫ੍ਰੇਮਿੰਗ ਫੋਲਡਿੰਗ: `Framing`、`FramingErr`、`ContentLenPolicy`।
- ਰੀਡ ਵਿੰਡੋ: `Recv`।
- ਹੈਡਰ ਸਕੈਨਿੰਗ: `HeadScan`、`HeadLine`।
- ਬਾਡੀ: `BodyMode`、`BodyReader`、`H1Cfg`、`DEFAULT_MAX_HEAD_LEN`।
- ਤਰੁੱਟੀਆਂ: `FrameErr`、`TXT_BARE_LF`, ਅਤੇ ਕਲਾਇੰਟ ਤੇ ਸਰਵਰ ਵੱਲੋਂ ਸਾਂਝਾ `text` ਟੈਕਸਟ।
