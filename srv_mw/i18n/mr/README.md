[![crates.io](https://img.shields.io/crates/v/hio_srv_mw.svg)](https://crates.io/crates/hio_srv_mw) [![docs.rs](https://img.shields.io/docsrs/hio_srv_mw)](https://docs.rs/crate/hio_srv_mw) [![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![इंग्रजी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/README.md) [![सरल चिनी](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/srv_mw/i18n/zh/README.md)

# hio_srv_mw

[hio_srv](https://atomgit.com/anydb/hio-http/tree/main/srv) चे सामान्य HTTP मध्यवरी: विश्वासार्ह क्लायंट IP, CORS, अनुरोध-बॉडी आकार मर्यादा आणि अनुरोध-अवधी नोंद.

मिडलवेअर केवळ अनुरोध हेडर, कनेक्शनचा दुसरा पक्ष आणि अनुरोधाचे गुणधर्म वाचतो; तो RPC फ्रेम विभाजन, डिव्हाइस कुकी आणि पडताळणी कोड ओळखत नाही. त्यामुळे सामान्य सर्व्हर अॅप्लिकेशन आणि RPC कर्नेल एकच स्तरसंच वापरू शकतात.

## वैशिष्ट्ये

- `RealIp` क्रमाने `CF-Connecting-IP`, `X-Real-IP` आणि `X-Forwarded-For` च्या शेवटच्या मूल्यातून क्लायंटचा पत्ता विश्लेषण करतो; `ip:port` आणि `[ipv6]:port` दोन्ही समर्थित आहेत. विश्वसनीयता स्पष्टपणे सुरू केली असेल तरच प्रॉक्सी हेडर वाचले जातात; एकमूल्यीय हेडर नेमके एकदाच दिसला पाहिजे आणि त्याचे संपूर्ण मूल्य विश्लेषण केले पाहिजे. पुनरावृत्ती किंवा कॉमा असल्यास तो नाकारला जातो. वरील क्रमाने आढळणारा पहिला उपस्थित हेडरच विश्लेषणासाठी वापरला जातो; उमेदवार हेडर नसल्यास किंवा त्याचे विश्लेषण करता आले नसल्यास कनेक्शनचा दुसरा पक्ष वापरला जातो. हेडर स्वतंत्रपणे विश्लेषण करण्यासाठी `RealIp::parse_head` कॉल करा.
- `set_real_ip` विश्लेषण केलेला `IpAddr` अनुरोध गुणधर्मांमध्ये लिहितो; `real_ip_of` / `real_ip_of_attr` वाचून, शक्य असल्यास दुसऱ्या पक्षाकडे परततात. `Ip` पत्त्याला अनुरोध-मूल्य म्हणून पॅकेज करतो.
- `Cors` `Access-Control-Request-Method` असलेल्या प्रीफ्लाइट `OPTIONS` ला `204` ने प्रतिसाद देते आणि अनुमत पद्धती व अनुरोध हेडर जाहीर करते; सामान्य `OPTIONS` नेहमीप्रमाणे राउटिंगमध्ये जातात. `Cors::new` डीफॉल्टने कोणताही स्रोत अनुमत करतो आणि क्रेडेंशियल्स समाविष्ट करत नाही; त्यामुळे प्रतिसादात `*` असते आणि क्रेडेंशियल्सचे कोणतेही फील्ड नसते. क्रेडेंशियल्स `with_credential(true)` द्वारे स्पष्टपणे सुरू केल्यावर, वाइल्डकार्ड धोरण `*` ऐवजी अनुरोधाचा स्रोत प्रतिबिंबित करते. अनुरोधाच्या स्रोतावर अवलंबून असलेली धोरणे, अनुरोधात स्रोत नसला तरीही नेहमी `Vary: Origin` पाठवतात. पुनरावृत्त `Origin` नाकारला जातो: तो प्रीफ्लाइटमध्ये सहभागी होत नाही आणि प्रतिबिंबितही केला जात नाही. `CorsOrigin` कोणताही स्रोत, स्रोताचे प्रतिबिंब आणि निश्चित यादी यांना समर्थन देतो. डीफॉल्टने केवळ `content-type` अनुरोध हेडर अनुमत केले जाते; इतर हेडर `allow_header` द्वारे स्पष्टपणे जोडावे लागतात.
- `BodyLimit` मोजलेली लांबी किंवा आधीच प्राप्त झालेली अनुरोध-बॉडी मर्यादेपेक्षा जास्त असल्यास `413` ने नाकारतो.
- `TraceLog` हे `log` द्वारे `hio_srv_mw::trace` लक्ष्यावर पद्धत, पथ, अंतिम स्थिती-कोड, विश्लेषित क्लायंट पत्ता आणि अवधी प्रकाशित करते, तसेच संरचित kv मध्ये प्रतिसाद-बाइट `byte` आणि असामान्य प्रवाह-परिणाम `outcome` जोडते. न-प्रवाही बफर्ड प्रतिसादांसाठी, मध्यवरी परतताना `byte` ला `Response::body_len` मधून मूल्य मिळते; हे सर्व्हरच्या अंतर्निहित संपीडनापेक्षा आणि `CompressLayer::new` / `with_cfg` च्या लेखन-टप्प्यातील एन्कोडिंगपेक्षा आधीचे असते. कस्टम स्टॅक `CompressLayer::with_stack` वापरत असल्यास आणि बफर्ड प्रतिसादाची एन्कोड केलेली लांबी हिशेबात घ्यायची असल्यास, `CompressLayer::with_stack` ला `TraceLog` च्या आतील स्तरावर ठेवावे. साधारण प्रवाही आणि विलंबित हेडर-लेखन प्रतिसादांसाठी, नोंद प्रवाह समाप्त किंवा रद्द झाल्यानंतरच प्रकाशित होते; अवधी, स्थिती-कोड आणि `byte` हे संपीडनानंतरच्या प्रत्यक्ष नेटवर्क-लेखन बाइट्सनुसार नोंदवले जातात. नोंद-स्तर स्थिती-कोड आणि प्रवाह-परिणामानुसार स्वयंचलितपणे `Info`, `Warn` (4xx किंवा `aborted`) किंवा `Error` (5xx किंवा `io_err`) असतो; लक्ष्यावर `Error` सक्षम नसल्यास अवधी मोजली जात नाही.

## वापर

```rust
use hio::rt::current_net_core;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = hio::Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      // क्रेडेंशियल्स असलेले स्रोत आणि पडताळणी-कोड हेडर स्पष्टपणे अनुमती द्यावी लागते
      .layer(
        Cors::new()
          .with_origin(CorsOrigin::Echo)
          .with_credential(true)
          .allow_header("c"),
      )
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // नंतर नोंदणी केलेले स्तर बाह्य बाजूस असतात; RealIp प्रथम पत्ता विश्लेषित करतो, मगच TraceLog खऱ्या क्लायंट IP ची नोंद घेऊ शकतो
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
```

हे स्तर थेट `hio_srv` च्या राउटरवरही जोडता येतात.

`Ip` एक्सट्रॅक्टरद्वारे RPC कर्नेलमध्ये जोडला जातो:

```rust
use hix::{Ext, Result};

pub async fn who(ip: Ext<hio_srv_mw::Ip>) -> Result<String> {
  Ok(ip.get().to_string())
}
```

## इंटरफेस

- `RealIp`: `new`, `trusted`, `with_trusted`, `parse_head`; `Layer` कार्यान्वित करतो.
- `set_real_ip`, `real_ip_of`, `real_ip_of_attr`: प्रकार-आधारित लेखन आणि वाचन फंक्शन्स; गुणधर्म की अंतर्गत स्थिरांक आहे आणि त्यात केवळ `IpAddr` साठवता येते.
- `Ip`: `get`, तसेच सार्वजनिक पत्ता-फील्ड; `hix::Extract` अंमलबजावणी करते, व्यवसाय-फंक्शन्स `Ext<Ip>` द्वारे ते प्राप्त करतात.
- `Cors` आणि `CorsOrigin`: `new`, `with_origin`, `allow_method`, `allow_header`, `with_credential`, `with_max_age`.
- `BodyLimit`: `new`.
- `TraceLog`: `new`.
