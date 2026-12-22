[![license](https://img.shields.io/badge/license-MulanPSL--2.0-blue.svg)](https://license.coscl.org.cn/MulanPSL2)

[![Αγγλικά](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/en.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/README.md) [![Κινεζικά (απλουστευμένα)](https://fastly.jsdelivr.net/npm/@i18n.site/svg@2.2.2/zh.svg)](https://atomgit.com/anydb/hio-http/blob/main/compress/i18n/zh/README.md)

# hio_compress

Σύμβαση κωδικοποίησης περιεχομένου HTTP κοινή για τον πελάτη και τον διακομιστή του hio.

Αυτό το πακέτο αναλαμβάνει μόνο τρία κομμάτια που απαιτούνται από κάθε σημείο τέλους HTTP αλλά δεν θα έπρεπε να περιλαμβάνονται σε ένα πακέτο καθαρού πρωτοκόλλου γραμμής: τα διακριτικά (token) κωδικοποίησης του RFC 9110, τον διαπραγματευτή `Accept-Encoding` και το Trait κωδικοποίησης/αποκωδικοποίησης χωρίς `dyn` μαζί με τις υλοποιήσεις Zstandard, Brotli και gzip. Βρίσκεται πάνω από το πακέτο καθαρής γραμματικής και κάτω από τα `hio_srv` και `hio_req`, οπότε μια τομή που αναλύει μόνο πεδία δεν αναγκάζεται να εισάγει κωδικοποίηση/αποκωδικοποίηση πλαισίων ή ρυθμιστικό περιβάλλοντος.

## Βασικά χαρακτηριστικά

- Το `Encoding` αντιπροσωπεύει τα `identity`, `zstd`, `br`, `gzip` και οποιοδήποτε `Custom(&'static str)` token. Η ισότητα των προσαρμοσμένων token συγκρίνεται με αδιαφορία για πεζά-κεφαλαία σύμφωνα με τους κανόνες HTTP, αλλά δεν θεωρείται ίση με τις ενσωματωμένες παραλλαγές.
- Η `parse_content_encoding_buf` αναλύει σε μία διέλευση τη λίστα `Content-Encoding` σε έναν buffer που παρέχει ο καλών (αρκετά στο στοίβα, μηδενική κατανομή), απορρίπτοντας μη-token, άγνωστες κωδικοποιήσεις και επίπεδα που υπερβαίνουν την υπόλοιπη χωρητικότητα· η `parse_content_encoding_li` είναι το ίδιο σημείο εισόδου, προσθέτοντας σε `Vec`.
- Η `negotiate_accept_encoding` υλοποιεί το RFC 9110 §12.5.3, με όλη την κατάσταση στο στοίβα. Οι ακριβείς κωδικοποιήσεις καλύπτουν το `*`, το `q=0` απορρίπτεται ρητά, τα παράνομα `q` παραλείπουν το στοιχείο, και για ίδια βαρύτητα νικάει σύμφωνα με τη σειρά του `pref_li` του διακομιστή· το `*` αποκτά μόνο δικαίωμα συμμετοχής και το αποτέλεσμα είναι πάντα στοιχείο της λίστας προτιμήσεων.
- Τα `Codec`, `OneShotEncoder`, `StreamEncoder` και `StreamDecoder` κατανέμονται όλα στατικά. Το `CodecChain` συνδυάζει οποιονδήποτε αριθμό επιπέδων με το `NoCodec` ως τερματική μονάδα, χωρίς `Box<dyn ...>`.
- Το `DecodeLimit` περιορίζει το κυλιόμενο παράθυρο, τη σωρευτική έξοδο και τον αριθμό ενσωματωμένων επιπέδων πριν τα μη έμπιστα bytes εισέλθουν στον κωδικοποιητή/αποκωδικοποιητή.
- Το Zstandard χρησιμοποιεί το `mzstd`, με ρητή εγγραφή `window_log <= 23` (το όριο 8 MiB του RFC 9659, που επιβάλλεται από Chrome 123+ και Firefox 126+), και χρησιμοποιεί `ZSTD_e_flush` για συγχρονισμένο flushing.
- Το Brotli χρησιμοποιεί το `brotli`, με εύρος ποιότητας `0..=11` και `lgwin <= 22`· το gzip και το zlib του RFC 1950 (`deflate`) μοιράζονται το καθαρά Rust backend `zlib-rs` του `flate2`, γράφοντας απευθείας στην χωρητικότητα του στόχου ώστε να αποφεύγονται περιττές αντιγραφές, όπου το gzip υποστηρίζει πολλαπλά μέλη και όλα μοιράζονται τον ίδιο προϋπολογισμό εξόδου.
- Το `default-features = false` δεν συνδέει κανένα backend συμπίεσης. Τα `zstd` και `br` μπορούν να κατασκευαστούν χωρίς `std`· τα `gzip` και `deflate` επιβαλλούν `std`, αφού το `flate2` δεν έχει λειτουργία `no_std`.

## Χρήση

```rust
use hio_compress::{
  BuiltinCodec, Codec, DecodeLimit, DEFAULT_PREF_LI, Encoding, OneShotEncoder,
  StreamDecoder, negotiate_accept_encoding,
};

let chosen = negotiate_accept_encoding(&[b"gzip, br, zstd"], DEFAULT_PREF_LI)
  .unwrap_or(Encoding::Identity);
assert_eq!(chosen, Encoding::Zstd);

let codec = BuiltinCodec::for_encoding(chosen).unwrap();
let mut enc = codec.one_shot().unwrap();
let mut coded = Vec::new();
enc.compress_into(b"hello", &mut coded).unwrap();

let mut dec = codec.decoder(DecodeLimit::new()).unwrap();
let mut plain = Vec::new();
dec.push(&coded, &mut plain).unwrap();
dec.finish(&mut plain).unwrap();
assert_eq!(plain, b"hello");
```

## Διεπαφές

- Token κωδικοποίησης: `Encoding` (`as_token`, `from_token`, `is_compress`, `priority`), `is_token`, `is_tchar`, `trim_ows`, `parse_content_encoding_buf`, `parse_content_encoding_field_li` (ενώνει διαδοχικά κάθε επαναλαμβανόμενη τιμή πεδίου στον ίδιο buffer).
- Διαπραγμάτευση: `negotiate_accept_encoding`, `negotiate_accept_encoding_owned`, `NEGOTIATE_MAX_PREF`.
- Trait κωδικοποίησης/αποκωδικοποίησης: `Codec`, `OneShotEncoder`, `StreamEncoder`, `StreamDecoder`, `DecodeStep`.
- Στατικός συνδυασμός: `CodecStack`, `CodecChain`, `NoCodec`, `ChainEncoder`, `ChainDecoder`, `PassEncoder`, `PassDecoder`.
- Περιορισμοί: `DecodeLimit`, `DEFAULT_MAX_WINDOW_BYTE`, `DEFAULT_MAX_OUTPUT_BYTE`, `DEFAULT_MAX_LAYER_CNT`.
- Ενσωματωμένοι αλγόριθμοι (ανάλογα με τα χαρακτηριστικά): `BuiltinCodec`, `BuiltinOneShot`, `BuiltinStream`, `BuiltinDecoder`, `DEFAULT_PREF_LI`, `zstd::{ZstdCfg, ZstdCodec, HTTP_ZSTD_MAX_WINDOW_LOG}`, `br::{BrCfg, BrCodec}`, `gzip::{GzipCfg, GzipCodec, GzipOneShot, GzipStream, GzipDecoder}`, `deflate::{DeflateCfg, DeflateCodec, DeflateOneShot, DeflateStream, DeflateDecoder}` (απαιτείται το χαρακτηριστικό `deflate`, δεν προστίθενται στην προεπιλεγμένη λίστα διαπραγμάτευσης).
- Σφάλματα: `CompressError`.
