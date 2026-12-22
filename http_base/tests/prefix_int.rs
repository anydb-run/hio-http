//! Prefixed integer boundaries shared by HPACK and QPACK.

use hio_http_base::prefix_int::{self, PrefixIntErr};

/// Encodes `val` into a fresh vector.
fn enc(val: u64, prefix: u8, first: u8) -> Vec<u8> {
  let mut out = Vec::new();
  prefix_int::encode(&mut out, val, prefix, first);
  out
}

/// Decodes a complete encoding whose first byte starts the slice.
fn dec(coded: &[u8], prefix: u8) -> Result<u64, PrefixIntErr> {
  let mut it = coded.iter().copied();
  let first = it.next().expect("test input has a first byte");
  prefix_int::decode(|| it.next(), first, prefix)
}

#[test]
fn single_byte_covers_every_prefix() {
  for prefix in 1..=8u8 {
    let mask = (1_u16 << prefix) - 1;
    for val in 0..u64::from(mask) {
      let coded = enc(val, prefix, 0);
      assert_eq!(coded.len(), 1, "prefix {prefix} value {val}");
      assert_eq!(dec(&coded, prefix), Ok(val));
    }
  }
}

#[test]
fn continuation_starts_at_the_mask() {
  // RFC 7541 C.1.1: 1337 with a five-bit prefix.
  assert_eq!(enc(1337, 5, 0), [0x1f, 0x9a, 0x0a]);
  // The mask itself wraps through a zero continuation group.
  assert_eq!(enc(31, 5, 0), [0x1f, 0x00]);
  assert_eq!(enc(32, 5, 0), [0x1f, 0x01]);
  for (val, prefix) in [(31, 5), (32, 5), (127, 7), (128, 7), (1337, 5)] {
    assert_eq!(dec(&enc(val, prefix, 0), prefix), Ok(val));
  }
}

#[test]
fn eight_bit_prefix_wraps_immediately() {
  assert_eq!(enc(254, 8, 0), [0xfe]);
  assert_eq!(enc(255, 8, 0), [0xff, 0x00]);
  assert_eq!(enc(256, 8, 0), [0xff, 0x01]);
  for val in [254, 255, 256, 16_384, 1 << 40] {
    assert_eq!(dec(&enc(val, 8, 0), 8), Ok(val));
  }
}

#[test]
fn upper_bound_round_trips() {
  for prefix in 1..=8 {
    assert_eq!(dec(&enc(u64::MAX, prefix, 0), prefix), Ok(u64::MAX));
  }
}

#[test]
fn accumulation_overflow_is_rejected() {
  // Nine continuation groups of 127 plus a final bit 63 group carry the mask
  // past `u64`; each group alone fits its shift window.
  let mut craft = vec![0xff; 10];
  craft.push(0x01);
  for prefix in [7, 8] {
    assert_eq!(dec(&craft, prefix), Err(PrefixIntErr::Overflow));
  }
}

#[test]
fn truncation_and_overflow_are_distinct() {
  assert_eq!(dec(&[0xff], 8), Err(PrefixIntErr::Truncated));
  assert_eq!(dec(&[0x7f], 7), Err(PrefixIntErr::Truncated));
  assert_eq!(dec(&[0xff; 16], 8), Err(PrefixIntErr::Overflow));
  let mut seven = vec![0x7f];
  seven.extend_from_slice(&[0xff; 16]);
  assert_eq!(dec(&seven, 7), Err(PrefixIntErr::Overflow));
}
