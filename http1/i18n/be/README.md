[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![English](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/README.md) [![Беларуская](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/http1/i18n/zh/README.md)

# hio_http1

Агульнае для кліента і сервера hio расшчапленне байтавага слоя HTTP/1.1 на кадры.

Абодва напрамкі разбіраюць адзін і той жа лінейны фармат, таму ў ядры разбору, ваччынага на бяспеку, захоўваецца толькі адна копія: расшчапленне радкоў паляў, акно папярэдняга чытання, дэкадаванне chunked-перадачы і згортванне паляў сувязі/кадравання. Табліца токенаў RFC 9110 і сканаванне кіравальных байтаў узятыя з [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md) і агульныя для HTTP/2 і HTTP/3. Кожны пратакальны слой захоўвае толькі ўласны зыходны радок, стратэгію напрамку і адлюстраванне памылак.

## Асноўныя асаблівасці

- Агульнае сканаванне кіравальных байтаў за адзін раз апрацоўвае восем байтаў у машынным слове; табліца токенаў генеруецца на этапе кампіляцыі.
- Назвы і значэнні паляў — інтэрвалы байтаў на акне чытання; расшчапленне паляў не капіруе змест.
- Акно чытання толькі сунімае пазіцыю ўжо спажытага, не пераносячы байты; поўны загаловак расшчапляецца непасрэдна ў zero-copy-від у той жа блок.
- Адзіны інкрементны сканер загалоўка захоўвае курсор радка, прыкметнікі CRLF і пустога радка, лічыльнік паляў і два ліміты; кліент і сервер задаюць толькі зыходны радок, стратэгію напрамку і канструктар памылак.
- Згортванне паляў `Connection`, `Content-Length` і `Transfer-Encoding` рэалізавана адзін раз у гэтым crate; абодва бакі выбіраюць толькі стратэгію для паўторнай даўжыні і невядомага кодзіравання.
- Дэкадар chunked захоўвае толькі стан машыны; акно чытання, перадачу і таймаўты забяспечвае сувязь.
- Адзіны тып памылкі адрознівае кантрабанду, памылкі пратакола, паляў, перавышэнне лімітаў, EOF, таймаўт і збой перадачы; кожны бок адлюстроўвае іх у свае памылкі.
- Залежыць толькі ад `hio_buf`, `hio_exec` і `hio_trait`, без прывязкі да канкрэтнай перадачы або цыкла падзей.

## Выкарыстанне

Расшчапіць радок паляў:

```rust
use hio_http1::field_split;

let field = field_split(b"Content-Type: text/plain")?;
// field.name і field.val запазычаюць байты з уваходу.
```

Чытанне загаловакаў на любым канале перадачы `AsyncReadRent`, а затым — чытанне фрагментаванага асноўнага зместа:

```rust
use hio_http1::{BodyMode, BodyReader, H1Cfg};

let mut body = BodyReader::new(H1Cfg::new());
// Пастаянна запаўняць акно чытання, пакуль яно не будзе змяшчаць поўныя загаловакі, а затым вылучыць загаловакі.
let head = body.recv_mut().take_head(head_len);

body.start(BodyMode::Chunked);
while let Some(data) = body.read_body_chunk(&mut io).await? {
  let cnt = data.len();
  // Перадаць байты выклікальнику, а затым спажыць іх.
  body.consume(cnt);
}
```

## Інтерфейс

- Сінтаксіс: `is_tchar`, `is_token`, `field_split`, `trim_ows`, `check_trailer`, `has_bad_ctl`, `has_bad_field_ctl`, `find_byte`, `find_lf`, `find_colon`.
- Дыяпазоны: `Span`, `HeaderSpan`, `HeaderView`, `Field`, `INLINE_SPAN_CNT`.
- Сцісканне па кадрах: `Framing`, `FramingErr`, `ContentLenPolicy`.
- Акно чытання: `Recv`.
- Сканаванне загаловакаў: `HeadScan`, `HeadLine`.
- Асноўнае зместа: `BodyMode`, `BodyReader`, `H1Cfg`, `DEFAULT_MAX_HEAD_LEN`.
- Памылкі: `FrameErr`, `TXT_BARE_LF`, а таксама агульныя для кліента і сервера тэкставыя паведамленні `text`.
