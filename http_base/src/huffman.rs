//! RFC 7541 Appendix B Huffman coding and decoding.

use core::{
  error::Error,
  fmt::{Display, Formatter, Result as FmtResult},
  result::Result as CoreResult,
};

use hio_buf::{LocalBuf, LocalBufMut};

/// Why a Huffman-coded string is malformed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuffmanError {
  /// Bit sequence matches no symbol of the canonical table.
  Code,
  /// The EOS symbol appeared inside a string.
  Eos,
  /// Padding is longer than seven bits or not all ones.
  Pad,
  /// Decoded string exceeds the caller ceiling.
  Cap,
}

impl HuffmanError {
  /// Static description of the failure.
  #[inline]
  pub const fn text(self) -> &'static str {
    match self {
      Self::Code => TXT_HUFF_CODE,
      Self::Eos => TXT_HUFF_EOS,
      Self::Pad => TXT_HUFF_PAD,
      Self::Cap => TXT_HUFF_CAP,
    }
  }
}

impl Display for HuffmanError {
  #[inline]
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.write_str(self.text())
  }
}

impl Error for HuffmanError {}

/// Result alias of the Huffman codec.
pub type Result<T> = CoreResult<T, HuffmanError>;

/// Huffman code that no symbol of the canonical table matches.
const TXT_HUFF_CODE: &str = "invalid HPACK Huffman code";
/// EOS symbol appearing inside a Huffman string.
const TXT_HUFF_EOS: &str = "HPACK Huffman EOS symbol inside a string";
/// Padding that is longer than seven bits or not all ones.
const TXT_HUFF_PAD: &str = "invalid HPACK Huffman padding";
/// Decoded string larger than the caller supplied ceiling.
const TXT_HUFF_CAP: &str = "HPACK decoded string exceeds the limit";

/// RFC 7541 Appendix B code words, indexed by symbol.
const HUFF_CODE: [u32; 257] = [
  0x0000_1ff8,
  0x007f_ffd8,
  0x0fff_ffe2,
  0x0fff_ffe3,
  0x0fff_ffe4,
  0x0fff_ffe5,
  0x0fff_ffe6,
  0x0fff_ffe7,
  0x0fff_ffe8,
  0x00ff_ffea,
  0x3fff_fffc,
  0x0fff_ffe9,
  0x0fff_ffea,
  0x3fff_fffd,
  0x0fff_ffeb,
  0x0fff_ffec,
  0x0fff_ffed,
  0x0fff_ffee,
  0x0fff_ffef,
  0x0fff_fff0,
  0x0fff_fff1,
  0x0fff_fff2,
  0x3fff_fffe,
  0x0fff_fff3,
  0x0fff_fff4,
  0x0fff_fff5,
  0x0fff_fff6,
  0x0fff_fff7,
  0x0fff_fff8,
  0x0fff_fff9,
  0x0fff_fffa,
  0x0fff_fffb,
  0x0000_0014,
  0x0000_03f8,
  0x0000_03f9,
  0x0000_0ffa,
  0x0000_1ff9,
  0x0000_0015,
  0x0000_00f8,
  0x0000_07fa,
  0x0000_03fa,
  0x0000_03fb,
  0x0000_00f9,
  0x0000_07fb,
  0x0000_00fa,
  0x0000_0016,
  0x0000_0017,
  0x0000_0018,
  0x0000_0000,
  0x0000_0001,
  0x0000_0002,
  0x0000_0019,
  0x0000_001a,
  0x0000_001b,
  0x0000_001c,
  0x0000_001d,
  0x0000_001e,
  0x0000_001f,
  0x0000_005c,
  0x0000_00fb,
  0x0000_7ffc,
  0x0000_0020,
  0x0000_0ffb,
  0x0000_03fc,
  0x0000_1ffa,
  0x0000_0021,
  0x0000_005d,
  0x0000_005e,
  0x0000_005f,
  0x0000_0060,
  0x0000_0061,
  0x0000_0062,
  0x0000_0063,
  0x0000_0064,
  0x0000_0065,
  0x0000_0066,
  0x0000_0067,
  0x0000_0068,
  0x0000_0069,
  0x0000_006a,
  0x0000_006b,
  0x0000_006c,
  0x0000_006d,
  0x0000_006e,
  0x0000_006f,
  0x0000_0070,
  0x0000_0071,
  0x0000_0072,
  0x0000_00fc,
  0x0000_0073,
  0x0000_00fd,
  0x0000_1ffb,
  0x0007_fff0,
  0x0000_1ffc,
  0x0000_3ffc,
  0x0000_0022,
  0x0000_7ffd,
  0x0000_0003,
  0x0000_0023,
  0x0000_0004,
  0x0000_0024,
  0x0000_0005,
  0x0000_0025,
  0x0000_0026,
  0x0000_0027,
  0x0000_0006,
  0x0000_0074,
  0x0000_0075,
  0x0000_0028,
  0x0000_0029,
  0x0000_002a,
  0x0000_0007,
  0x0000_002b,
  0x0000_0076,
  0x0000_002c,
  0x0000_0008,
  0x0000_0009,
  0x0000_002d,
  0x0000_0077,
  0x0000_0078,
  0x0000_0079,
  0x0000_007a,
  0x0000_007b,
  0x0000_7ffe,
  0x0000_07fc,
  0x0000_3ffd,
  0x0000_1ffd,
  0x0fff_fffc,
  0x000f_ffe6,
  0x003f_ffd2,
  0x000f_ffe7,
  0x000f_ffe8,
  0x003f_ffd3,
  0x003f_ffd4,
  0x003f_ffd5,
  0x007f_ffd9,
  0x003f_ffd6,
  0x007f_ffda,
  0x007f_ffdb,
  0x007f_ffdc,
  0x007f_ffdd,
  0x007f_ffde,
  0x00ff_ffeb,
  0x007f_ffdf,
  0x00ff_ffec,
  0x00ff_ffed,
  0x003f_ffd7,
  0x007f_ffe0,
  0x00ff_ffee,
  0x007f_ffe1,
  0x007f_ffe2,
  0x007f_ffe3,
  0x007f_ffe4,
  0x001f_ffdc,
  0x003f_ffd8,
  0x007f_ffe5,
  0x003f_ffd9,
  0x007f_ffe6,
  0x007f_ffe7,
  0x00ff_ffef,
  0x003f_ffda,
  0x001f_ffdd,
  0x000f_ffe9,
  0x003f_ffdb,
  0x003f_ffdc,
  0x007f_ffe8,
  0x007f_ffe9,
  0x001f_ffde,
  0x007f_ffea,
  0x003f_ffdd,
  0x003f_ffde,
  0x00ff_fff0,
  0x001f_ffdf,
  0x003f_ffdf,
  0x007f_ffeb,
  0x007f_ffec,
  0x001f_ffe0,
  0x001f_ffe1,
  0x003f_ffe0,
  0x001f_ffe2,
  0x007f_ffed,
  0x003f_ffe1,
  0x007f_ffee,
  0x007f_ffef,
  0x000f_ffea,
  0x003f_ffe2,
  0x003f_ffe3,
  0x003f_ffe4,
  0x007f_fff0,
  0x003f_ffe5,
  0x003f_ffe6,
  0x007f_fff1,
  0x03ff_ffe0,
  0x03ff_ffe1,
  0x000f_ffeb,
  0x0007_fff1,
  0x003f_ffe7,
  0x007f_fff2,
  0x003f_ffe8,
  0x01ff_ffec,
  0x03ff_ffe2,
  0x03ff_ffe3,
  0x03ff_ffe4,
  0x07ff_ffde,
  0x07ff_ffdf,
  0x03ff_ffe5,
  0x00ff_fff1,
  0x01ff_ffed,
  0x0007_fff2,
  0x001f_ffe3,
  0x03ff_ffe6,
  0x07ff_ffe0,
  0x07ff_ffe1,
  0x03ff_ffe7,
  0x07ff_ffe2,
  0x00ff_fff2,
  0x001f_ffe4,
  0x001f_ffe5,
  0x03ff_ffe8,
  0x03ff_ffe9,
  0x0fff_fffd,
  0x07ff_ffe3,
  0x07ff_ffe4,
  0x07ff_ffe5,
  0x000f_ffec,
  0x00ff_fff3,
  0x000f_ffed,
  0x001f_ffe6,
  0x003f_ffe9,
  0x001f_ffe7,
  0x001f_ffe8,
  0x007f_fff3,
  0x003f_ffea,
  0x003f_ffeb,
  0x01ff_ffee,
  0x01ff_ffef,
  0x00ff_fff4,
  0x00ff_fff5,
  0x03ff_ffea,
  0x007f_fff4,
  0x03ff_ffeb,
  0x07ff_ffe6,
  0x03ff_ffec,
  0x03ff_ffed,
  0x07ff_ffe7,
  0x07ff_ffe8,
  0x07ff_ffe9,
  0x07ff_ffea,
  0x07ff_ffeb,
  0x0fff_fffe,
  0x07ff_ffec,
  0x07ff_ffed,
  0x07ff_ffee,
  0x07ff_ffef,
  0x07ff_fff0,
  0x03ff_ffee,
  0x3fff_ffff,
];

/// Bit length of every code word, indexed by symbol.
const HUFF_LEN: [u8; 257] = [
  13, 23, 28, 28, 28, 28, 28, 28, 28, 24, 30, 28, 28, 30, 28, 28, 28, 28, 28, 28, 28, 28, 30, 28,
  28, 28, 28, 28, 28, 28, 28, 28, 6, 10, 10, 12, 13, 6, 8, 11, 10, 10, 8, 11, 8, 6, 6, 6, 5, 5, 5,
  6, 6, 6, 6, 6, 6, 6, 7, 8, 15, 6, 12, 10, 13, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7,
  7, 7, 7, 7, 7, 7, 8, 7, 8, 13, 19, 13, 14, 6, 15, 5, 6, 5, 6, 5, 6, 6, 6, 5, 7, 7, 6, 6, 6, 5, 6,
  7, 6, 5, 5, 6, 7, 7, 7, 7, 7, 15, 11, 14, 13, 28, 20, 22, 20, 20, 22, 22, 22, 23, 22, 23, 23, 23,
  23, 23, 24, 23, 24, 24, 22, 23, 24, 23, 23, 23, 23, 21, 22, 23, 22, 23, 23, 24, 22, 21, 20, 22,
  22, 23, 23, 21, 23, 22, 22, 24, 21, 22, 23, 23, 21, 21, 22, 21, 23, 22, 23, 23, 20, 22, 22, 22,
  23, 22, 22, 23, 26, 26, 20, 19, 22, 23, 22, 25, 26, 26, 26, 27, 27, 26, 24, 25, 19, 21, 26, 27,
  27, 26, 27, 24, 21, 21, 26, 26, 28, 27, 27, 27, 20, 24, 20, 21, 22, 21, 21, 23, 22, 22, 25, 25,
  24, 24, 26, 23, 26, 27, 26, 26, 27, 27, 27, 27, 27, 28, 27, 27, 27, 27, 27, 26, 30,
];

/// Decoder tables derived from the canonical code words.
struct HuffTable {
  /// Smallest code of every bit length.
  first: [u32; 31],
  /// Number of symbols of every bit length.
  cnt: [u16; 31],
  /// Offset of the first symbol of every bit length inside `order`.
  off: [u16; 31],
  /// Symbols sorted by bit length and then code value.
  order: [u16; 257],
}

/// Builds the canonical decode tables at compile time.
const fn build_huff() -> HuffTable {
  let mut first = [0u32; 31];
  let mut cnt = [0u16; 31];
  let mut off = [0u16; 31];
  let mut order = [0u16; 257];
  let mut len = 1usize;
  let mut idx = 0u16;
  while len <= 30 {
    let mut sym = 0usize;
    let mut found = false;
    let mut n = 0u16;
    while sym < 257 {
      if HUFF_LEN[sym] as usize == len {
        if !found {
          first[len] = HUFF_CODE[sym];
          found = true;
        }
        n += 1;
      }
      sym += 1;
    }
    cnt[len] = n;
    off[len] = idx;
    let mut k = 0u16;
    while k < n {
      let want = first[len] + k as u32;
      let mut j = 0usize;
      while j < 257 {
        if HUFF_LEN[j] as usize == len && HUFF_CODE[j] == want {
          order[idx as usize] = j as u16;
          idx += 1;
          break;
        }
        j += 1;
      }
      k += 1;
    }
    len += 1;
  }
  HuffTable {
    first,
    cnt,
    off,
    order,
  }
}

/// Canonical decode tables computed once by the compiler.
const HUFF: HuffTable = build_huff();

/// Byte count the Huffman coding of `src` occupies.
pub fn huffman_len(src: &[u8]) -> usize {
  let bit_cnt: usize = src
    .iter()
    .map(|&byte| usize::from(HUFF_LEN[byte as usize]))
    .sum();
  bit_cnt.div_ceil(8)
}

/// Appends the Huffman coding of `src` to `dst`.
pub fn huffman_encode_into(dst: &mut LocalBufMut, src: &[u8]) {
  dst.reserve(huffman_len(src));
  let mut acc = 0u64;
  let mut bit_cnt = 0u8;
  for &byte in src {
    let idx = byte as usize;
    let len = HUFF_LEN[idx];
    acc = (acc << len) | u64::from(HUFF_CODE[idx]);
    bit_cnt += len;
    while bit_cnt >= 8 {
      bit_cnt -= 8;
      dst.put_u8((acc >> bit_cnt) as u8);
    }
  }
  if bit_cnt > 0 {
    let pad = 8 - bit_cnt;
    dst.put_u8(((acc << pad) as u8) | ((1u8 << pad) - 1));
  }
}

/// Returns the Huffman coding of `src` as a frozen buffer.
pub fn huffman_encode(src: &[u8]) -> LocalBuf {
  let mut dst = LocalBufMut::with_shared_cap(huffman_len(src));
  huffman_encode_into(&mut dst, src);
  dst.freeze()
}

/// Bits one fast-table lookup consumes.
const FAST_BITS: usize = 12;

/// Fast path table mapping the next 12 input bits to one or two symbols.
///
/// Entry layout: bits 0..8 hold the first byte, bits 8..16 the optional second
/// byte, bits 16..24 the symbol count (zero defers to the slow path) and bits
/// 24..32 the bits consumed.
const FAST_TABLE: [u32; 1 << FAST_BITS] = build_fast_table();

/// Builds [`FAST_TABLE`] from the canonical code words at compile time.
const fn build_fast_table() -> [u32; 1 << FAST_BITS] {
  let mut table = [0u32; 1 << FAST_BITS];
  let mut a = 0usize;
  while a < 256 {
    let len = HUFF_LEN[a] as usize;
    if len <= FAST_BITS {
      let rem = FAST_BITS - len;
      let base = (HUFF_CODE[a] as usize) << rem;
      let single = (1u32 << 16) | ((len as u32) << 24) | a as u32;
      let mut i = 0usize;
      while i < (1usize << rem) {
        table[base + i] = single;
        i += 1;
      }
    }
    a += 1;
  }
  let mut a = 0usize;
  while a < 256 {
    let len1 = HUFF_LEN[a] as usize;
    // A second code needs at least the shortest five-bit code.
    if len1 + 5 <= FAST_BITS {
      let rem = FAST_BITS - len1;
      let mut b = 0usize;
      while b < 256 {
        let len2 = HUFF_LEN[b] as usize;
        if len2 <= rem {
          let rem2 = rem - len2;
          let base = ((HUFF_CODE[a] as usize) << rem) | ((HUFF_CODE[b] as usize) << rem2);
          let pair = (2u32 << 16) | (((len1 + len2) as u32) << 24) | ((b as u32) << 8) | a as u32;
          let mut i = 0usize;
          while i < (1usize << rem2) {
            table[base + i] = pair;
            i += 1;
          }
        }
        b += 1;
      }
    }
    a += 1;
  }
  table
}

/// Outcome of one slow-path symbol decode.
enum Slow {
  /// Decoded symbol, 256 being EOS.
  Symbol(u16),
  /// Not enough buffered bits to decide; the caller refills or checks padding.
  NeedMore,
  /// Bits that no code of any length matches.
  Invalid,
}

/// Decodes one symbol of any length from the left-aligned bit buffer.
fn decode_slow(acc: &mut u64, bit_cnt: &mut u32) -> Slow {
  let mut code = 0u32;
  let mut n = 0usize;
  loop {
    if n >= *bit_cnt as usize {
      return Slow::NeedMore;
    }
    code = (code << 1) | ((*acc >> (63 - n)) & 1) as u32;
    n += 1;
    let cnt = HUFF.cnt[n];
    if cnt != 0 {
      let first = HUFF.first[n];
      if code >= first && code - first < u32::from(cnt) {
        let sym = HUFF.order[usize::from(HUFF.off[n]) + (code - first) as usize];
        *acc <<= n as u32;
        *bit_cnt -= n as u32;
        return Slow::Symbol(sym);
      }
    }
    if n == 30 {
      return Slow::Invalid;
    }
  }
}

/// Fills the left-aligned bit buffer from `src`.
fn refill(src: &[u8], pos: &mut usize, acc: &mut u64, bit_cnt: &mut u32) {
  while *bit_cnt <= 56 && *pos < src.len() {
    *acc |= u64::from(src[*pos]) << (56 - *bit_cnt);
    *bit_cnt += 8;
    *pos += 1;
  }
}

/// Decodes one Huffman-coded string, never producing more than `max_len` bytes.
///
/// # Errors
///
/// Rejects an unknown code, an EOS symbol anywhere in the payload, padding that
/// is longer than seven bits or not all ones, and an expansion above `max_len`.
pub fn huffman_decode(src: &[u8], max_len: usize) -> Result<LocalBuf> {
  // No Huffman code is shorter than five bits, so the decoded form cannot
  // exceed twice the encoded length; the caller cap still bounds the result.
  let cap = src.len().saturating_mul(2).min(max_len);
  let mut dst = LocalBufMut::with_shared_cap(cap);
  let mut acc = 0u64;
  let mut bit_cnt = 0u32;
  let mut pos = 0usize;
  loop {
    // Top up before every decision so the slow path always has enough bits for
    // any code length whenever input remains.
    refill(src, &mut pos, &mut acc, &mut bit_cnt);
    if bit_cnt >= FAST_BITS as u32 {
      let entry = FAST_TABLE[(acc >> 52) as usize];
      let count = (entry >> 16) & 0xff;
      if count != 0 {
        let used = entry >> 24;
        if dst.len() >= max_len {
          return Err(HuffmanError::Cap);
        }
        dst.put_u8(entry as u8);
        if count == 2 {
          if dst.len() >= max_len {
            return Err(HuffmanError::Cap);
          }
          dst.put_u8((entry >> 8) as u8);
        }
        acc <<= used;
        bit_cnt -= used;
        continue;
      }
    }
    match decode_slow(&mut acc, &mut bit_cnt) {
      Slow::Symbol(sym) => {
        if sym == 256 {
          return Err(HuffmanError::Eos);
        }
        if dst.len() >= max_len {
          return Err(HuffmanError::Cap);
        }
        dst.put_u8(sym as u8);
      }
      Slow::Invalid => return Err(HuffmanError::Code),
      Slow::NeedMore => {
        // `refill` leaves more than 56 buffered bits whenever input remains,
        // so a slow path that needs more can only be at the end of the input.
        // Whatever remains must be the all-ones padding of at most seven bits
        // that RFC 7541 section 5.2 allows.
        if bit_cnt == 0 {
          return Ok(dst.freeze());
        }
        if bit_cnt > 7 || (acc >> (64 - bit_cnt)) != (1u64 << bit_cnt) - 1 {
          return Err(HuffmanError::Pad);
        }
        return Ok(dst.freeze());
      }
    }
  }
}
