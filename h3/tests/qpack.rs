//! QPACK static table, integer, Huffman and dynamic-table round trips.

use std::iter;

use hio_buf::LocalBuf;
use hio_h3::{
  DynTable, Error, HeaderField, QpackDecoder, QpackEncoder, STATIC_TABLE, code, static_entry,
};

/// Builds one field.
fn field(name: &str, value: &str) -> HeaderField {
  HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec())
}

#[test]
fn static_table_has_every_rfc_entry() {
  assert_eq!(STATIC_TABLE.len(), 99);
  assert_eq!(static_entry(0), Some((&b":authority"[..], &b""[..])));
  assert_eq!(
    static_entry(98),
    Some((&b"x-frame-options"[..], &b"sameorigin"[..]))
  );
  assert_eq!(static_entry(99), None);
}

#[test]
fn static_round_trip_without_dynamic_table() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  let field_li = [
    field(":method", "GET"),
    field(":scheme", "https"),
    field(":path", "/"),
    field(":authority", "example.test"),
  ];
  let (block, _) = enc.encode(
    0,
    field_li
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  let decoded = dec.decode(&block, 0).expect("static field section");
  assert_eq!(decoded.len(), 4);
  assert_eq!(decoded[0].name.as_slice(), b":method");
  assert_eq!(decoded[0].value.as_slice(), b"GET");
  assert_eq!(decoded[3].value.as_slice(), b"example.test");
}

#[test]
fn dynamic_insert_reference_and_ack() {
  let mut enc = QpackEncoder::new(4096, 8);
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let first = [field("x-trace", "first-value"), field("x-other", "v")];
  let (block, _) = enc.encode(
    0,
    first
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  // The decoder needs the encoder stream before the field section can resolve
  // its dynamic references.
  let instruction = enc.take_pending();
  assert!(!instruction.is_empty());
  dec.feed_encoder(&instruction).expect("encoder instruction");
  let decoded = dec.decode(&block, 0).expect("dynamic field section");
  assert_eq!(decoded[0].name.as_slice(), b"x-trace");
  assert_eq!(decoded[0].value.as_slice(), b"first-value");

  // The second section reuses the entries without a new insertion.
  let (block, _) = enc.encode(
    0,
    first
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  assert!(enc.take_pending().is_empty());
  let decoded = dec.decode(&block, 0).expect("reused dynamic entries");
  assert_eq!(decoded[1].name.as_slice(), b"x-other");

  // The decoder acknowledged both sections and every insert.
  let ack = dec.take_pending();
  assert!(!ack.is_empty());
  enc.feed_decoder(&ack).expect("decoder instruction");
  assert!(enc.known_received() >= 2);
}

#[test]
fn blocked_section_waits_for_the_insert() {
  let mut enc = QpackEncoder::new(4096, 8);
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let field_li = [field("x-blocked", "value")];
  let (block, _) = enc.encode(
    0,
    field_li
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  let instruction = enc.take_pending();
  match dec.decode(&block, 0) {
    Err(Error::Blocked(_)) => {}
    other => panic!("expected a blocked section, got {other:?}"),
  }
  dec.feed_encoder(&instruction).expect("encoder instruction");
  let decoded = dec.decode(&block, 0).expect("section after insert");
  assert_eq!(decoded[0].value.as_slice(), b"value");
}

#[test]
fn blocked_budget_forces_a_literal_on_a_second_stream() {
  let mut enc = QpackEncoder::new(4096, 1);
  let first = [field("x-budget-a", "one")];
  enc.encode(
    0,
    first
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  assert!(!enc.take_pending().is_empty(), "first stream inserts");
  // The budget allows one blocked stream, so the second stream must not insert.
  let second = [field("x-budget-b", "two")];
  enc.encode(
    4,
    second
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  assert!(enc.take_pending().is_empty(), "second stream stays literal");
}

#[test]
fn duplicate_instruction_round_trips() {
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  // Set capacity 4096, insert `x-a: value`, duplicate entry zero.
  let mut instruction = Vec::new();
  qpack_int(&mut instruction, 4096, 5, 0x20);
  qpack_name(&mut instruction, b"x-a");
  qpack_value(&mut instruction, b"value");
  let mut duplicate = Vec::new();
  qpack_int(&mut duplicate, 0, 5, 0x00);
  instruction.extend_from_slice(&duplicate);
  dec.feed_encoder(&instruction).expect("instruction");
  // A field section with required insert count 2 referencing the duplicated
  // entry at index 0. With a 4096-byte capacity the wrap range is 256, so the
  // wrapped prefix for 2 is 3.
  let block = field_section_indexed(3, 0);
  let decoded = dec.decode(&block, 7).expect("duplicated entry");
  assert_eq!(decoded[0].value.as_slice(), b"value");
  let ack = dec.take_pending();
  assert!(!ack.is_empty());
}

#[test]
fn huffman_and_literal_names_round_trip() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  let field_li = [
    field("x-custom-header", "a value that compresses with huffman"),
    field(":path", "/some/long/path?query=1"),
  ];
  let (block, _) = enc.encode(
    0,
    field_li
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  let decoded = dec.decode(&block, 0).expect("literal field section");
  assert_eq!(decoded[0].name.as_slice(), b"x-custom-header");
  assert_eq!(decoded[0].value, field_li[0].value);
  assert_eq!(decoded[1].value.as_slice(), b"/some/long/path?query=1");
}

#[test]
fn malformed_capacity_is_rejected() {
  let mut dec = QpackDecoder::new(64, 1, 128, 64 * 1024);
  let mut instruction = Vec::new();
  qpack_int(&mut instruction, 4096, 5, 0x20);
  let err = dec
    .feed_encoder(&instruction)
    .expect_err("capacity above max");
  assert!(matches!(err, Error::Qpack(_)));
}

#[test]
fn split_encoder_instruction_waits_for_the_rest() {
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let value = b"a value that spans two reads";
  let mut instruction = Vec::new();
  qpack_int(&mut instruction, 4096, 5, 0x20);
  qpack_name(&mut instruction, b"x-split");
  qpack_value(&mut instruction, value);
  // Cut inside the value body so the first read holds an incomplete literal.
  let cut = instruction.len() - 8;
  dec
    .feed_encoder(&instruction[..cut])
    .expect("an incomplete literal is buffered, not fatal");
  dec
    .feed_encoder(&instruction[cut..])
    .expect("the rest completes the instruction");
  let block = field_section_indexed(2, 0);
  let decoded = dec.decode(&block, 0).expect("entry after the split");
  assert_eq!(decoded[0].value.as_slice(), value);
}

#[test]
fn oversized_encoder_string_is_still_fatal() {
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let mut instruction = Vec::new();
  qpack_int(&mut instruction, 4096, 5, 0x20);
  qpack_name(&mut instruction, b"x-big");
  // Declare a length above the string ceiling and send no body.
  qpack_int(&mut instruction, 2_000_000, 7, 0x00);
  assert!(matches!(
    dec.feed_encoder(&instruction),
    Err(Error::Qpack(_))
  ));
}

#[test]
fn invalid_huffman_encoder_string_is_still_fatal() {
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let mut instruction = Vec::new();
  qpack_int(&mut instruction, 4096, 5, 0x20);
  qpack_name(&mut instruction, b"x-huff");
  qpack_int(&mut instruction, 1, 7, 0x80);
  instruction.push(0xff);
  assert!(matches!(
    dec.feed_encoder(&instruction),
    Err(Error::Qpack(_))
  ));
}

#[test]
fn uppercase_field_name_is_rejected() {
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  let block = field_section_literal(b"Bad-Name", b"value");
  let err = dec.decode(&block, 0).expect_err("uppercase name");
  assert!(matches!(err, Error::Head(_)));
}

#[test]
fn dynamic_table_evicts_the_oldest_entry() {
  let mut table = DynTable::new(64);
  assert!(table.insert(b"a".to_vec(), b"1".to_vec()));
  assert!(table.insert(b"b".to_vec(), b"2".to_vec()));
  assert_eq!(table.insert_cnt(), 2);
  assert_eq!(table.drop_cnt(), 1, "the first entry must be reclaimed");
  assert!(table.get(0).is_none());
  assert_eq!(table.get(1).expect("newest entry").value.as_slice(), b"2");
}

#[test]
fn set_capacity_shrinks_the_table() {
  let mut table = DynTable::new(160);
  for idx in 0..4_u8 {
    assert!(table.insert(vec![b'a' + idx], vec![idx]));
  }
  assert_eq!(table.size(), 4 * 34);
  assert!(table.set_capacity(34, 160));
  assert_eq!(table.cap(), 34);
  assert_eq!(table.size(), 34);
  assert_eq!(table.drop_cnt(), 3);
}

#[test]
fn static_section_sends_no_acknowledgement() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  let (block, _) = enc.encode(0, [(b":method".as_slice(), b"GET".as_slice())]);
  let _ = dec.decode(&block, 0).expect("static field section");
  assert!(
    dec.take_pending().is_empty(),
    "a section with RIC zero is never acknowledged"
  );
}

#[test]
fn cancel_releases_a_blocked_stream() {
  let mut enc = QpackEncoder::new(4096, 8);
  let (block, _) = enc.encode(0, [(b"x-cancel".as_slice(), b"1".as_slice())]);
  let mut dec = QpackDecoder::new(4096, 1, 128, 64 * 1024);
  assert!(matches!(dec.decode(&block, 0), Err(Error::Blocked(_))));
  assert_eq!(dec.blocked_cnt(), 1);
  dec.cancel(0);
  assert_eq!(dec.blocked_cnt(), 0);
  assert!(!dec.take_pending().is_empty(), "a cancellation is queued");
}

#[test]
fn abandoning_one_section_keeps_earlier_sections_acked() {
  let mut enc = QpackEncoder::new(4096, 8);
  let _ = enc.encode(0, [(b"x-info-a".as_slice(), b"one".as_slice())]);
  assert!(!enc.take_pending().is_empty());
  let _ = enc.encode(0, [(b"x-info-b".as_slice(), b"two".as_slice())]);
  assert!(!enc.take_pending().is_empty());
  enc.abandon_section(0);
  // The peer acknowledges the first (delivered) section.
  enc
    .feed_decoder(&[0x80])
    .expect("section ack for a delivered section");
}

#[test]
fn a_static_section_reports_no_protection() {
  let mut enc = QpackEncoder::new(4096, 8);
  let _ = enc.encode(0, [(b"x-keep".as_slice(), b"v".as_slice())]);
  // All-static section: the guard must not abandon anything.
  let (_, protected) = enc.encode(0, [(b":method".as_slice(), b"GET".as_slice())]);
  assert!(!protected);
  enc
    .feed_decoder(&[0x80])
    .expect("earlier section stays protected");
}

#[test]
fn encoder_respects_the_peer_blocked_budget() {
  let mut enc = QpackEncoder::new(4096, 1);
  let (first, _) = enc.encode(0, [(b"x-one".as_slice(), b"1".as_slice())]);
  assert_ne!(first[0], 0, "the first stream may use the dynamic table");
  let (second, _) = enc.encode(4, [(b"x-two".as_slice(), b"2".as_slice())]);
  assert_eq!(
    second[0], 0,
    "the second stream must fall back without blocking"
  );
}

#[test]
fn no_dynamic_reference_reports_required_insert_count_zero() {
  let mut enc = QpackEncoder::new(4096, 8);
  let (block, _) = enc.encode(0, [(b":method".as_slice(), b"GET".as_slice())]);
  assert_eq!(block[0], 0, "a static-only section reports RIC zero");
}

#[test]
fn empty_insert_count_increment_is_rejected() {
  let mut enc = QpackEncoder::new(4096, 8);
  assert!(matches!(enc.feed_decoder(&[0x00]), Err(Error::Qpack(_))));
}

#[test]
fn a_large_batch_of_decoder_instructions_is_parsed() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut cancel = Vec::new();
  for stream in 0..100_u64 {
    qpack_int(&mut cancel, stream, 6, 0x40);
  }
  assert!(cancel.len() > 64, "the batch must exceed one buffered tail");
  enc.feed_decoder(&cancel).expect("stream cancellations");
}

#[test]
fn increment_above_the_insert_count_is_rejected() {
  let mut enc = QpackEncoder::new(4096, 8);
  let _ = enc.encode(0, [(b"x-one".as_slice(), b"v".as_slice())]);
  assert!(matches!(enc.feed_decoder(&[0x02]), Err(Error::Qpack(_))));
}

#[test]
fn blocked_budget_is_enforced() {
  let mut enc = QpackEncoder::new(4096, 8);
  let (first, _) = enc.encode(0, [(b"x-first".as_slice(), b"1".as_slice())]);
  let (second, _) = enc.encode(4, [(b"x-second".as_slice(), b"2".as_slice())]);
  let mut dec = QpackDecoder::new(4096, 1, 128, 64 * 1024);
  assert!(matches!(dec.decode(&first, 0), Err(Error::Blocked(_))));
  assert_eq!(dec.blocked_cnt(), 1);
  let err = dec
    .decode(&second, 4)
    .expect_err("blocked budget exhausted");
  assert_eq!(err.code(), Some(code::QPACK_DECOMPRESSION_FAILED));
  assert_eq!(dec.blocked_cnt(), 1, "the same stream is not counted twice");
}

#[test]
fn eviction_round_trips_after_each_section_is_acked() {
  let mut enc = QpackEncoder::new(64, 8);
  let mut dec = QpackDecoder::new(64, 8, 128, 64 * 1024);
  for idx in 0..4_u8 {
    let name = [b'x', b'-', b'a' + idx];
    let value = [b'v', b'0' + idx];
    let (block, _) = enc.encode(u64::from(idx) * 4, [(name.as_slice(), value.as_slice())]);
    let instruction = enc.take_pending();
    dec.feed_encoder(&instruction).expect("encoder instruction");
    let decoded = dec
      .decode(&block, u64::from(idx) * 4)
      .expect("field section after eviction");
    assert_eq!(decoded[0].name.as_slice(), name);
    assert_eq!(decoded[0].value.as_slice(), value);
    let ack = dec.take_pending();
    enc.feed_decoder(&ack).expect("decoder instruction");
  }
}

#[test]
fn sensitive_fields_never_index() {
  // `static_index` marks the names with a static entry, which take the
  // static-name literal form instead of the literal-name form.
  for (name, static_index) in [
    (b"authorization".as_slice(), true),
    (b"proxy-authorization".as_slice(), false),
    (b"cookie".as_slice(), true),
    (b"set-cookie".as_slice(), true),
  ] {
    let mut enc = QpackEncoder::new(4096, 8);
    assert!(
      !enc.take_pending().is_empty(),
      "the capacity instruction is queued"
    );
    let (block, protected) = enc.encode(0, [(name, b"secret".as_slice())]);
    assert!(
      !protected,
      "a sensitive field must not use the dynamic table"
    );
    assert_eq!(block[0], 0, "a never-indexed section has no insert count");
    assert!(
      enc.take_pending().is_empty(),
      "no insert instruction is queued"
    );
    if static_index {
      assert_eq!(block[2] & 0x70, 0x70, "static-name literal must set N=1");
    } else {
      assert_eq!(block[2] & 0x30, 0x30, "literal-name field must set N=1");
    }
    let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
    let decoded = dec.decode(&block, 0).expect("sensitive field section");
    assert_eq!(decoded[0].name.as_slice(), name);
    assert_eq!(decoded[0].value.as_slice(), b"secret");
  }
}

/// Appends one prefixed integer.
fn qpack_int(out: &mut Vec<u8>, val: u64, prefix: u8, first: u8) {
  let mask = (1_u16 << prefix) - 1;
  if val < u64::from(mask) {
    out.push(first | val as u8);
    return;
  }
  out.push(first | mask as u8);
  let mut rest = val - u64::from(mask);
  while rest >= 128 {
    out.push((rest as u8 & 0x7f) | 0x80);
    rest >>= 7;
  }
  out.push(rest as u8);
}

/// Appends a literal name of an Insert Without Name Reference instruction.
fn qpack_name(out: &mut Vec<u8>, val: &[u8]) {
  qpack_int(out, val.len() as u64, 5, 0x40);
  out.extend_from_slice(val);
}

/// Appends one normal QPACK value string with a 7-bit length prefix.
fn qpack_value(out: &mut Vec<u8>, val: &[u8]) {
  qpack_int(out, val.len() as u64, 7, 0x00);
  out.extend_from_slice(val);
}

/// Builds a section with wrapped insert count `encoded` and one indexed entry.
fn field_section_indexed(encoded: u64, idx: u64) -> Vec<u8> {
  let mut out = Vec::new();
  out.push(encoded as u8);
  out.push(0);
  qpack_int(&mut out, idx, 6, 0x80);
  out
}

/// Builds a section with one literal name and value.
fn field_section_literal(name: &[u8], value: &[u8]) -> Vec<u8> {
  let mut out = vec![0, 0];
  qpack_int(&mut out, name.len() as u64, 3, 0x20);
  out.extend_from_slice(name);
  qpack_int(&mut out, value.len() as u64, 7, 0x00);
  out.extend_from_slice(value);
  out
}

#[test]
fn every_static_entry_round_trips_through_the_encoder() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  for (idx, (name, value)) in STATIC_TABLE.iter().enumerate() {
    let (block, _) = enc.encode(0, [(*name, *value)]);
    let decoded = dec
      .decode(&block, 0)
      .unwrap_or_else(|err| panic!("static entry {idx}: {err:?}"));
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].name.as_slice(), *name);
    assert_eq!(decoded[0].value.as_slice(), *value);
  }
}

/// Encodes `cnt` references to one large dynamic entry.
fn amplified_section(cnt: usize) -> (QpackEncoder, Vec<u8>) {
  let mut enc = QpackEncoder::new(4096, 8);
  let value = vec![b'a'; 4000];
  let (block, _) = enc.encode(0, (0..cnt).map(|_| (&b"x-big"[..], value.as_slice())));
  (enc, block.as_slice().to_vec())
}

#[test]
fn decoded_field_count_is_bounded() {
  let (mut enc, block) = amplified_section(1000);
  let mut dec = QpackDecoder::new(4096, 8, 8, 64 * 1024);
  dec.feed_encoder(&enc.take_pending()).expect("instructions");
  assert!(matches!(dec.decode(&block, 0), Err(Error::Head(_))));
}

#[test]
fn decoded_field_size_is_bounded() {
  let (mut enc, block) = amplified_section(1000);
  let mut dec = QpackDecoder::new(4096, 8, 100_000, 64 * 1024);
  dec.feed_encoder(&enc.take_pending()).expect("instructions");
  assert!(matches!(
    dec.decode(&block, 0),
    Err(Error::H3 {
      code: code::H3_EXCESSIVE_LOAD,
      ..
    })
  ));
}

#[test]
fn dynamic_reference_is_charged_before_it_is_cloned() {
  let mut enc = QpackEncoder::new(4096, 8);
  let mut dec = QpackDecoder::new(4096, 8, 8, 40);
  // The inserted entry costs ENTRY_OVERHEAD + name + value, above the whole
  // section budget, so the indexed field must be rejected by its size rather
  // than by cloning the table entry first.
  let value = "v".repeat(64);
  let (block, _) = enc.encode(0, [(&b"x-trace"[..], value.as_bytes())]);
  dec.feed_encoder(&enc.take_pending()).expect("instructions");
  assert!(matches!(
    dec.decode(&block, 0),
    Err(Error::H3 {
      code: code::H3_EXCESSIVE_LOAD,
      ..
    })
  ));
}

#[test]
fn field_value_is_bounded_before_it_is_decoded() {
  let mut dec = QpackDecoder::new(0, 0, 8, 40);
  // RIC 0, base 0, literal name "a", then a value declaring 1000 bytes with no
  // payload: the decoder must reject it from the remaining budget without
  // waiting for or allocating the declared string.
  let block = [0x00, 0x00, 0x21, b'a', 0xff, 0xe9, 0x06];
  let err = dec.decode(&block, 0).expect_err("value exceeds budget");
  assert!(matches!(err, Error::Qpack(_)), "unexpected {err:?}");
}

#[test]
fn field_count_is_checked_before_decoding_the_field() {
  let mut dec = QpackDecoder::new(0, 0, 1, 1024);
  // Two literal fields "a":"b"; the second must be refused before its value.
  let block = [
    0x00, 0x00, 0x21, b'a', 0x01, b'b', 0x21, b'a', 0xff, 0xe9, 0x06,
  ];
  let err = dec
    .decode(&block, 0)
    .expect_err("second field exceeds count");
  assert!(
    matches!(err, Error::Head("too many fields")),
    "unexpected {err:?}"
  );
}

#[test]
fn long_literal_value_views_the_frame_block() {
  let value = [b'v'; 64];
  // RIC 0, base 0, literal name "x-c", then a non-Huffman 64-byte value.
  let mut block = vec![0x00, 0x00, 0x23, b'x', b'-', b'c', value.len() as u8];
  block.extend_from_slice(&value);

  let backing = LocalBuf::copy_from_slice(&block);
  let mut dec = QpackDecoder::new(0, 0, 8, 1024);
  let decoded = dec.decode_buf(&backing, 0).expect("literal field section");
  assert_eq!(decoded[0].value.as_slice(), value);

  let base = backing.as_slice().as_ptr() as usize;
  let value_ptr = decoded[0].value.as_slice().as_ptr() as usize;
  assert!(
    (base..base + backing.len()).contains(&value_ptr),
    "the decoded value must view the frame block instead of copying it"
  );
}

#[test]
fn short_literal_copies_instead_of_viewing_the_block() {
  let value = [b'v'; 4];
  let mut block = vec![0x00, 0x00, 0x23, b'x', b'-', b'c', value.len() as u8];
  block.extend_from_slice(&value);

  let backing = LocalBuf::copy_from_slice(&block);
  let mut dec = QpackDecoder::new(0, 0, 8, 1024);
  let decoded = dec.decode_buf(&backing, 0).expect("literal field section");
  assert_eq!(decoded[0].value.as_slice(), value);

  let base = backing.as_slice().as_ptr() as usize;
  let value_ptr = decoded[0].value.as_slice().as_ptr() as usize;
  assert!(
    !(base..base + backing.len()).contains(&value_ptr),
    "a short literal must be copied out of the frame block"
  );
}

#[test]
fn long_literal_without_backing_copies() {
  // The encoder-stream path has no block to view, so even a long literal is
  // copied instead of borrowing the instruction bytes.
  let value = [b'v'; 64];
  let mut block = vec![0x00, 0x00, 0x23, b'x', b'-', b'c', value.len() as u8];
  block.extend_from_slice(&value);

  let mut dec = QpackDecoder::new(0, 0, 8, 1024);
  let decoded = dec.decode(&block, 0).expect("literal field section");
  assert_eq!(decoded[0].value.as_slice(), value);

  let base = block.as_ptr() as usize;
  let value_ptr = decoded[0].value.as_slice().as_ptr() as usize;
  assert!(
    !(base..base + block.len()).contains(&value_ptr),
    "without a backing block a long literal must be copied"
  );
}

#[test]
fn field_vec_grows_with_decoded_count() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  let field_li = [
    field(":method", "GET"),
    field(":path", "/"),
    field("x-a", "b"),
  ];
  let (block, _) = enc.encode(
    0,
    field_li
      .iter()
      .map(|item| (item.name.as_slice(), item.value.as_slice())),
  );
  let decoded = dec.decode(&block, 0).expect("three-field section");
  assert_eq!(decoded.len(), 3);
  assert!(
    decoded.capacity() <= 8,
    "capacity follows the field count, got {}",
    decoded.capacity()
  );

  let (empty, _) = enc.encode(0, iter::empty());
  let decoded = dec.decode(&empty, 0).expect("empty section");
  assert!(decoded.is_empty());
  assert_eq!(decoded.capacity(), 0);
}

#[test]
fn section_ack_advances_known_received_across_eviction() {
  // A 128-byte table holds three 38-byte entries, so later rounds evict while
  // only Section Acknowledgment instructions advance the known received count.
  let mut enc = QpackEncoder::new(128, 8);
  let mut dec = QpackDecoder::new(128, 8, 128, 64 * 1024);
  for idx in 0..8_u8 {
    let name = [b'x', b'-', b'r', b'0' + idx];
    let value = [b'v', b'0' + idx];
    let stream_id = u64::from(idx) * 4;
    let (block, protected) = enc.encode(stream_id, [(name.as_slice(), value.as_slice())]);
    assert!(protected, "the window stays open at round {idx}");
    let instruction = enc.take_pending();
    assert!(!instruction.is_empty(), "round {idx} inserts one entry");
    dec.feed_encoder(&instruction).expect("encoder instruction");
    let decoded = dec.decode(&block, stream_id).expect("field section");
    assert_eq!(decoded[0].value.as_slice(), value);
    // Keep only the Section Acknowledgment: the insert count increment never
    // reaches the encoder, so the acknowledgement alone must advance it.
    let ack = dec.take_pending();
    let section_ack: Vec<u8> = ack.into_iter().filter(|byte| byte & 0x80 != 0).collect();
    assert!(!section_ack.is_empty());
    enc
      .feed_decoder(&section_ack)
      .expect("section acknowledgement");
    assert_eq!(enc.known_received(), u64::from(idx) + 1);
  }
}

#[test]
fn cancelled_stream_never_exceeds_the_insert_count_window() {
  let mut enc = QpackEncoder::new(128, 8);
  let mut dec = QpackDecoder::new(128, 8, 128, 64 * 1024);
  // Every stream is cancelled after its section decodes, so nothing protects
  // the table and only the insert-count window can bound the required value.
  let encode =
    |enc: &mut QpackEncoder, dec: &mut QpackDecoder, stream_id: u64, name: &[u8], value: &[u8]| {
      let (block, protected) = enc.encode(stream_id, [(name, value)]);
      let instruction = enc.take_pending();
      // Resolve the block before the insert reaches the decoder, exactly as a
      // reordered peer would.
      match dec.decode(&block, stream_id) {
        Ok(decoded) => {
          assert!(!protected, "a dynamic reference must wait for its insert");
          assert_eq!(decoded[0].value.as_slice(), value);
        }
        Err(Error::Blocked(_)) => assert!(protected),
        Err(err) => panic!("unexpected decode error: {err:?}"),
      }
      dec.feed_encoder(&instruction).expect("encoder instruction");
      let decoded = dec
        .decode(&block, stream_id)
        .unwrap_or_else(|err| panic!("field section after insert: {err:?}"));
      assert_eq!(decoded[0].name.as_slice(), name);
      assert_eq!(decoded[0].value.as_slice(), value);
      // A stream cancellation releases protection without acknowledging a
      // single insert.
      let mut cancel = Vec::new();
      qpack_int(&mut cancel, stream_id, 6, 0x40);
      enc.feed_decoder(&cancel).expect("stream cancellation");
      assert_eq!(enc.known_received(), 0);
      protected
    };

  assert!(encode(&mut enc, &mut dec, 0, b"x-cancel", b"1"));
  // The cancelled insertion plus three more fill the four-entry window; the
  // rest must fall back to literals instead of reporting a wrapped Required
  // Insert Count.
  let mut dynamic_cnt = 0;
  for idx in 0..6_u8 {
    let name = [b'x', b'-', b'w', b'0' + idx];
    let value = [b'v', b'0' + idx];
    dynamic_cnt += u8::from(encode(
      &mut enc,
      &mut dec,
      4 + u64::from(idx) * 4,
      &name,
      &value,
    ));
  }
  assert_eq!(dynamic_cnt, 3);
}

#[test]
fn literal_name_decode_waits_for_complete_value() {
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  // Invalid Huffman padding exposes any premature attempt to decode the name.
  dec.feed_encoder(&[0x61, 0xff, 3]).expect("pending value");
  dec.feed_encoder(b"a").expect("first fragment");
  dec.feed_encoder(b"b").expect("second fragment");
  assert!(matches!(
    dec.feed_encoder(b"c"),
    Err(Error::Qpack("invalid huffman string"))
  ));
}

#[test]
fn feed_encoder_rejects_oversized_incomplete_and_accepts_large_valid_batch() {
  // 1. Oversized incomplete instruction on empty buffer is rejected immediately.
  let mut dec = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let huge_bad = vec![0x7f; 2 * 1024 * 1024 + 128];
  assert!(matches!(dec.feed_encoder(&huge_bad), Err(Error::Qpack(_))));

  // 2. Split instruction whose continuation pushes a single instruction past ENCODER_INBUF_MAX
  // is rejected without buffering past the ceiling.
  let mut dec_split = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  dec_split
    .feed_encoder(&[0x40 | 5, b'x', b'-', b'k', b'e', b'y', 0x64, b'a'])
    .expect("incomplete literal prefix fits in inbuf");
  assert!(matches!(
    dec_split.feed_encoder(&huge_bad),
    Err(Error::Qpack(_))
  ));

  // 3. A large slice of small complete instructions (> ENCODER_INBUF_MAX total) parses cleanly.
  let mut dec_ok = QpackDecoder::new(4096, 8, 128, 64 * 1024);
  let mut batch = Vec::new();
  qpack_int(&mut batch, 4096, 5, 0x20);
  let mut single = Vec::new();
  qpack_int(&mut single, 1, 6, 0xc0);
  qpack_value(&mut single, &[b'v'; 64]);
  while batch.len() <= 2 * 1024 * 1024 + 4096 {
    batch.extend_from_slice(&single);
  }
  assert!(batch.len() > 2 * 1024 * 1024);
  dec_ok
    .feed_encoder(&batch)
    .expect("batched complete instructions above ENCODER_INBUF_MAX must succeed");
}
