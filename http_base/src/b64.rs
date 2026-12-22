//! Unpadded base64url codec shared by cookie and captcha values.

/// URL-safe alphabet without padding.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Encoded length of `cnt` bytes.
#[inline]
pub const fn encoded_len(cnt: usize) -> usize {
  (cnt * 8).div_ceil(6)
}

/// Decoded length of a canonical unpadded text, or `None` for a bad width.
#[inline]
const fn decoded_len(cnt: usize) -> Option<usize> {
  if cnt % 4 == 1 {
    return None;
  }
  Some(cnt * 6 / 8)
}

/// Value of one alphabet byte.
const fn decode_byte(ch: u8) -> Option<u32> {
  match ch {
    b'A'..=b'Z' => Some((ch - b'A') as u32),
    b'a'..=b'z' => Some((ch - b'a' + 26) as u32),
    b'0'..=b'9' => Some((ch - b'0' + 52) as u32),
    b'-' => Some(62),
    b'_' => Some(63),
    _ => None,
  }
}

/// Encodes `bin` without padding.
pub fn encode(bin: &[u8]) -> String {
  let mut out = String::with_capacity(encoded_len(bin.len()));
  encode_into(bin, &mut out);
  out
}

/// Appends one independently encoded, unpadded field to an existing buffer.
pub fn encode_into(bin: &[u8], out: &mut String) {
  out.reserve(encoded_len(bin.len()));
  for chunk in bin.chunks(3) {
    let b0 = chunk[0] as u32;
    let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
    let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
    let word = (b0 << 16) | (b1 << 8) | b2;
    out.push(ALPHABET[(word >> 18) as usize & 63] as char);
    out.push(ALPHABET[(word >> 12) as usize & 63] as char);
    if chunk.len() > 1 {
      out.push(ALPHABET[(word >> 6) as usize & 63] as char);
    }
    if chunk.len() > 2 {
      out.push(ALPHABET[word as usize & 63] as char);
    }
  }
}

/// Decodes `text` into `out`, rejecting padding and non-zero trailing bits.
fn decode_into(text: &str, out: &mut [u8]) -> Option<()> {
  let src = text.as_bytes();
  if src.len() != encoded_len(out.len()) {
    return None;
  }
  let mut acc = 0u32;
  let mut bit_cnt = 0u32;
  let mut idx = 0;
  for &ch in src {
    acc = (acc << 6) | decode_byte(ch)?;
    bit_cnt += 6;
    while bit_cnt >= 8 {
      bit_cnt -= 8;
      if idx < out.len() {
        out[idx] = (acc >> bit_cnt) as u8;
        idx += 1;
      }
      // Keep only the bits that still belong to a later byte.
      acc &= (1 << bit_cnt) - 1;
    }
  }
  if idx != out.len() || acc != 0 {
    return None;
  }
  Some(())
}

/// Decodes one text into exactly `N` bytes.
pub fn decode_exact<const N: usize>(text: &str) -> Option<[u8; N]> {
  let mut out = [0u8; N];
  decode_into(text, &mut out)?;
  Some(out)
}

/// Decodes one text into an owned buffer.
pub fn decode(text: &str) -> Option<Vec<u8>> {
  let mut out = vec![0u8; decoded_len(text.len())?];
  decode_into(text, &mut out)?;
  Some(out)
}
