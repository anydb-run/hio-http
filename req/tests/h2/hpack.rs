use hio_buf::LocalBufMut;
use hio_h2::hpack::{HpackDecoder, HpackEncoder, MAX_DYNAMIC_TABLE_SIZE};

#[test]
fn hpack_round_trips_with_dynamic_indexing() {
  let header_li: [(&str, &str); 4] = [
    (":method", "GET"),
    (":scheme", "https"),
    ("user-agent", "hio/0.1"),
    ("x-trace", "abc"),
  ];
  let mut encoder = HpackEncoder::new();
  let mut decoder = HpackDecoder::new();
  for round in 0..2 {
    let mut block = LocalBufMut::new();
    for &(name, val) in &header_li {
      encoder.encode_header(&mut block, name, val);
    }
    let block = block.freeze();
    let field_li = decoder
      .decode(block.as_slice(), 4096, usize::MAX)
      .expect("decode")
      .field_li;
    assert_eq!(field_li.len(), header_li.len(), "round {round}");
    for (field, &(name, val)) in field_li.iter().zip(header_li.iter()) {
      assert_eq!(field.name.as_slice(), name.as_bytes());
      assert_eq!(field.val.as_slice(), val.as_bytes());
    }
  }
  // Only the two non-static fields are indexed; the pseudo-headers match the
  // static table exactly.
  assert_eq!(encoder.dynamic_entry_cnt(), 2);
  assert!(decoder.dynamic_size() <= MAX_DYNAMIC_TABLE_SIZE);
}
/// Reads one HPACK integer with a five-bit prefix, returning it and its length.
fn read_size_update(raw: &[u8]) -> (usize, usize) {
  let mask = 0x1f_usize;
  let mut val = usize::from(raw[0]) & mask;
  if val < mask {
    return (val, 1);
  }
  let mut shift = 0;
  let mut pos = 1;
  loop {
    let byte = raw[pos];
    val += usize::from(byte & 0x7f) << shift;
    pos += 1;
    if byte & 0x80 == 0 {
      return (val, pos);
    }
    shift += 7;
  }
}

#[test]
fn size_update_signals_the_smallest_ceiling_first() {
  let mut encoder = HpackEncoder::new();
  encoder.set_max_size(2048);
  encoder.set_max_size(1024);
  encoder.set_max_size(4096);
  let block = encoder.encode_header_buf("x-trace", "abc");
  let raw = block.as_slice();
  let (first, used) = read_size_update(raw);
  assert_eq!(first, 1024, "the smallest pending ceiling comes first");
  let (second, _) = read_size_update(&raw[used..]);
  assert_eq!(second, 4096, "the target ceiling follows the minimum");

  let mut decoder = HpackDecoder::new();
  let field_li = decoder
    .decode(raw, 1024, usize::MAX)
    .expect("decode")
    .field_li;
  assert_eq!(field_li.len(), 1);
  assert_eq!(field_li[0].val.as_slice(), b"abc");
  assert_eq!(decoder.dynamic_entry_cnt(), 1);
}

#[test]
fn size_update_keeps_shrink_minimum_across_growth() {
  let mut encoder = HpackEncoder::new();
  // The encoder starts at the 4 KB default, so the first update carries no
  // earlier minimum. The shrink to 1024 must still be announced before the
  // growth back to 2048, or the peer would keep evicting at the old ceiling.
  encoder.set_max_size(1024);
  encoder.set_max_size(2048);
  let block = encoder.encode_header_buf("x-trace", "abc");
  let raw = block.as_slice();
  let (first, used) = read_size_update(raw);
  assert_eq!(
    first, 1024,
    "the shrink must be announced before the growth"
  );
  let (second, _) = read_size_update(&raw[used..]);
  assert_eq!(second, 2048, "the final ceiling follows the minimum");
}
