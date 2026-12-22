//! HPACK field codec: integers, strings, decoder and encoder.

use hio_buf::{LocalBuf, LocalBufMut};
use hio_http_base::{
  grammar::is_sensitive_field_name,
  huffman::{HuffmanError, huffman_decode, huffman_encode_into, huffman_len},
  prefix_int::{self, PrefixIntErr},
};
use smallvec::SmallVec;

use super::{
  ENTRY_OVERHEAD, HpackError, MAX_DYNAMIC_TABLE_SIZE, Result,
  table::{DynTable, STATIC_TABLE, static_entry, static_lookup},
};
use crate::frame::MAX_HEADER_BLOCK;

/// Truncated integer or string.
const TXT_TRUNC: &str = "truncated HPACK input";
/// Integer whose value no longer fits the address space.
const TXT_INT_OVERFLOW: &str = "HPACK integer overflows";
/// Indexed field naming a slot that does not exist.
const TXT_INDEX_RANGE: &str = "HPACK index out of range";
/// Indexed field naming slot zero, which is reserved.
const TXT_INDEX_ZERO: &str = "HPACK index zero is reserved";
/// Size update instruction that is not at the start of a header block.
const TXT_UPDATE_POS: &str = "HPACK size update outside the block start";
/// Field carrying a NUL, CR or LF byte.
const TXT_FIELD_CTL: &str = "HPACK field carries a control byte";

/// Hard ceiling of one decoded string.
///
/// A header block never exceeds [`MAX_HEADER_BLOCK`], and no Huffman code
/// expands a byte beyond twice its encoded length, so this cap never rejects a
/// literal of a legal block. It exists only to bound the allocation of a
/// malformed length prefix.
const MAX_STR_LEN: usize = MAX_HEADER_BLOCK * 2;

/// One decoded header block.
pub struct DecodedBlock {
  /// Fields accepted before a limit tripped, empty once it did.
  pub field_li: SmallVec<[HpackField; 16]>,
  /// Whether the block exceeded the size or field-count ceiling.
  pub oversize: bool,
  /// Whether the field-count ceiling, rather than the byte budget, tripped.
  pub field_cnt_over: bool,
}

/// One decoded header field owned by its own buffers.
#[derive(Debug)]
pub struct HpackField {
  /// Field name.
  pub name: LocalBuf,
  /// Field value.
  pub val: LocalBuf,
}

/// One indexed field resolved from the static or dynamic table.
enum Indexed<'a> {
  /// Compile-time entry of [`STATIC_TABLE`].
  Static(&'static str, &'static str),
  /// Bytes borrowed from the dynamic table buffer.
  Dyn(&'a [u8], &'a [u8]),
}

/// HPACK decoder with one connection-scoped dynamic table.
pub struct HpackDecoder {
  /// Dynamic table, newest entry first on lookup.
  table: DynTable,
}

impl HpackDecoder {
  /// Creates a decoder with a fresh 4 KB table.
  #[must_use]
  pub fn new() -> Self {
    Self {
      table: DynTable::new(),
    }
  }

  /// Replaces the dynamic table ceiling.
  ///
  /// # Errors
  ///
  /// Rejects a ceiling above [`MAX_DYNAMIC_TABLE_SIZE`].
  pub fn set_max_size(&mut self, max: usize) -> Result<()> {
    self.table.set_max_size(max)
  }

  /// Current dynamic table size.
  #[must_use]
  pub fn dynamic_size(&self) -> usize {
    self.table.size()
  }

  /// Number of live dynamic entries.
  #[must_use]
  pub fn dynamic_entry_cnt(&self) -> usize {
    self.table.entry_cnt()
  }

  /// Decodes one complete header block.
  ///
  /// `max_list_size` bounds the RFC 9113 section 6.5.2 header list size, the
  /// sum of every decoded field's name and value plus [`ENTRY_OVERHEAD`], and
  /// `max_field_cnt` bounds the field count, so a tiny compressed block cannot
  /// expand into an unbounded field list. Once either ceiling trips, the field
  /// list is dropped and decoding continues to the end of the block, because
  /// the connection-scoped dynamic table must stay in step with the peer.
  ///
  /// # Errors
  ///
  /// Returns [`HpackError`] for a malformed integer, string, Huffman code,
  /// index, size update or control byte.
  pub fn decode(
    &mut self,
    raw: &[u8],
    max_list_size: usize,
    max_field_cnt: usize,
  ) -> Result<DecodedBlock> {
    self.decode_inner(raw, None, max_list_size, max_field_cnt)
  }

  /// Decodes a block that `block` backs, slicing literal strings without a copy.
  ///
  /// Every non-Huffman field longer than an inline payload becomes a zero-copy
  /// view of `block`, so a large head costs no per-field allocation.
  ///
  /// # Errors
  ///
  /// Inherits the errors of [`HpackDecoder::decode`].
  pub fn decode_buf(
    &mut self,
    block: &LocalBuf,
    max_list_size: usize,
    max_field_cnt: usize,
  ) -> Result<DecodedBlock> {
    self.decode_inner(block.as_slice(), Some(block), max_list_size, max_field_cnt)
  }

  /// Decodes one block and threads the zero-copy backing through literals.
  fn decode_inner(
    &mut self,
    raw: &[u8],
    backing: Option<&LocalBuf>,
    max_list_size: usize,
    max_field_cnt: usize,
  ) -> Result<DecodedBlock> {
    let mut block = DecodedBlock {
      field_li: SmallVec::new(),
      oversize: false,
      field_cnt_over: false,
    };
    let mut pos = 0usize;
    let mut decoded = 0usize;
    let mut size_update_ok = true;
    while pos < raw.len() {
      let head = raw[pos];
      if head & 0x80 != 0 {
        size_update_ok = false;
        let idx = decode_int(raw, &mut pos, 7)?;
        if block.oversize {
          // The field is dropped, so only the reference needs validation.
          self.source(idx)?;
        } else {
          accept(
            self.lookup(idx)?,
            &mut block,
            &mut decoded,
            max_list_size,
            max_field_cnt,
          );
        }
        continue;
      }
      if head & 0x40 != 0 {
        size_update_ok = false;
        let field = self.literal(raw, &mut pos, 6, backing)?;
        self.table.insert(&field.name, &field.val);
        accept(
          field,
          &mut block,
          &mut decoded,
          max_list_size,
          max_field_cnt,
        );
        continue;
      }
      if head & 0x20 != 0 {
        if !size_update_ok {
          return Err(HpackError(TXT_UPDATE_POS));
        }
        let size = decode_int(raw, &mut pos, 5)?;
        self.table.set_max_size(size)?;
        continue;
      }
      size_update_ok = false;
      if block.oversize {
        self.drain_literal(raw, &mut pos, 4, backing)?;
        continue;
      }
      let field = self.literal(raw, &mut pos, 4, backing)?;
      accept(
        field,
        &mut block,
        &mut decoded,
        max_list_size,
        max_field_cnt,
      );
    }
    Ok(block)
  }

  /// Decodes a literal field whose index prefix occupies `prefix` bits.
  fn literal(
    &mut self,
    raw: &[u8],
    pos: &mut usize,
    prefix: u8,
    backing: Option<&LocalBuf>,
  ) -> Result<HpackField> {
    let idx = decode_int(raw, pos, prefix)?;
    let name = if idx == 0 {
      decode_str(raw, pos, backing)?
    } else {
      self.lookup_name(idx)?
    };
    let val = decode_str(raw, pos, backing)?;
    Ok(HpackField { name, val })
  }

  /// Validates a literal that the caller drops after an oversize block.
  ///
  /// A name given by index is only bounds-checked, because copying it out of
  /// the dynamic table would feed a field that is immediately discarded. Both
  /// wire strings still go through the syntax, Huffman and control-byte checks.
  fn drain_literal(
    &mut self,
    raw: &[u8],
    pos: &mut usize,
    prefix: u8,
    backing: Option<&LocalBuf>,
  ) -> Result<()> {
    let idx = decode_int(raw, pos, prefix)?;
    if idx == 0 {
      decode_str(raw, pos, backing)?;
    } else {
      self.source(idx)?;
    }
    decode_str(raw, pos, backing)?;
    Ok(())
  }

  /// Resolves the entry named by `idx`, one being the first static entry.
  fn source(&self, idx: usize) -> Result<Indexed<'_>> {
    if idx == 0 {
      return Err(HpackError(TXT_INDEX_ZERO));
    }
    if let Some((name, val)) = static_entry(idx) {
      return Ok(Indexed::Static(name, val));
    }
    let rel = idx - STATIC_TABLE.len() - 1;
    let (name, val) = self.table.get(rel).ok_or(HpackError(TXT_INDEX_RANGE))?;
    Ok(Indexed::Dyn(name, val))
  }

  /// Resolves an indexed field, where one is the first static entry.
  fn lookup(&self, idx: usize) -> Result<HpackField> {
    Ok(match self.source(idx)? {
      Indexed::Static(name, val) => HpackField {
        name: LocalBuf::from_static(name.as_bytes()),
        val: LocalBuf::from_static(val.as_bytes()),
      },
      Indexed::Dyn(name, val) => HpackField {
        name: LocalBuf::copy_from_slice(name),
        val: LocalBuf::copy_from_slice(val),
      },
    })
  }

  /// Resolves only the name of an indexed field.
  fn lookup_name(&self, idx: usize) -> Result<LocalBuf> {
    Ok(match self.source(idx)? {
      Indexed::Static(name, _) => LocalBuf::from_static(name.as_bytes()),
      Indexed::Dyn(name, _) => LocalBuf::copy_from_slice(name),
    })
  }
}

/// Accounts one decoded field and appends it unless the block already overflowed.
///
/// The first field that trips either ceiling clears the output and latches
/// `oversize`, while `field_cnt_over` records which ceiling tripped. Every later
/// field is a no-op and the block still consumes to its end to keep the shared
/// dynamic table in step.
#[inline]
fn accept(
  field: HpackField,
  block: &mut DecodedBlock,
  decoded: &mut usize,
  max_list_size: usize,
  max_field_cnt: usize,
) {
  if block.oversize {
    return;
  }
  *decoded = decoded.saturating_add(field.name.len() + field.val.len() + ENTRY_OVERHEAD);
  let byte_over = *decoded > max_list_size;
  if byte_over || block.field_li.len() >= max_field_cnt {
    block.field_li.clear();
    block.oversize = true;
    block.field_cnt_over = !byte_over;
  } else {
    block.field_li.push(field);
  }
}

impl Default for HpackDecoder {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Decodes one HPACK integer, adapting the shared codec to a slice cursor and
/// the `usize` width HPACK indexes use.
fn decode_int(raw: &[u8], pos: &mut usize, prefix: u8) -> Result<usize> {
  let first = *raw.get(*pos).ok_or(HpackError(TXT_TRUNC))?;
  *pos += 1;
  let next = || {
    let byte = raw.get(*pos).copied()?;
    *pos += 1;
    Some(byte)
  };
  let val = prefix_int::decode(next, first, prefix).map_err(|err| match err {
    PrefixIntErr::Truncated => HpackError(TXT_TRUNC),
    PrefixIntErr::Overflow => HpackError(TXT_INT_OVERFLOW),
  })?;
  usize::try_from(val).map_err(|_| HpackError(TXT_INT_OVERFLOW))
}

/// Decodes one HPACK string, expanding Huffman data when its flag is set.
fn decode_str(raw: &[u8], pos: &mut usize, backing: Option<&LocalBuf>) -> Result<LocalBuf> {
  let huffman = raw.get(*pos).is_some_and(|byte| byte & 0x80 != 0);
  let len = decode_int(raw, pos, 7)?;
  let start = *pos;
  let end = pos.checked_add(len).ok_or(HpackError(TXT_INT_OVERFLOW))?;
  let body = raw.get(start..end).ok_or(HpackError(TXT_TRUNC))?;
  *pos = end;
  let out = if huffman {
    huffman_decode(body, MAX_STR_LEN)?
  } else {
    if body.len() > MAX_STR_LEN {
      return Err(HuffmanError::Cap.into());
    }
    match backing {
      // A short string stays inline, while a long one views the frame directly.
      Some(block) if body.len() > LocalBuf::INLINE_CAP => block.slice(start..end),
      _ => LocalBuf::copy_from_slice(body),
    }
  };
  if out
    .iter()
    .any(|&byte| byte == 0 || byte == b'\r' || byte == b'\n')
  {
    return Err(HpackError(TXT_FIELD_CTL));
  }
  Ok(out)
}

/// Appends one string, choosing Huffman coding when it is strictly shorter.
fn encode_str(dst: &mut LocalBufMut, raw: &[u8]) {
  let huff_len = huffman_len(raw);
  if huff_len < raw.len() {
    prefix_int::encode(dst, huff_len as u64, 7, 0x80);
    huffman_encode_into(dst, raw);
  } else {
    prefix_int::encode(dst, raw.len() as u64, 7, 0);
    dst.put_slice(raw);
  }
}

/// Size updates owed to the peer before the next header block.
///
/// RFC 7541 section 4.2 requires the smallest ceiling signalled since the last
/// block to be announced first, then the final one, so the peer evicts at the
/// same moment this encoder did.
#[derive(Debug, Clone, Copy)]
struct SizeUpdate {
  /// Smallest ceiling signalled since the last block.
  min_pending: Option<usize>,
  /// Ceiling the table holds now.
  target: usize,
}

/// HPACK encoder with one connection-scoped dynamic table.
pub struct HpackEncoder {
  /// Dynamic table used for indexed fields.
  table: DynTable,
  /// Size updates that the next block must announce first.
  pending_update: Option<SizeUpdate>,
}

impl HpackEncoder {
  /// Creates an encoder with a fresh 4 KB table.
  #[must_use]
  pub fn new() -> Self {
    Self {
      table: DynTable::new(),
      pending_update: None,
    }
  }

  /// Replaces the table ceiling after a peer `SETTINGS_HEADER_TABLE_SIZE`.
  ///
  /// The peer's ceiling is clamped to [`MAX_DYNAMIC_TABLE_SIZE`], and the next
  /// encoded block announces the smallest ceiling signalled since the previous
  /// block before the final one.
  pub fn set_max_size(&mut self, max: usize) {
    let capped = max.min(MAX_DYNAMIC_TABLE_SIZE);
    if capped != self.table.max_size() {
      self.table.set_ceiling(capped);
      self.pending_update = Some(match self.pending_update {
        None => SizeUpdate {
          min_pending: None,
          target: capped,
        },
        Some(prev) => SizeUpdate {
          // The previous target is the smallest ceiling owed to the peer when no
          // earlier update was recorded, so a shrink followed by growth must keep
          // it as the announced minimum instead of folding in the new ceiling.
          min_pending: Some(prev.min_pending.unwrap_or(prev.target).min(capped)),
          target: capped,
        },
      });
    }
  }

  /// Current dynamic table size.
  #[must_use]
  pub fn dynamic_size(&self) -> usize {
    self.table.size()
  }

  /// Number of live dynamic entries.
  #[must_use]
  pub fn dynamic_entry_cnt(&self) -> usize {
    self.table.entry_cnt()
  }

  /// Encodes one field into a fresh frozen buffer.
  pub fn encode_header_buf(&mut self, name: &str, val: &str) -> LocalBuf {
    let mut dst = LocalBufMut::new();
    self.encode_header(&mut dst, name, val);
    dst.freeze()
  }

  /// Encodes one field into `dst`.
  ///
  /// An exact static match becomes one indexed byte, a sensitive field is sent
  /// with the never-indexed representation, and every other field is stored in
  /// the dynamic table for the next block. A pending size update was already
  /// clamped to the hard ceiling, so encoding cannot fail.
  pub fn encode_header(&mut self, dst: &mut LocalBufMut, name: &str, val: &str) {
    if let Some(update) = self.pending_update.take() {
      if let Some(min) = update.min_pending
        && min < update.target
      {
        prefix_int::encode(dst, min as u64, 5, 0x20);
      }
      prefix_int::encode(dst, update.target as u64, 5, 0x20);
    }
    let (static_exact, static_name) = static_lookup(name, val);
    if let Some(idx) = static_exact {
      prefix_int::encode(dst, idx as u64, 7, 0x80);
      return;
    }
    let (exact, by_name) = self.table.find_pair(name.as_bytes(), val.as_bytes());
    if let Some(rel) = exact {
      prefix_int::encode(dst, (STATIC_TABLE.len() + 1 + rel) as u64, 7, 0x80);
      return;
    }
    let name_idx = static_name.or_else(|| by_name.map(|rel| STATIC_TABLE.len() + 1 + rel));
    let indexing = !is_sensitive_field_name(name.as_bytes());
    let (prefix, flag) = if indexing { (6, 0x40) } else { (4, 0x10) };
    prefix_int::encode(dst, name_idx.unwrap_or(0) as u64, prefix, flag);
    if name_idx.is_none() {
      encode_str(dst, name.as_bytes());
    }
    encode_str(dst, val.as_bytes());
    if indexing {
      self.table.insert(name.as_bytes(), val.as_bytes());
    }
  }
}

impl Default for HpackEncoder {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
