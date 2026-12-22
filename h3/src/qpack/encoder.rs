//! QPACK field-section encoder.
//!
//! Every field first tries the static table. A field outside it is inserted into
//! the dynamic table when capacity and the peer's blocked-stream budget allow
//! it, then referenced from the same section with a base equal to the insertion
//! count. Sensitive fields skip the dynamic table and set the never-indexed bit.
//! Insertion evicts the oldest entries that no unacknowledged section may still
//! reference, so the table stays a ring instead of freezing once full.

use core::mem;
use std::collections::VecDeque;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_http_base::grammar::is_sensitive_field_name;
use hio_quic::{Error as QuicError, varint::Reader};
use ihash::{HashMap, HashMapExt};
use smallvec::SmallVec;

use super::{
  DynTable, MAX_TABLE_CAPACITY, int,
  static_table::{static_lookup, static_name},
  str,
};
use crate::error::{Error, Result};

/// Largest partial decoder-stream instruction this encoder buffers.
const DECODER_INBUF_MAX: usize = 64;

/// One decided field representation, resolved against the final insert count.
enum Repr<'a> {
  /// Static table exact match.
  Static(usize),
  /// Dynamic table absolute index.
  Dynamic(u64),
  /// Literal value with a static name reference.
  StaticName(usize, &'a [u8]),
  /// Literal value with a static name reference, never indexed.
  StaticNameNever(usize, &'a [u8]),
  /// Literal value with a dynamic name reference.
  DynamicName(u64, &'a [u8]),
  /// Literal name and value.
  Literal(&'a [u8], &'a [u8]),
  /// Literal name and value, never indexed.
  LiteralNever(&'a [u8], &'a [u8]),
}

/// Decoder-stream instruction parsed by the encoder.
enum DecoderInstr {
  /// The peer finished the field section of one stream.
  SectionAck(u64),
  /// The peer cancelled one stream.
  StreamCancel(u64),
  /// More encoder instructions were processed.
  InsertIncrement(u64),
}

/// Field sections of one stream that the peer has not acknowledged yet.
struct SectionRef {
  /// Lowest absolute index any outstanding section still references.
  min: u64,
  /// Required insert count of every outstanding section, oldest first.
  ric_li: VecDeque<u64>,
}

/// QPACK encoder of one connection direction.
pub struct Encoder {
  /// Encoder-side dynamic table.
  table: DynTable,
  /// Peer-advertised maximum table capacity.
  max_cap: usize,
  /// Peer-advertised blocked-stream budget.
  blocked_max: u64,
  /// Insert count the peer reported as processed.
  known_received: u64,
  /// Encoder-stream instructions waiting for the writer task.
  pending: LocalBufMut,
  /// Bytes of a split decoder-stream instruction.
  inbuf: Vec<u8>,
  /// Unacknowledged sections per blocked stream.
  protected: HashMap<u64, SectionRef>,
}

impl Encoder {
  /// Builds an encoder for the peer settings.
  pub fn new(max_cap: u32, blocked_max: u64) -> Self {
    let max_cap = (max_cap as usize).min(MAX_TABLE_CAPACITY as usize);
    let table = DynTable::new(max_cap);
    let mut pending = LocalBufMut::new();
    if max_cap > 0 && blocked_max > 0 {
      // The encoder chooses the peer's maximum capacity and announces it once.
      int::put(&mut pending, max_cap as u64, 5, 0x20);
    }
    Self {
      table,
      max_cap,
      blocked_max,
      known_received: 0,
      pending,
      inbuf: Vec::new(),
      protected: HashMap::new(),
    }
  }

  /// Takes the encoder-stream instructions accumulated so far.
  #[inline]
  pub fn take_pending(&mut self) -> LocalBuf {
    mem::take(&mut self.pending).freeze()
  }

  /// Insert count the peer already processed.
  #[inline]
  pub const fn known_received(&self) -> u64 {
    self.known_received
  }

  /// Encodes one field section of `stream_id` and queues required instructions.
  ///
  /// `base` is the insertion count after every insertion this section decides,
  /// so a dynamic reference is one subtraction away and the required insert
  /// count never exceeds the encoder's own table. A section without a dynamic
  /// reference reports a required insert count of zero, as RFC 9204 requires.
  ///
  /// The second tuple item reports whether this section registered an
  /// unacknowledged reference that a failed send must release.
  pub fn encode<'a>(
    &mut self,
    stream_id: u64,
    field_li: impl IntoIterator<Item = (&'a [u8], &'a [u8])>,
  ) -> (LocalBuf, bool) {
    // A dynamic reference makes the peer's decoder wait for the encoder stream,
    // so no more distinct streams may be blocked than the peer advertised.
    // A stream that already owns a reference may keep using the table.
    let allow_dyn = self.max_cap > 0
      && self.blocked_max > 0
      && (self.protected.contains_key(&stream_id)
        || (self.protected.len() as u64) < self.blocked_max);
    let mut repr_li: SmallVec<[Repr<'a>; 16]> = SmallVec::new();
    let mut section_min = None;
    // RFC 9204 section 2.1.4 bounds the Required Insert Count of a section by
    // the peer's Known Received Count plus the table entry window, because a
    // larger value is indistinguishable from a wrapped count at the decoder.
    let max_entry = (self.max_cap / super::ENTRY_OVERHEAD) as u64;
    for (name, value) in field_li {
      let sensitive = is_sensitive_field_name(name);
      let (static_exact, static_name) = static_lookup(name, value);
      if let Some(idx) = static_exact {
        repr_li.push(Repr::Static(idx));
        continue;
      }
      if allow_dyn && !sensitive {
        if let Some(abs) = self.table.find_exact(name, value) {
          section_min = Some(section_min.map_or(abs, |old: u64| old.min(abs)));
          repr_li.push(Repr::Dynamic(abs));
          continue;
        }
        // Known received count never exceeds the insert count, so the
        // subtraction cannot underflow.
        if self.table.insert_cnt() - self.known_received < max_entry {
          let floor = self.protect_floor(section_min);
          if self.table.insert_protected(
            LocalBuf::copy_from_slice(name),
            LocalBuf::copy_from_slice(value),
            floor,
          ) {
            let abs = self.table.insert_cnt() - 1;
            section_min = Some(section_min.map_or(abs, |old: u64| old.min(abs)));
            self.queue_insert(name, value);
            repr_li.push(Repr::Dynamic(abs));
            continue;
          }
        }
      }
      if let Some(idx) = static_name {
        repr_li.push(if sensitive {
          Repr::StaticNameNever(idx, value)
        } else {
          Repr::StaticName(idx, value)
        });
      } else if !sensitive
        && allow_dyn
        && let Some(abs) = self.table.find_name(name)
      {
        section_min = Some(section_min.map_or(abs, |old: u64| old.min(abs)));
        repr_li.push(Repr::DynamicName(abs, value));
      } else if sensitive {
        repr_li.push(Repr::LiteralNever(name, value));
      } else {
        repr_li.push(Repr::Literal(name, value));
      }
    }

    let used_dyn = section_min.is_some();
    if let Some(min) = section_min {
      let base = self.table.insert_cnt();
      self
        .protected
        .entry(stream_id)
        .and_modify(|entry| {
          entry.min = entry.min.min(min);
          entry.ric_li.push_back(base);
        })
        .or_insert(SectionRef {
          min,
          ric_li: VecDeque::from([base]),
        });
    }
    let base = self.table.insert_cnt();
    let mut out = LocalBufMut::with_shared_cap(64 + repr_li.len() * 16);
    // Required Insert Count, then a zero Delta Base (base equals the count).
    if used_dyn {
      let full_range = max_entry.saturating_mul(2).max(1);
      let encoded = (base % full_range) + 1;
      int::put(&mut out, encoded, 8, 0);
    } else {
      out.put_u8(0);
    }
    int::put(&mut out, 0, 7, 0);
    for repr in repr_li {
      match repr {
        Repr::Static(idx) => int::put(&mut out, idx as u64, 6, 0xc0),
        Repr::Dynamic(abs) => {
          let idx = base - 1 - abs;
          int::put(&mut out, idx, 6, 0x80);
        }
        Repr::StaticName(idx, value) => {
          int::put(&mut out, idx as u64, 4, 0x50);
          str::put(&mut out, value, 7, 0x80, 0);
        }
        Repr::StaticNameNever(idx, value) => {
          int::put(&mut out, idx as u64, 4, 0x70);
          str::put(&mut out, value, 7, 0x80, 0);
        }
        Repr::DynamicName(abs, value) => {
          let idx = base - 1 - abs;
          int::put(&mut out, idx, 4, 0x40);
          str::put(&mut out, value, 7, 0x80, 0);
        }
        Repr::Literal(name, value) => {
          str::put(&mut out, name, 3, 0x08, 0x20);
          str::put(&mut out, value, 7, 0x80, 0);
        }
        Repr::LiteralNever(name, value) => {
          str::put(&mut out, name, 3, 0x08, 0x30);
          str::put(&mut out, value, 7, 0x80, 0);
        }
      }
    }
    (out.freeze(), used_dyn)
  }

  /// Feeds decoder-stream instructions from the peer.
  ///
  /// # Errors
  ///
  /// Rejects an unknown instruction, an empty increment and an increment that
  /// would push the known received count above the encoder's insert count.
  pub fn feed_decoder(&mut self, data: &[u8]) -> Result<()> {
    self.inbuf.extend_from_slice(data);
    let mut consumed = 0_usize;
    loop {
      let mut reader = Reader::new(&self.inbuf[consumed..]);
      if reader.is_empty() {
        break;
      }
      let instr = match parse_decoder(&mut reader) {
        Ok(instr) => instr,
        Err(Error::Quic(QuicError::Short)) => break,
        Err(err) => return Err(err),
      };
      consumed += reader.pos();
      match instr {
        DecoderInstr::SectionAck(stream_id) => self.ack_section(stream_id)?,
        DecoderInstr::StreamCancel(stream_id) => {
          // The peer discarded the stream, so its outstanding sections will
          // never be acknowledged and stop protecting entries. The known
          // received count is untouched: the cancelled sections may still be
          // unprocessed at the peer. Inserts already queued for the encoder
          // stream keep their absolute index, so releasing protection here
          // cannot desynchronize the peer's table.
          self.protected.remove(&stream_id);
        }
        DecoderInstr::InsertIncrement(cnt) => {
          let known = self
            .known_received
            .checked_add(cnt)
            .ok_or(Error::Qpack("insert count increment overflow"))?;
          if known > self.table.insert_cnt() {
            return Err(Error::Qpack("insert count increment exceeds insert count"));
          }
          self.known_received = known;
        }
      }
    }
    if consumed > 0 {
      self.inbuf.drain(..consumed);
    }
    // Only an incomplete tail is buffered; a complete batch of section
    // acknowledgements may be far larger than one instruction and must not be
    // rejected before it is parsed.
    if self.inbuf.len() > DECODER_INBUF_MAX {
      return Err(Error::Qpack("decoder instruction too large"));
    }
    Ok(())
  }

  /// Forgets the oldest section reference of `stream_id`.
  ///
  /// # Errors
  ///
  /// Rejects an acknowledgement for a stream without an unacknowledged section,
  /// as RFC 9204 section 4.4.1 requires.
  fn ack_section(&mut self, stream_id: u64) -> Result<()> {
    let Some(entry) = self.protected.get_mut(&stream_id) else {
      return Err(Error::Qpack(
        "section acknowledgement for an unknown stream",
      ));
    };
    // Sections of one stream are acknowledged in order, so the front entry is
    // the section this acknowledgement covers.
    let Some(ric) = entry.ric_li.pop_front() else {
      return Err(Error::Qpack(
        "section acknowledgement for an unknown stream",
      ));
    };
    if entry.ric_li.is_empty() {
      self.protected.remove(&stream_id);
    }
    // RFC 9204 section 2.1.4: the acknowledgement proves the peer processed
    // every insert of that section, so the known received count can advance.
    self.known_received = self.known_received.max(ric);
    Ok(())
  }

  /// Forgets one section reference of `stream_id` after a failed send.
  ///
  /// The abandoned section never reached the peer, so its reference stops
  /// protecting evictions while the earlier sections of the same stream stay
  /// protected until their own acknowledgements arrive.
  pub fn abandon_section(&mut self, stream_id: u64) {
    let Some(entry) = self.protected.get_mut(&stream_id) else {
      return;
    };
    // The abandoned section is the most recent one of the stream, so it is the
    // back of the queue.
    entry.ric_li.pop_back();
    if entry.ric_li.is_empty() {
      self.protected.remove(&stream_id);
    }
  }

  /// Lowest absolute index an unacknowledged section may still reference.
  fn protect_floor(&self, section_min: Option<u64>) -> u64 {
    section_min.unwrap_or(u64::MAX).min(
      self
        .protected
        .values()
        .map(|entry| entry.min)
        .min()
        .unwrap_or(u64::MAX),
    )
  }

  /// Queues the encoder instruction of one inserted field.
  fn queue_insert(&mut self, name: &[u8], value: &[u8]) {
    if let Some(idx) = static_name(name) {
      int::put(&mut self.pending, idx as u64, 6, 0xc0);
      str::put(&mut self.pending, value, 7, 0x80, 0);
    } else {
      // Insert Without Name Reference: `01Hxxxxx` name, then the value string.
      str::put(&mut self.pending, name, 5, 0x20, 0x40);
      str::put(&mut self.pending, value, 7, 0x80, 0);
    }
  }
}

/// Parses one decoder-stream instruction.
fn parse_decoder(reader: &mut Reader<'_>) -> Result<DecoderInstr> {
  let first = reader.u8()?;
  match first {
    byte if byte & 0x80 != 0 => {
      let stream_id = int::read(reader, first, 7)?;
      Ok(DecoderInstr::SectionAck(stream_id))
    }
    byte if byte & 0x40 != 0 => {
      let stream_id = int::read(reader, first, 6)?;
      Ok(DecoderInstr::StreamCancel(stream_id))
    }
    _ => {
      let cnt = int::read(reader, first, 6)?;
      if cnt == 0 {
        return Err(Error::Qpack("empty insert count increment"));
      }
      Ok(DecoderInstr::InsertIncrement(cnt))
    }
  }
}
