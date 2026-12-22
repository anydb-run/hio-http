//! RFC 9204 section 4.1 prefixed integers.
//!
//! The algorithm lives in `hio_http_base`; these wrappers only adapt the QUIC
//! reader and map a failure onto the QPACK error vocabulary.

use hio_http_base::prefix_int::{self, ByteSink, PrefixIntErr};
use hio_quic::{Error as QuicError, varint::Reader};

use crate::error::{Error, Result};

/// Appends `val` with `prefix` low bits of `first` and a continuation group.
#[inline]
pub fn put(out: &mut impl ByteSink, val: u64, prefix: u8, first: u8) {
  prefix_int::encode(out, val, prefix, first);
}

/// Reads a prefixed integer whose first byte is already consumed.
#[inline]
pub fn read(reader: &mut Reader<'_>, first: u8, prefix: u8) -> Result<u64> {
  prefix_int::decode(|| reader.u8().ok(), first, prefix).map_err(|err| match err {
    PrefixIntErr::Truncated => Error::Quic(QuicError::Short),
    PrefixIntErr::Overflow => Error::Qpack("integer overflow"),
  })
}
