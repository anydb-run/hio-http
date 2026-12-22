//! RFC 9204 QPACK: static table, prefixed integers, Huffman strings, the
//! bounded dynamic table and the encoder/decoder pair.
//!
//! The static table is a compile-time array of 99 entries. The dynamic table
//! keeps entries in insertion order and evicts the oldest entry when a new one
//! no longer fits, as RFC 9204 requires. The encoder protects every absolute
//! index an unacknowledged field section may still reference, so it never
//! reclaims an entry the peer has not decoded yet. The Huffman codec comes from
//! `hio_http_base`, which already carries the RFC 7541 Appendix B tables.

mod decoder;
mod dyn_table;
mod encoder;
mod int;
mod static_table;
mod str;

pub use self::{
  decoder::Decoder,
  dyn_table::DynTable,
  encoder::Encoder,
  static_table::{STATIC_TABLE, static_entry},
};

/// Overhead RFC 9204 assigns to every dynamic table entry.
pub const ENTRY_OVERHEAD: usize = 32;

/// Highest table capacity a peer may advertise to this stack.
pub const MAX_TABLE_CAPACITY: u32 = 64 * 1024;
