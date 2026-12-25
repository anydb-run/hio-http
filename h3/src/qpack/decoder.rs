//! QPACK field-section decoder and encoder-stream consumer.
//!
//! The decoder owns the peer-facing dynamic table. Encoder instructions may
//! arrive in pieces, so the consumer keeps a byte tail and applies an
//! instruction only once every byte it needs arrived. A field section whose
//! Required Insert Count is not yet reached reports [`Error::Blocked`] and the
//! caller waits for the encoder stream before retrying. The number of streams
//! blocked at once is capped by the advertised `SETTINGS_QPACK_BLOCKED_STREAMS`.

use core::mem;

use hio_buf::LocalBuf;
use hio_quic::{Error as QuicError, varint::Reader};

use super::{DynTable, ENTRY_OVERHEAD, MAX_TABLE_CAPACITY, int, static_table::static_entry, str};
use crate::{
  code,
  error::{Error, Result},
  head::{HeaderField, validate_field},
};

/// Largest partial encoder-stream instruction this decoder buffers.
const ENCODER_INBUF_MAX: usize = 2 * str::MAX_STRING_LEN + 64;

/// One received encoder-stream instruction.
enum EncoderInstr {
  /// Sets the dynamic table capacity.
  SetCapacity(u64),
  /// Inserts a field whose name is a static or dynamic reference.
  InsertNameRef {
    /// Whether the name index addresses the static table.
    is_static: bool,
    /// Static index or dynamic relative index.
    idx: u64,
    /// Field value.
    value: LocalBuf,
  },
  /// Inserts a field with a literal name.
  InsertLiteral {
    /// Field name.
    name: LocalBuf,
    /// Field value.
    value: LocalBuf,
  },
  /// Duplicates a dynamic entry.
  Duplicate(u64),
}

/// QPACK decoder of one connection direction.
pub struct Decoder {
  /// Peer-to-us dynamic table.
  table: DynTable,
  /// Capacity this stack advertised in SETTINGS.
  max_cap: usize,
  /// Blocked-stream budget this stack advertised.
  blocked_max: u64,
  /// Largest accepted field count of one section.
  max_field_cnt: usize,
  /// Largest accepted uncompressed section size, counting the RFC 9114
  /// per-field overhead.
  max_field_byte: usize,
  /// Decoder-stream instructions waiting for the writer task.
  pending: Vec<u8>,
  /// Bytes of a split encoder-stream instruction.
  inbuf: Vec<u8>,
  /// Expected byte length of the buffered encoder instruction (`0` until header completes).
  inbuf_need: usize,
  /// Insert count already reported by an increment.
  acked_cnt: u64,
  /// Streams currently waiting for a Required Insert Count.
  blocked_li: Vec<u64>,
}

impl Decoder {
  /// Builds a decoder that advertises `max_cap` and `blocked_max`, and rejects
  /// a section beyond `max_field_cnt` fields or `max_field_byte` decoded bytes.
  pub fn new(max_cap: u32, blocked_max: u64, max_field_cnt: usize, max_field_byte: usize) -> Self {
    let max_cap = (max_cap as usize).min(MAX_TABLE_CAPACITY as usize);
    Self {
      table: DynTable::new(0),
      max_cap,
      blocked_max,
      max_field_cnt,
      max_field_byte,
      pending: Vec::new(),
      inbuf: Vec::new(),
      inbuf_need: 0,
      acked_cnt: 0,
      blocked_li: Vec::new(),
    }
  }

  /// Number of streams currently blocked on an insert count.
  #[inline]
  pub fn blocked_cnt(&self) -> usize {
    self.blocked_li.len()
  }

  /// Takes the decoder-stream instructions accumulated so far.
  #[inline]
  pub fn take_pending(&mut self) -> Vec<u8> {
    mem::take(&mut self.pending)
  }

  /// Consumes encoder-stream bytes and applies every complete instruction.
  ///
  /// # Errors
  ///
  /// Rejects an unknown instruction, an out-of-range reference, a capacity
  /// above the advertised limit and a buffered instruction above the string
  /// ceiling. A genuinely incomplete instruction stays buffered.
  pub fn feed_encoder(&mut self, data: &[u8]) -> Result<()> {
    let mut offset = 0_usize;
    if !self.inbuf.is_empty() {
      loop {
        if self.inbuf.len() < self.inbuf_need {
          let take = (self.inbuf_need - self.inbuf.len()).min(data.len() - offset);
          self.inbuf.extend_from_slice(&data[offset..offset + take]);
          offset += take;
          if self.inbuf.len() < self.inbuf_need {
            break;
          }
        }
        match probe_encoder_need(&self.inbuf)? {
          Some(need) if self.inbuf.len() >= need => {
            let mut reader = Reader::new(&self.inbuf);
            let instr = parse_encoder(&mut reader)?;
            self.apply(instr)?;
            self.inbuf.clear();
            self.inbuf_need = 0;
            break;
          }
          Some(need) => {
            self.inbuf_need = need;
            if offset == data.len() {
              break;
            }
          }
          None => {
            if self.inbuf.len() >= ENCODER_INBUF_MAX {
              return Err(Error::Qpack("encoder instruction too large"));
            }
            if offset == data.len() {
              break;
            }
            self.inbuf.push(data[offset]);
            offset += 1;
          }
        }
      }
    }
    if offset < data.len() {
      let rest = &data[offset..];
      let mut consumed = 0_usize;
      loop {
        let mut reader = Reader::new(&rest[consumed..]);
        if reader.is_empty() {
          break;
        }
        let instr = match parse_encoder(&mut reader) {
          Ok(instr) => instr,
          Err(Error::Quic(QuicError::Short)) => break,
          Err(err) => return Err(err),
        };
        consumed += reader.pos();
        self.apply(instr)?;
      }
      let tail = &rest[consumed..];
      if !tail.is_empty() {
        let need = match probe_encoder_need(tail)? {
          Some(need) => need,
          None => {
            if tail.len() >= ENCODER_INBUF_MAX {
              return Err(Error::Qpack("encoder instruction too large"));
            }
            0
          }
        };
        self.inbuf.extend_from_slice(tail);
        self.inbuf_need = need;
      }
    }
    // Report every insert as soon as it is applied, so the peer's Known
    // Received Count does not have to wait for a field section to reference it.
    let total = self.table.insert_cnt();
    // `acked_cnt` only ever takes an earlier `insert_cnt`, so it never exceeds
    // `total`.
    let inc = total - self.acked_cnt;
    if inc > 0 {
      int::put(&mut self.pending, inc, 6, 0x00);
      self.acked_cnt = total;
    }
    Ok(())
  }

  /// Decodes one complete field section.
  ///
  /// `stream_id` is recorded in the Section Acknowledgement queued for the
  /// encoder stream, but only when the section actually references the dynamic
  /// table. A section that needs inserts not yet received reports
  /// [`Error::Blocked`] with the required count, so the caller can await the
  /// encoder stream and call again with the same block.
  ///
  /// # Errors
  ///
  /// Rejects a malformed prefix, an unknown representation, an out-of-range
  /// table index, a dynamic reference at or above the Required Insert Count, a
  /// field name or value that violates RFC 9114, and a block that would put more
  /// streams wait than the advertised budget allows.
  pub fn decode(&mut self, block: &[u8], stream_id: u64) -> Result<Vec<HeaderField>> {
    self.decode_with(block, None, stream_id)
  }

  /// Decodes one field section that `block` backs.
  ///
  /// A non-Huffman literal longer than the inline capacity becomes a view of
  /// `block` instead of a fresh allocation, matching the HPACK decoder.
  ///
  /// # Errors
  ///
  /// Inherits the errors of [`Decoder::decode`].
  pub fn decode_buf(&mut self, block: &LocalBuf, stream_id: u64) -> Result<Vec<HeaderField>> {
    self.decode_with(block.as_slice(), Some(block), stream_id)
  }

  /// Decodes one field section, threading the zero-copy backing through.
  fn decode_with(
    &mut self,
    block: &[u8],
    backing: Option<&LocalBuf>,
    stream_id: u64,
  ) -> Result<Vec<HeaderField>> {
    let (ric, field_li) = match self.decode_section(block, backing) {
      Ok(out) => {
        self.blocked_li.retain(|stream| *stream != stream_id);
        out
      }
      Err(Error::Blocked(ric)) => {
        if !self.blocked_li.contains(&stream_id) {
          if self.blocked_li.len() as u64 >= self.blocked_max {
            return Err(Error::h3(
              code::QPACK_DECOMPRESSION_FAILED,
              "too many blocked streams",
            ));
          }
          self.blocked_li.push(stream_id);
        }
        return Err(Error::Blocked(ric));
      }
      Err(err) => {
        self.blocked_li.retain(|stream| *stream != stream_id);
        return Err(match err {
          Error::Quic(QuicError::Short) => Error::Qpack("truncated input"),
          other => other,
        });
      }
    };

    // RFC 9204 section 4.4.1: a section with a Required Insert Count of zero
    // never gets a Section Acknowledgement. Report every insert applied since
    // the last increment, so the peer's Known Received Count follows our table.
    if ric != 0 {
      int::put(&mut self.pending, stream_id, 7, 0x80);
    }
    let total = self.table.insert_cnt();
    let inc = total - self.acked_cnt;
    if inc > 0 {
      int::put(&mut self.pending, inc, 6, 0x00);
      self.acked_cnt = total;
    }
    Ok(field_li)
  }

  /// Abandons one request stream and tells the peer to release its references.
  ///
  /// Called when a stream is reset or refused, so a blocked section stops
  /// consuming the blocked-stream budget and the peer's encoder can evict the
  /// entries only this stream referenced.
  pub fn cancel(&mut self, stream_id: u64) {
    self.blocked_li.retain(|stream| *stream != stream_id);
    int::put(&mut self.pending, stream_id, 6, 0x40);
  }

  /// Decodes one field section without changing the blocked-stream record.
  fn decode_section(
    &mut self,
    block: &[u8],
    backing: Option<&LocalBuf>,
  ) -> Result<(u64, Vec<HeaderField>)> {
    let mut reader = Reader::new(block);
    let encoded_ric = reader.u8()?;
    let encoded_ric = int::read(&mut reader, encoded_ric, 8)?;
    let total = self.table.insert_cnt();
    let ric = decode_insert_count(encoded_ric, total, self.max_cap)?;
    if ric > total {
      return Err(Error::Blocked(ric));
    }
    let first = reader.u8()?;
    let sign = first & 0x80 != 0;
    let delta = int::read(&mut reader, first, 7)?;
    let base = if sign {
      if delta >= ric {
        return Err(Error::Qpack("delta base below zero"));
      }
      ric - delta - 1
    } else {
      ric
        .checked_add(delta)
        .ok_or(Error::Qpack("delta base overflow"))?
    };

    // Grow with the decoded field count; the section ceiling is enforced below.
    let mut field_li = Vec::new();
    let mut remaining = self.max_field_byte;
    while !reader.is_empty() {
      if field_li.len() == self.max_field_cnt {
        return Err(Error::Head("too many fields"));
      }
      let first = reader.u8()?;
      let field = if first & 0x80 != 0 {
        let idx = int::read(&mut reader, first, 6)?;
        if first & 0x40 != 0 {
          let idx = usize::try_from(idx).map_err(|_| Error::Qpack("static index overflow"))?;
          let (name, value) = static_entry(idx).ok_or(Error::Qpack("static index out of range"))?;
          reserve(remaining, name.len(), value.len())?;
          HeaderField {
            name: LocalBuf::from_static(name),
            value: LocalBuf::from_static(value),
          }
        } else {
          let abs = pre_base(base, idx)?;
          let entry = self.entry(abs, ric)?;
          reserve(remaining, entry.name.len(), entry.value.len())?;
          HeaderField {
            name: entry.name.clone(),
            value: entry.value.clone(),
          }
        }
      } else if first & 0x40 != 0 {
        let idx = int::read(&mut reader, first, 4)?;
        let (name, value_max) = if first & 0x10 != 0 {
          let idx = usize::try_from(idx).map_err(|_| Error::Qpack("static name index overflow"))?;
          let name = static_entry(idx)
            .map(|(name, _)| LocalBuf::from_static(name))
            .ok_or(Error::Qpack("static name index out of range"))?;
          let value_max = remaining
            .checked_sub(ENTRY_OVERHEAD + name.len())
            .ok_or_else(excessive_load)?;
          (name, value_max)
        } else {
          let abs = pre_base(base, idx)?;
          let entry = self.entry(abs, ric)?;
          let value_max = reserve(remaining, entry.name.len(), 0)?;
          (entry.name.clone(), value_max)
        };
        let value = str::read_next(&mut reader, 7, 0x80, value_max, backing)?;
        HeaderField { name, value }
      } else if first & 0x20 != 0 {
        let name_max = remaining
          .checked_sub(ENTRY_OVERHEAD)
          .ok_or_else(excessive_load)?;
        let name = str::read(&mut reader, first, 3, 0x08, name_max, backing)?;
        let value = str::read_next(&mut reader, 7, 0x80, name_max - name.len(), backing)?;
        HeaderField { name, value }
      } else if first & 0x10 != 0 {
        let idx = int::read(&mut reader, first, 4)?;
        let abs = base
          .checked_add(idx)
          .ok_or(Error::Qpack("post-base index overflow"))?;
        let entry = self.entry(abs, ric)?;
        reserve(remaining, entry.name.len(), entry.value.len())?;
        HeaderField {
          name: entry.name.clone(),
          value: entry.value.clone(),
        }
      } else {
        let idx = int::read(&mut reader, first, 3)?;
        let abs = base
          .checked_add(idx)
          .ok_or(Error::Qpack("post-base index overflow"))?;
        let entry = self.entry(abs, ric)?;
        let value_max = reserve(remaining, entry.name.len(), 0)?;
        let name = entry.name.clone();
        let value = str::read_next(&mut reader, 7, 0x80, value_max, backing)?;
        HeaderField { name, value }
      };
      validate_field(&field.name, &field.value)?;
      remaining -= field.name.len() + field.value.len() + ENTRY_OVERHEAD;
      field_li.push(field);
    }
    Ok((ric, field_li))
  }

  /// Resolves one dynamic reference, which must sit below the Required Insert
  /// Count and still be live in the table.
  fn entry(&self, abs: u64, ric: u64) -> Result<&super::dyn_table::Entry> {
    if abs >= ric {
      return Err(Error::Qpack("dynamic reference at or above required count"));
    }
    self
      .table
      .get(abs)
      .ok_or(Error::Qpack("dynamic index out of range"))
  }

  /// Applies one parsed encoder-stream instruction.
  fn apply(&mut self, instr: EncoderInstr) -> Result<()> {
    let (name, value) = match instr {
      EncoderInstr::SetCapacity(cap) => {
        let cap = usize::try_from(cap).map_err(|_| Error::Qpack("capacity overflow"))?;
        if !self.table.set_capacity(cap, self.max_cap) {
          return Err(Error::Qpack("capacity above the advertised limit"));
        }
        return Ok(());
      }
      EncoderInstr::InsertNameRef {
        is_static,
        idx,
        value,
      } => {
        let name = if is_static {
          let idx = usize::try_from(idx).map_err(|_| Error::Qpack("static index overflow"))?;
          static_entry(idx)
            .map(|(name, _)| LocalBuf::from_static(name))
            .ok_or(Error::Qpack("static name index out of range"))?
        } else {
          self
            .table
            .get_rel(idx)
            .map(|entry| entry.name.clone())
            .ok_or(Error::Qpack("dynamic name index out of range"))?
        };
        (name, value)
      }
      EncoderInstr::InsertLiteral { name, value } => (name, value),
      EncoderInstr::Duplicate(idx) => self
        .table
        .get_rel(idx)
        .map(|entry| (entry.name.clone(), entry.value.clone()))
        .ok_or(Error::Qpack("duplicate index out of range"))?,
    };
    if !self.table.insert(name, value) {
      return Err(Error::Qpack("dynamic table capacity exceeded"));
    }
    Ok(())
  }
}

/// Resolves a pre-base dynamic index to an absolute insertion index.
#[inline]
fn pre_base(base: u64, idx: u64) -> Result<u64> {
  base
    .checked_sub(idx + 1)
    .ok_or(Error::Qpack("pre-base index below zero"))
}

/// Decodes the wrapped Required Insert Count prefix.
fn decode_insert_count(encoded: u64, total: u64, max_cap: usize) -> Result<u64> {
  if encoded == 0 {
    return Ok(0);
  }
  let max_entry = (max_cap / ENTRY_OVERHEAD) as u64;
  if max_entry == 0 {
    return Err(Error::Qpack("dynamic table disabled"));
  }
  let full_range = max_entry.saturating_mul(2);
  if encoded > full_range {
    return Err(Error::Qpack("required insert count out of range"));
  }
  let max_value = total.saturating_add(max_entry);
  let max_wrapped = (max_value / full_range) * full_range;
  let mut ric = max_wrapped
    .checked_add(encoded - 1)
    .ok_or(Error::Qpack("required insert count overflow"))?;
  if ric > max_value {
    if ric <= full_range {
      return Err(Error::Qpack("required insert count below zero"));
    }
    ric -= full_range;
  }
  if ric == 0 {
    return Err(Error::Qpack("required insert count wrapped to zero"));
  }
  Ok(ric)
}

/// Computes the total byte length needed to complete the buffered encoder
/// instruction from its length headers alone, returning `None` while a varint
/// length prefix is still incomplete.
fn probe_encoder_need(buf: &[u8]) -> Result<Option<usize>> {
  let mut rd = Reader::new(buf);
  let Ok(first) = rd.u8() else {
    return Ok(None);
  };
  let need = if first & 0x80 != 0 {
    match int::read(&mut rd, first, 6) {
      Ok(_) => {}
      Err(Error::Quic(QuicError::Short)) => return Ok(None),
      Err(err) => return Err(err),
    }
    probe_next_string_need(&mut rd, 7)?
  } else if first & 0x40 != 0 {
    let Some(name_end) = probe_string_need(&mut rd, first, 5)? else {
      return Ok(None);
    };
    if name_end > ENCODER_INBUF_MAX {
      return Err(Error::Qpack("encoder instruction too large"));
    }
    let Some(tail) = buf.get(name_end..) else {
      // Wait for the entire name body plus at least the first byte of value.
      return name_end
        .checked_add(1)
        .filter(|&n| n <= ENCODER_INBUF_MAX)
        .map(Some)
        .ok_or(Error::Qpack("encoder instruction too large"));
    };
    if tail.is_empty() {
      return name_end
        .checked_add(1)
        .filter(|&n| n <= ENCODER_INBUF_MAX)
        .map(Some)
        .ok_or(Error::Qpack("encoder instruction too large"));
    }
    let mut vrd = Reader::new(tail);
    let Some(vneed) = probe_next_string_need(&mut vrd, 7)? else {
      return Ok(None);
    };
    name_end
      .checked_add(vneed)
      .ok_or(Error::Qpack("encoder instruction too large"))
      .map(Some)?
  } else {
    match int::read(&mut rd, first, 5) {
      Ok(_) => Some(rd.pos()),
      Err(Error::Quic(QuicError::Short)) => None,
      Err(err) => return Err(err),
    }
  };
  if let Some(n) = need
    && n > ENCODER_INBUF_MAX
  {
    return Err(Error::Qpack("encoder instruction too large"));
  }
  Ok(need)
}

/// Probes the byte offset after a prefixed string including its leading byte.
fn probe_next_string_need(rd: &mut Reader<'_>, prefix: u8) -> Result<Option<usize>> {
  let Ok(first) = rd.u8() else {
    return Ok(None);
  };
  probe_string_need(rd, first, prefix)
}

/// Probes the byte offset after a prefixed string whose `first` byte was read.
fn probe_string_need(rd: &mut Reader<'_>, first: u8, prefix: u8) -> Result<Option<usize>> {
  let len = match int::read(rd, first, prefix) {
    Ok(len) => len,
    Err(Error::Quic(QuicError::Short)) => return Ok(None),
    Err(err) => return Err(err),
  };
  let len = usize::try_from(len).map_err(|_| Error::Qpack("string too long"))?;
  if len > str::MAX_STRING_LEN {
    return Err(Error::Qpack("string too long"));
  }
  rd.pos()
    .checked_add(len)
    .ok_or(Error::Qpack("encoder instruction too large"))
    .map(Some)
}

/// Parses one encoder-stream instruction.
fn parse_encoder(reader: &mut Reader<'_>) -> Result<EncoderInstr> {
  let first = reader.u8()?;
  if first & 0x80 != 0 {
    let is_static = first & 0x40 != 0;
    let idx = int::read(reader, first, 6)?;
    let value = str::read_next(reader, 7, 0x80, str::MAX_STRING_LEN, None)?;
    Ok(EncoderInstr::InsertNameRef {
      is_static,
      idx,
      value,
    })
  } else if first & 0x40 != 0 {
    // Resolving a span only reads its bounded prefix and skips the bytes.
    let name = str::read_span(reader, first, 5, 0x20, str::MAX_STRING_LEN)?;
    let value = str::read_next(reader, 7, 0x80, str::MAX_STRING_LEN, None)?;
    let name = name.decode(str::MAX_STRING_LEN, None)?;
    Ok(EncoderInstr::InsertLiteral { name, value })
  } else if first & 0x20 != 0 {
    let cap = int::read(reader, first, 5)?;
    Ok(EncoderInstr::SetCapacity(cap))
  } else {
    let idx = int::read(reader, first, 5)?;
    Ok(EncoderInstr::Duplicate(idx))
  }
}

/// Error for a field section that exceeded its decoded-size budget.
fn excessive_load() -> Error {
  Error::h3(code::H3_EXCESSIVE_LOAD, "field section too large")
}

/// Remaining budget after a field of these decoded sizes, or the
/// excessive-load error when the field cannot fit.
fn reserve(remaining: usize, name: usize, value: usize) -> Result<usize> {
  remaining
    .checked_sub(name + value + ENTRY_OVERHEAD)
    .ok_or_else(excessive_load)
}
