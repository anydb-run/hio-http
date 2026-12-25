//! Regression tests for `Decoder::feed_encoder` incremental parsing (`R2L2_06`).

use core::slice::from_ref;

use hio_h3::{Error, QpackDecoder, QpackEncoder, STATIC_TABLE};

/// Encodes an RFC 9204 section 4.1 prefixed integer.
fn put_prefixed_int(out: &mut Vec<u8>, mut val: u64, prefix: u8, first_mask: u8) {
  let max_prefix = (1_u64 << prefix) - 1;
  if val < max_prefix {
    out.push(first_mask | (val as u8));
    return;
  }
  out.push(first_mask | (max_prefix as u8));
  val -= max_prefix;
  while val >= 128 {
    out.push(((val & 0x7f) as u8) | 0x80);
    val >>= 7;
  }
  out.push(val as u8);
}

/// Builds a raw un-Huffman `Insert With Literal Name` encoder instruction.
fn raw_insert_literal(name: &[u8], value: &[u8]) -> Vec<u8> {
  let mut out = Vec::with_capacity(16 + name.len() + value.len());
  put_prefixed_int(&mut out, name.len() as u64, 5, 0x40);
  out.extend_from_slice(name);
  put_prefixed_int(&mut out, value.len() as u64, 7, 0x00);
  out.extend_from_slice(value);
  out
}

/// Builds a raw `Set Dynamic Table Capacity` encoder instruction.
fn raw_set_capacity(cap: u64) -> Vec<u8> {
  let mut out = Vec::with_capacity(8);
  put_prefixed_int(&mut out, cap, 5, 0x20);
  out
}

#[test]
fn insert_literal_64k_fed_byte_by_byte() {
  let cap = 64 * 1024;
  let mut dec = QpackDecoder::new(cap, 4, 32, 256 * 1024);
  dec
    .feed_encoder(&raw_set_capacity(u64::from(cap)))
    .expect("set capacity");

  let name = b"x-r2l2-06-large-header";
  let value = vec![b'z'; 65_000];
  let instr = raw_insert_literal(name, &value);
  for byte in &instr {
    dec
      .feed_encoder(from_ref(byte))
      .expect("incremental byte feed");
  }
  let ack = dec.take_pending();
  assert_eq!(ack, vec![0x01], "single insert should emit ICI=1");

  // Encode an equivalent dynamic-table entry with a fresh encoder to obtain a valid field section.
  let mut enc = QpackEncoder::new(cap, 4);
  let (block, _) = enc.encode(1, [(name.as_slice(), value.as_slice())]);
  let fields = dec.decode(&block, 1).expect("decode dynamic entry");
  assert_eq!(fields.len(), 1);
  assert_eq!(fields[0].name.as_slice(), name);
  assert_eq!(fields[0].value.as_slice(), value.as_slice());
}

#[test]
fn oversized_encoder_prefix_rejects_immediately_even_when_split() {
  let mut dec = QpackDecoder::new(4096, 4, 32, 64 * 1024);
  // InsertNameRef(static=1, idx=0) followed by raw string length = 1 MiB + 1 (1_048_577).
  // `1_048_577 = 127 + 2 + 127*128 + 63*16384` -> [0x7f, 0x82, 0xff, 0x3f].
  let prefix_bytes = [0xc0_u8, 0x7f, 0x82, 0xff, 0x3f];
  for &b in &prefix_bytes[..prefix_bytes.len() - 1] {
    dec
      .feed_encoder(from_ref(&b))
      .expect("incomplete varint length must wait");
  }
  let err = dec
    .feed_encoder(from_ref(&prefix_bytes[prefix_bytes.len() - 1]))
    .expect_err("length above MAX_STRING_LEN must reject immediately");
  assert!(matches!(err, Error::Qpack("string too long")));

  // Same check when an oversized InsertLiteral name length arrives in one small slice.
  let mut dec2 = QpackDecoder::new(4096, 4, 32, 64 * 1024);
  let mut bad_lit = Vec::new();
  put_prefixed_int(&mut bad_lit, (1024 * 1024 + 1) as u64, 5, 0x40);
  let err2 = dec2
    .feed_encoder(&bad_lit)
    .expect_err("oversized literal name prefix must reject immediately");
  assert!(matches!(err2, Error::Qpack("string too long")));
}

#[test]
fn split_prefix_followed_by_batched_instructions() {
  let cap = 16 * 1024;
  let mut dec = QpackDecoder::new(cap, 4, 32, 64 * 1024);
  let mut stream = raw_set_capacity(cap as u64);
  let i1 = raw_insert_literal(b"x-first", &[b'a'; 300]);
  let i2 = raw_insert_literal(b"x-second", &[b'b'; 200]);
  let i3 = raw_insert_literal(b"x-third", b"ok");
  stream.extend_from_slice(&i1);
  stream.extend_from_slice(&i2);
  stream.extend_from_slice(&i3);

  // Split right inside `i1`'s 2-byte value length varint so `inbuf` holds incomplete header.
  let split_at = raw_set_capacity(cap as u64).len() + 1 + b"x-first".len() + 1;
  dec
    .feed_encoder(&stream[..split_at])
    .expect("partial prefix");
  dec
    .feed_encoder(&stream[split_at..])
    .expect("complete first plus batched tail");
  assert_eq!(dec.take_pending(), vec![0x03]);

  let mut enc = QpackEncoder::new(cap, 4);
  let v1 = vec![b'a'; 300];
  let v2 = vec![b'b'; 200];
  let (block, _) = enc.encode(
    7,
    [
      (&b"x-first"[..], v1.as_slice()),
      (&b"x-second"[..], v2.as_slice()),
      (&b"x-third"[..], &b"ok"[..]),
    ],
  );
  let fields = dec.decode(&block, 7).expect("decode all three");
  assert_eq!(fields.len(), 3);
  assert_eq!(fields[0].value.as_slice(), v1.as_slice());
  assert_eq!(fields[1].value.as_slice(), v2.as_slice());
  assert_eq!(fields[2].value.as_slice(), b"ok");
}

#[test]
fn static_table_and_name_lookup_round_trip() {
  let mut enc = QpackEncoder::new(0, 0);
  let mut dec = QpackDecoder::new(0, 0, 128, 64 * 1024);
  for (idx, &(name, value)) in STATIC_TABLE.iter().enumerate() {
    let (block, _) = enc.encode(idx as u64, [(name, value)]);
    assert!(enc.take_pending().is_empty());
    let decoded = dec.decode(&block, idx as u64).expect("decode static pair");
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].name.as_slice(), name);
    assert_eq!(decoded[0].value.as_slice(), value);

    // Name-only static reference with a fresh value.
    let (name_block, _) = enc.encode(idx as u64, [(name, &b"x-r2l2-val"[..])]);
    let decoded_name = dec
      .decode(&name_block, idx as u64)
      .expect("decode static name");
    assert_eq!(decoded_name.len(), 1);
    assert_eq!(decoded_name[0].name.as_slice(), name);
    assert_eq!(decoded_name[0].value.as_slice(), b"x-r2l2-val");
  }
}
