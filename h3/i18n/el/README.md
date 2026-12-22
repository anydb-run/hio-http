# hio_h3

HTTP/3 και QPACK που υλοποιούνται με βάση τη στοιβάδα μεταφοράς [hio_quic](https://atomgit.com/anydb/hio-rpc/blob/main/quic/README.md).

Η crate υλοποιεί τα πλαίσια, τη ροή ελέγχου και τις αμφίδρομες ροές αιτήματος του RFC 9114, καθώς και τον στατικό πίνακα και τον περιορισμένο δυναμικό πίνακα που μοιράζονται όλα τα αιτήματα μέσα στην ίδια σύνδεση σύμφωνα με το QPACK του RFC 9204. Κάθε σύνδεση καταλαμβάνει μία μόνο σύνδεση QUIC· όλες οι ροές παραμένουν στον πυρήνα στον οποίο ανήκουν και η διαδρομή του αιτήματος δεν περιλαμβάνει `Arc`, κλειδώματα, αντικείμενα `dyn` ή συσκευασμένα future.

## Αξιολόγηση επιδόσεων

Σύγκριση άκρου προς άκρο μέσω του διπλής στοιβάδας διακομιστή [hio_srv](https://atomgit.com/anydb/hio-http/blob/main/srv/README.md). Εκτέλεση τοπικά· οι τιμές στην κονσόλα προέρχονται από πραγματικές μετρήσεις:

```text
cargo run --release --example proto_bench -p hio_srv --features h2,h3
```

## Βασικά χαρακτηριστικά

- Υλοποιούνται τα πλαίσια `DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY` και `MAX_PUSH_ID` του RFC 9114.
- Το πρώτο πλαίσιο της ροής ελέγχου πρέπει να είναι `SETTINGS`· απορρίπτονται επαναλαμβανόμενες κρίσιμες μονοδρομικές ροές και νέα αιτήματα απορρίπτονται σύμφωνα με τον αριθμό ροής του `GOAWAY`.
- Ο πελάτης δεν δηλώνει ποτέ το `MAX_PUSH_ID`· όταν λάβει `PUSH_PROMISE` ή μια ροή ώθησης, κλείνει τη σύνδεση με `H3_ID_ERROR`· ο διακομιστής, όταν λάβει `PUSH_PROMISE`, το απορρίπτει με `H3_FRAME_UNEXPECTED`.
- Άγνωστοι τύποι πλαισίων, τύποι πλαισίων GREASE και άγνωστες ρυθμίσεις αγνοούνται με ασφάλεια· οι αριθμοί πλαισίων που διατηρούνται από το HTTP/2 απορρίπτονται με `H3_FRAME_UNEXPECTED`.
- Στατικός πίνακας QPACK, ακέραιοι προθέματα, συμβολοσειρές Huffman που μοιράζονται μέσω του [hio_http_base](https://atomgit.com/anydb/hio-http/blob/main/http_base/README.md), μονοδρομικές ροές κωδικοποιητή και αποκωδικοποιητή, εισαγωγή δυναμικού πίνακα, αντιγραφή, κυκλική αντικατάσταση, επιβεβαίωση τμημάτων, ακύρωση ροής και αύξηση αριθμού εισαγωγών. Τα μακριά ονόματα πεδίων και οι τιμές πεδίων που δεν χρησιμοποιούν Huffman αναφέρονται απευθείας στον буфер του πλαισίου HEADERS, χωρίς περαιτέρω αντιγραφή ανά πεδίο.
- Όταν ο απαιτούμενος αριθμός εισαγωγών για ένα τμήμα πεδίου δεν έχει ακόμη επιτευχθεί, αναμένεται η ροή κωδικοποιητή του απομακρυσμένου άκρου· μόλις φτάσει η καταχώριση, αποκωδικοποιείται αμέσως και υπόκειται στο ήδη δηλωμένο όριο μπλοκαρισμένων ροών.
- Ο κωδικοποιητής προωθεί την καταμέτρηση εισαγωγών που έχουν ληφθεί κατά την επιβεβαίωση τμημάτων και, αφού εξαντληθεί το παράθυρο καταχωρίσεων δυναμικού πίνακα που προστίθεται σε αυτή την καταμέτρηση, δεν εισάγει πλέον καταχωρίσεις στον δυναμικό πίνακα. Το Required Insert Count δεν θα διαβαστεί από το αντίθετο άκρο ως τιμή περιτυλίγματος.
- Οι τύποι σύνδεσης διακομιστή και πελάτη παρέχουν κεφαλίδες αιτήματος, ροή σώματος αιτήματος, trailer, ροή απόκρισης και `GOAWAY`.
- Ο διακομιστής αναλύει χωριστά τις κεφαλίδες κάθε ροής αιτήματος, ώστε οι αργές κεφαλίδες να μην μπλοκάρουν τις ροές που γίνονται δεκτές αργότερα.
- Όταν απορρίπτεται ένα σώμα αιτήματος ή απόκρισης που δεν έχει αναγνωστεί πλήρως, αποστέλλεται `STOP_SENDING` στο απομακρυσμένο άκρο, απελευθερώνοντας τη ροή και το όριο ελέγχου ροής της σύνδεσης.
- Το `read_timeout` περιορίζει μόνο το χειρισμό μονοδρομικών ροών και κάθε ανάγνωση μιας ροής αιτήματος ή απόκρισης· οι ήδη εδραιωμένες ροές ελέγχου και οι ροές QPACK μπορούν να παραμένουν αδρανείς για μεγάλο χρονικό διάστημα, επομένως δεν αποτελεί χρόνο λήξης αδράνειας της σύνδεσης.
- Το `head_timeout` περιορίζει τη συνολική διάρκεια από την έναρξη ανάγνωσης μιας πλήρους κεφαλίδας (συμπεριλαμβανομένης της αναμονής για το πρώτο byte) έως την ολοκλήρωση της αποκωδικοποίησης των πεδίων, συμπεριλαμβανομένης της αναμονής λόγω μπλοκαρίσματος QPACK· οι αργές ή μπλοκαρισμένες κεφαλίδες δεν καταλαμβάνουν μακροχρόνια την εργασία επεξεργασίας κεφαλίδων· η ανάγνωση του body εξακολουθεί να υπόκειται μόνο στο `read_timeout`.
- Κατά τη συγγραφή απόκρισης, ενώ αναμένεται το επόμενο τμήμα, παρακολουθείται παράλληλα το `STOP_SENDING` του απομακρυσμένου άκρου· όταν ακυρώνεται η ροή, ο παραγωγός αφυπνίζεται αμέσως και εξέρχεται.
- Οι κεφαλίδες αιτήματος επαληθεύονται σύμφωνα με το RFC 9114: τα ονόματα κεφαλίδων πρέπει να είναι πεζά, οι τιμές πεδίων δεν πρέπει να αρχίζουν ή να τελειώνουν με SP ή HTAB, οι ψευδοκεφαλίδες πρέπει να προηγούνται των κανονικών πεδίων, δεν επιτρέπεται η επανάληψη ψευδοκεφαλίδων, απαγορεύονται τα πεδία hop-by-hop και ελέγχεται το `content-length`.

## Χρήση

Ένα πλήρες λειτουργικό παράδειγμα βρίσκεται στο `examples/echo.rs`: εκκινεί ένα σημείο QUIC με πιστοποιητικό υπογεγραμμένο από τον ίδιο, επεξεργάζεται ένα αίτημα και εκτυπώνει την απόκριση.

Ο διακομιστής, μετά την ολοκλήρωση του χειρισμού QUIC:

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

Ο πελάτης:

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

Η διαμόρφωση TLS του QUIC πρέπει να περιλαμβάνει το `hio_h3::ALPN_H3` στο `alpn_protocols`.

## Διασυνδέσεις

- `H3ServerConn`: `accept`, `accept_request`, `take_request`, `goaway`, `goaway_with`, `accepted_max`, `stop`, `finish`, `close`, `peer_setting`, `peer_addr`, `fail`.
- `H3ClientConn`: `connect`, `request`, `open_request`, `goaway_id`, `peer_setting`, `conn`.
- `H3Request`: `peer`, `head`, `body`, `send`, `into_part`.
- `RequestBody`: `next_chunk`, `read_all`, `trailer_li`, `content_length`.
- `ResponseWriter`: `write_head`, `write_data`, `write_chunk`, `finish`, `reset`, `stopped`, `fail`.
- `H3ResponseReader`: `recv_head`, `next_chunk`, `read_all`, `cancel`, `trailer_li`.
- `H3Response`: `status`, `header_li`, `body`, `trailer_li`.
- `H3ConnCfg`: `max_head_len`, `max_header_cnt`, `max_body_len`, `read_timeout`, `head_timeout`, `qpack_max_table_capacity`, `qpack_blocked_stream`.
- `H3Setting`: οι ρυθμίσεις από το πλαίσιο `SETTINGS` του απομακρυσμένου άκρου.
- `QpackEncoder` και `QpackDecoder`: `new`, `encode`, `decode`, `feed_encoder`, `feed_decoder`, `take_pending`.
- `DynTable`, `STATIC_TABLE` και `static_entry`: ο δυναμικός πίνακας και οι στατικές καταχωρίσεις του RFC.
- `HeaderField`, `RequestHead`, `ResponseHead` και `validate_field`: τύποι κεφαλίδων μετά την αποκωδικοποίηση και έλεγχος σύνταξης πεδίων.
- `response_from_field` και `trailer_from_field`: ανάλυση του τμήματος κεφαλίδας απόκρισης και του τμήματος trailer· κάθε πεδίο υποβάλλεται σε μία μόνο γραμματική σάρωση, ενώ το `content-length` αναλύεται κατά την ίδια σάρωση.
- `Error`, `Result`, `code` και `ALPN_H3`: τύποι σφαλμάτων και σταθερές πρωτοκόλλου.
