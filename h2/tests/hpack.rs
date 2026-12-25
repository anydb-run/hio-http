//! HPACK static/dynamic table invariants and encoder-decoder round trips.

use hio_h2::hpack::{
  ENTRY_OVERHEAD, HpackDecoder, HpackEncoder, HpackField, MAX_DYNAMIC_TABLE_SIZE,
};

/// RFC 7541 Appendix A static table entries (1-based indices 1..=61).
const RFC_STATIC_TABLE: [(&str, &str); 61] = [
  (":authority", ""),
  (":method", "GET"),
  (":method", "POST"),
  (":path", "/"),
  (":path", "/index.html"),
  (":scheme", "http"),
  (":scheme", "https"),
  (":status", "200"),
  (":status", "204"),
  (":status", "206"),
  (":status", "304"),
  (":status", "400"),
  (":status", "404"),
  (":status", "500"),
  ("accept-charset", ""),
  ("accept-encoding", "gzip, deflate"),
  ("accept-language", ""),
  ("accept-ranges", ""),
  ("accept", ""),
  ("access-control-allow-origin", ""),
  ("age", ""),
  ("allow", ""),
  ("authorization", ""),
  ("cache-control", ""),
  ("content-disposition", ""),
  ("content-encoding", ""),
  ("content-language", ""),
  ("content-length", ""),
  ("content-location", ""),
  ("content-range", ""),
  ("content-type", ""),
  ("cookie", ""),
  ("date", ""),
  ("etag", ""),
  ("expect", ""),
  ("expires", ""),
  ("from", ""),
  ("host", ""),
  ("if-match", ""),
  ("if-modified-since", ""),
  ("if-none-match", ""),
  ("if-range", ""),
  ("if-unmodified-since", ""),
  ("last-modified", ""),
  ("link", ""),
  ("location", ""),
  ("max-forwards", ""),
  ("proxy-authenticate", ""),
  ("proxy-authorization", ""),
  ("range", ""),
  ("referer", ""),
  ("refresh", ""),
  ("retry-after", ""),
  ("server", ""),
  ("set-cookie", ""),
  ("strict-transport-security", ""),
  ("transfer-encoding", ""),
  ("user-agent", ""),
  ("vary", ""),
  ("via", ""),
  ("www-authenticate", ""),
];

/// One decoded field rendered for a readable assertion.
fn field_text(field: &HpackField) -> (String, String) {
  (
    String::from_utf8(field.name.as_slice().to_vec()).expect("utf8 name"),
    String::from_utf8(field.val.as_slice().to_vec()).expect("utf8 value"),
  )
}

#[test]
fn each_static_pair_round_trips_as_one_indexed_octet() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  for (idx, &(name, val)) in RFC_STATIC_TABLE.iter().enumerate() {
    let block = enc.encode_header_buf(name, val);
    assert_eq!(
      block.as_slice(),
      &[0x80 | (idx + 1) as u8],
      "pair {name}: {val}"
    );
    let out = dec.decode(block.as_slice(), 4096, 64).unwrap();
    assert!(!out.oversize);
    assert_eq!(out.field_li.len(), 1);
    assert_eq!(
      field_text(&out.field_li[0]),
      (name.to_owned(), val.to_owned())
    );
  }

  // Name-only static match resolves to the first index for that name (`:method` -> 2,
  // `content-type` -> 31).
  let custom_method = enc.encode_header_buf(":method", "PATCH");
  assert_eq!(custom_method.as_slice()[0], 0x42);
  let ct = enc.encode_header_buf("content-type", "text/plain");
  assert_eq!(ct.as_slice()[0], 0x5f);
  let ct_dec = dec.decode(ct.as_slice(), 4096, 64).unwrap();
  assert_eq!(
    field_text(&ct_dec.field_li[0]),
    ("content-type".to_owned(), "text/plain".to_owned())
  );
}

#[test]
fn dynamic_table_holds_exactly_the_ring_capacity() {
  let mut dec = HpackDecoder::new();
  // An empty pair costs exactly ENTRY_OVERHEAD (32) bytes, so the ring
  // holds MAX_DYNAMIC_TABLE_SIZE / ENTRY_OVERHEAD = 128 entries.
  let cap = MAX_DYNAMIC_TABLE_SIZE / ENTRY_OVERHEAD;
  let empty_lit = [0x40_u8, 0x00, 0x00];
  let mut batch = Vec::with_capacity(empty_lit.len() * cap);
  for _ in 0..cap {
    batch.extend_from_slice(&empty_lit);
  }
  let out = dec.decode(&batch, 16 * 1024, 256).unwrap();
  assert_eq!(out.field_li.len(), cap);
  assert_eq!(dec.dynamic_entry_cnt(), cap);

  // Inserting one more evicts the oldest entry and keeps count at capacity.
  dec.decode(&empty_lit, 4096, 16).unwrap();
  assert_eq!(dec.dynamic_entry_cnt(), cap);

  // Dynamic table size update to 64 bytes (`0x3f, 0x21`): two 34-byte entries
  // (`a:b`, `c:d`) cannot both fit, so `a:b` is evicted and index 62 holds `c:d`.
  let resize_and_insert = [
    0x3f, 0x21, // max size = 64
    0x40, 0x01, b'a', 0x01, b'b', // insert a:b (34B)
    0x40, 0x01, b'c', 0x01, b'd', // insert c:d (34B, evicts a:b)
  ];
  dec.decode(&resize_and_insert, 4096, 16).unwrap();
  assert_eq!(dec.dynamic_entry_cnt(), 1);
  let dyn_ref = dec.decode(&[0x80 | 62], 4096, 16).unwrap();
  assert_eq!(dyn_ref.field_li.len(), 1);
  assert_eq!(
    field_text(&dyn_ref.field_li[0]),
    ("c".to_owned(), "d".to_owned())
  );

  // Resizing to zero clears the dynamic table completely.
  dec.decode(&[0x20], 4096, 16).unwrap();
  assert_eq!(dec.dynamic_entry_cnt(), 0);
}

#[test]
fn oversized_block_keeps_the_dynamic_table_in_step() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  let block = enc.encode_header_buf("x-custom", "value");
  let out = dec.decode(block.as_slice(), 1, 16).unwrap();
  assert!(out.oversize);
  assert!(out.field_li.is_empty());
  assert_eq!(dec.dynamic_entry_cnt(), 1);

  let block = enc.encode_header_buf("x-custom", "value");
  let out = dec.decode(block.as_slice(), 4096, 16).unwrap();
  assert!(!out.oversize);
  assert_eq!(out.field_li.len(), 1);
  assert_eq!(
    field_text(&out.field_li[0]),
    ("x-custom".to_owned(), "value".to_owned())
  );
}

/// Long pair whose copy out of the dynamic table would allocate.
const DRAIN_NAME: &str = "x-drain-dynamic-header-name";
/// Value of [`DRAIN_NAME`], also longer than the inline buffer.
const DRAIN_VAL: &str = "v-drain-dynamic-header-value-0123456789";
/// One-based index of the first dynamic entry (61 static entries + 1).
const FIRST_DYN_IDX: u8 = 0x80 | 62;

#[test]
fn oversize_drain_keeps_the_dynamic_table_in_step() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  let mut raw = enc
    .encode_header_buf(DRAIN_NAME, DRAIN_VAL)
    .as_slice()
    .to_vec();
  for _ in 1..64 {
    raw.extend_from_slice(enc.encode_header_buf(DRAIN_NAME, DRAIN_VAL).as_slice());
  }
  raw.extend_from_slice(&[0x1F, 0x2F, 0x03, b'n', b'e', b'w']);

  let out = dec.decode(&raw, 1, 16).unwrap();
  assert!(out.oversize);
  assert!(out.field_li.is_empty());
  assert_eq!(dec.dynamic_entry_cnt(), 1);

  let next = enc.encode_header_buf(DRAIN_NAME, DRAIN_VAL);
  assert_eq!(next.as_slice(), &[FIRST_DYN_IDX]);
  let out = dec.decode(next.as_slice(), 1 << 20, 16).unwrap();
  assert!(!out.oversize);
  assert_eq!(out.field_li.len(), 1);
  assert_eq!(
    field_text(&out.field_li[0]),
    (DRAIN_NAME.to_owned(), DRAIN_VAL.to_owned())
  );
}

#[test]
fn oversize_drain_still_rejects_bad_references() {
  let drained = |tail: &[u8]| {
    let mut enc = HpackEncoder::new();
    let mut dec = HpackDecoder::new();
    let seed = enc.encode_header_buf(DRAIN_NAME, DRAIN_VAL);
    dec.decode(seed.as_slice(), 1 << 20, 16).unwrap();
    let mut raw = vec![FIRST_DYN_IDX];
    raw.extend_from_slice(tail);
    let Err(err) = dec.decode(&raw, 1, 16) else {
      panic!("a bad drained field must be rejected");
    };
    err
  };

  assert!(drained(&[0x80]).0.contains("zero"));
  assert!(drained(&[0xBF]).0.contains("out of range"));
  let control = drained(&[0x10, 0x02, b'a', b'\n', 0x01, b'v']);
  assert!(control.0.contains("control"));
  let control = drained(&[0x1F, 0x2F, 0x02, b'v', b'\r']);
  assert!(control.0.contains("control"));
}

#[test]
fn malformed_integers_are_rejected() {
  let mut dec = HpackDecoder::new();
  let Err(overflow) = dec.decode(&[0xFF; 16], 4096, 16) else {
    panic!("an overflowing integer must be rejected");
  };
  assert!(overflow.0.contains("overflow"), "{overflow}");
  let Err(truncated) = dec.decode(&[0xFF], 4096, 16) else {
    panic!("a truncated integer must be rejected");
  };
  assert!(truncated.0.contains("truncated"), "{truncated}");
}

#[test]
fn header_list_size_charges_the_per_field_overhead() {
  let mut enc = HpackEncoder::new();
  let mut two = enc.encode_header_buf("a", "b").as_slice().to_vec();
  two.extend_from_slice(enc.encode_header_buf("c", "d").as_slice());

  let mut dec = HpackDecoder::new();
  assert!(!dec.decode(&two, 68, 16).unwrap().oversize);
  let mut dec = HpackDecoder::new();
  assert!(dec.decode(&two, 67, 16).unwrap().oversize);

  let one = enc.encode_header_buf("e", "f");
  let mut dec = HpackDecoder::new();
  assert!(!dec.decode(one.as_slice(), 34, 16).unwrap().oversize);
  let mut dec = HpackDecoder::new();
  assert!(dec.decode(one.as_slice(), 33, 16).unwrap().oversize);
}
