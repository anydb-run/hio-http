# hio_http_base

Κοινή για τα HTTP/1.1, HTTP/2 και HTTP/3 γραμματική σε επίπεδο byte.

Τα τρία πρωτόκολλα μοιράζονται τα ονόματα πεδίων, τα byte ελέγχου, καθώς και τον πίνακα και τον σαρωτή κωδικοποίησης Huffman· όλα βρίσκονται συγκεντρωμένα εδώ, ώστε κάθε επίπεδο πρωτοκόλλου να μην χρειάζεται να υλοποιεί τη δική του έκδοση και να αποκλίνει σταδιακά.

Η διαφορά μεταξύ των πρωτοκόλλων εντοπίζεται στα κενά (OWS) στην αρχή και στο τέλος των τιμών πεδίων: τα HTTP/2 και HTTP/3 τα απορρίπτουν σύμφωνα με το RFC 9113 §8.2.1 και το RFC 9114 §4.1.2, ενώ οι γραμμές πεδίων του HTTP/1.1 τα επιτρέπουν και τα περικόπτουν.

## Βασικά χαρακτηριστικά

- Ο πίνακας token του RFC 9110 δημιουργείται κατά τη μεταγλώττιση, ενώ ο σαρωτής byte ελέγχου επιλέγει σε χρόνο εκτέλεσης το ευρύτερο διαθέσιμο επίπεδο SIMD· ο έλεγχος UTF-8 των τιμών πεδίων ενσωματώνεται στην ίδια διέλευση.
- Υπάρχει μόνο ένας πίνακας Huffman, ένας κωδικοποιητής και ένας αποκωδικοποιητής με ανώτατο όριο από το Παράρτημα B του RFC 7541.
- Οι ακέραιοι προθέματος του RFC 7541 §5.1 και του RFC 9204 §4.1 χρησιμοποιούν κοινή υλοποίηση κωδικοποίησης και αποκωδικοποίησης.
- Ο έλεγχος πεδίων και ο σαρωτής ψευδοκεφαλίδων του HTTP/2 εξυπηρετούν ταυτόχρονα τόσο τον πελάτη όσο και τον διακομιστή.
- Η κωδικοποίηση και αποκωδικοποίηση base64url χωρίς πλήρωση, καθώς και τα λεξιλόγια `Method` και `StatusCode`, παρέχονται επίσης ενιαία από αυτό το crate.
- Εξαρτάται αποκλειστικά από το `hio_buf` και δεν εισάγει κανέναν στοίβα πρωτοκόλλων ούτε βρόχο συμβάντων.
- Η γραμματική για τις τιμές Cookie, το ανώτατο όριο διάρκειας ζωής και τα μηνύματα σφάλματος παρέχονται ενιαία από αυτό το crate, ώστε να μπορούν να επαναχρησιμοποιηθούν από τον πυρήνα RPC και το επίπεδο cookie της συσκευής.

## Χρήση

```rust
use hio_http_base::grammar::{h2_field_err, parse_decimal_u64, trim_ows};
use hio_http_base::huffman::{huffman_decode, huffman_encode};

let len = parse_decimal_u64(b"123");
assert_eq!(len, Some(123));
assert!(h2_field_err(b"content-type", b"text/plain").is_none());
assert_eq!(trim_ows(b" x "), b"x");

let coded = huffman_encode(b"www.example.com");
let plain = huffman_decode(&coded, 64)?;
assert_eq!(plain.as_slice(), b"www.example.com");
```

## Διασυνδέσεις

- Γραμματική: `is_tchar`, `is_token`, `has_bad_ctl`, `has_bad_field_ctl`, `validate_field_value`, `FieldValErr`, `trim_ows`, `is_hop_field`, `H2FieldErr`, `h2_field_err`, `h2_field_str_err`, `h2_response_name_ok`, `h2_response_field_ok`, `h2_trailer_field_ok`, `is_host_byte`, `valid_authority`, `valid_path`, `parse_decimal_u64`, `scheme_prefix_len`, `DEFAULT_MAX_FIELD_CNT`, `is_forbidden_trailer`, `te_trailers`, `h2_request_field_ok`, `parse_status_code`.
- Huffman: `huffman_len`, `huffman_encode`, `huffman_encode_into`, `huffman_decode`, `HuffmanError`.
- Ακέραιοι προθέματος: `ByteSink`, `encode`, `decode`, `PrefixIntErr`.
- Base64url (`b64`): `encoded_len`, `encode`, `decode`, `decode_exact`.
- Λεξιλόγια (`vocab`): `Method` (`from_bytes`, `as_str`, `is_head`, `is_idempotent`), `StatusCode` (`from_u16`, `as_u16`, `is_success`, `is_bodyless`, `reason`).
- Ψευδοκεφαλίδες: `Pseudo`, `FieldErr`, `scan_pseudo`, `PseudoReqErr`, `validate_request_pseudo`.
- Cookie (`cookie`): `MAX_AGE_SEC`, `ERR_NAME`, `ERR_VALUE`, `value_ok`.
