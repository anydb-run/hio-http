//! HPACK static/dynamic table invariants and encoder-decoder round trips.

use super::{
  HpackDecoder, HpackEncoder, HpackField, MAX_DYNAMIC_TABLE_SIZE,
  table::{DynTable, STATIC_TABLE, static_index, static_lookup, static_match},
};

/// One decoded field rendered for a readable assertion.
fn field_text(field: &HpackField) -> (String, String) {
  (
    String::from_utf8(field.name.as_slice().to_vec()).expect("utf8 name"),
    String::from_utf8(field.val.as_slice().to_vec()).expect("utf8 value"),
  )
}

#[test]
fn static_index_matches_the_single_static_table() {
  let mut idx = 0usize;
  while idx < STATIC_TABLE.len() {
    let name = STATIC_TABLE[idx].0;
    // Every same-name run starts at this index, so the hand-written name
    // lookup must name exactly this one.
    assert_eq!(static_index(name), Some(idx + 1), "name {name}");
    idx += 1;
    while idx < STATIC_TABLE.len() && STATIC_TABLE[idx].0 == name {
      idx += 1;
    }
  }
  for (idx, &(name, val)) in STATIC_TABLE.iter().enumerate() {
    assert_eq!(static_match(name, val), Some(idx + 1), "pair {name}: {val}");
  }
}

#[test]
fn static_lookup_returns_pair_and_name_in_one_dispatch() {
  assert_eq!(static_lookup(":method", "GET"), (Some(2), Some(2)));
  assert_eq!(
    static_lookup("content-type", "text/plain"),
    (None, Some(31))
  );
  assert_eq!(static_lookup("x-unknown", ""), (None, None));
  for (idx, &(name, val)) in STATIC_TABLE.iter().enumerate() {
    assert_eq!(
      static_lookup(name, val),
      (Some(idx + 1), Some(static_index(name).unwrap()))
    );
  }
}

#[test]
fn each_static_pair_round_trips_as_one_indexed_octet() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  for (idx, &(name, val)) in STATIC_TABLE.iter().enumerate() {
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
}

#[test]
fn dynamic_table_holds_exactly_the_ring_capacity() {
  let mut table = DynTable::new();
  // An empty pair costs exactly ENTRY_OVERHEAD bytes, so the ring capacity is
  // MAX_DYNAMIC_TABLE_SIZE / ENTRY_OVERHEAD = 128 entries.
  for _ in 0..128 {
    table.insert(b"", b"");
  }
  assert_eq!(table.entry_cnt(), 128);
  assert_eq!(table.size(), MAX_DYNAMIC_TABLE_SIZE);
  assert_eq!(table.get(0), Some((&b""[..], &b""[..])));
  assert_eq!(table.get(127), Some((&b""[..], &b""[..])));
  assert!(table.get(128).is_none());

  // One more entry evicts exactly the oldest and keeps the count at the cap.
  table.insert(b"", b"");
  assert_eq!(table.entry_cnt(), 128);
  assert_eq!(table.size(), MAX_DYNAMIC_TABLE_SIZE);
  assert_eq!(table.get(127), Some((&b""[..], &b""[..])));
  assert!(table.get(128).is_none());

  // A smaller ceiling evicts whole entries and reports only the survivors.
  let mut small = DynTable::with_max_size(64).expect("64-byte ceiling");
  small.insert(b"a", b"b");
  small.insert(b"c", b"d");
  assert_eq!(small.entry_cnt(), 1);
  assert_eq!(small.size(), 34);
  assert_eq!(small.get(0), Some((&b"c"[..], &b"d"[..])));
  assert!(small.get(1).is_none());

  table.set_max_size(0).expect("zero ceiling");
  assert_eq!(table.entry_cnt(), 0);
  assert_eq!(table.size(), 0);
}

#[test]
fn oversized_block_keeps_the_dynamic_table_in_step() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  let block = enc.encode_header_buf("x-custom", "value");
  let out = dec.decode(block.as_slice(), 1, 16).unwrap();
  assert!(out.oversize);
  assert!(out.field_li.is_empty());
  // The literal was still inserted, so the peer's table stays in step and the
  // next block can reference the same pair by its dynamic index.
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
/// One-based index of the first dynamic entry.
const FIRST_DYN_IDX: u8 = 0x80 | (STATIC_TABLE.len() + 1) as u8;

#[test]
fn oversize_drain_keeps_the_dynamic_table_in_step() {
  let mut enc = HpackEncoder::new();
  let mut dec = HpackDecoder::new();
  // One indexing literal plus many indexed references to the same entry.
  let mut raw = enc
    .encode_header_buf(DRAIN_NAME, DRAIN_VAL)
    .as_slice()
    .to_vec();
  for _ in 1..64 {
    raw.extend_from_slice(enc.encode_header_buf(DRAIN_NAME, DRAIN_VAL).as_slice());
  }
  // A non-indexed literal naming the dynamic entry by index, then a fresh
  // value: 0x1F 0x2F is index 62 under the four-bit prefix.
  raw.extend_from_slice(&[0x1F, 0x2F, 0x03, b'n', b'e', b'w']);

  let out = dec.decode(&raw, 1, 16).unwrap();
  assert!(out.oversize);
  assert!(out.field_li.is_empty());
  assert_eq!(dec.dynamic_entry_cnt(), 1);

  // The drain validated every reference and the table still matches the peer,
  // so the next block resolves the same pair through the same index.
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
  // Seeds the shared table with one dynamic entry, then starts a block whose
  // first indexed field trips the byte ceiling.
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
  // A drained literal still validates both its name and its value.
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

  // Two fields of name+value 2 each: 4 + 2 * ENTRY_OVERHEAD = 68.
  let mut dec = HpackDecoder::new();
  assert!(!dec.decode(&two, 68, 16).unwrap().oversize);
  let mut dec = HpackDecoder::new();
  assert!(dec.decode(&two, 67, 16).unwrap().oversize);

  // One field of name+value 2: 2 + ENTRY_OVERHEAD = 34.
  let one = enc.encode_header_buf("e", "f");
  let mut dec = HpackDecoder::new();
  assert!(!dec.decode(one.as_slice(), 34, 16).unwrap().oversize);
  let mut dec = HpackDecoder::new();
  assert!(dec.decode(one.as_slice(), 33, 16).unwrap().oversize);
}
