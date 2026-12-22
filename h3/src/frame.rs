//! RFC 9114 frame identifiers, SETTINGS identifiers read and write helpers.
//!
//! A frame is a variable-length type, a variable-length payload length and that
//! many payload bytes. Every unknown type is ignored; the four identifiers HTTP/2
//! reserved are errors in HTTP/3. `DATA` payloads are streamed by the caller, so
//! only the frame header is encoded here for them.

use hio_quic::varint;

/// `DATA` frame type.
pub const DATA: u64 = 0x0;
/// `HEADERS` frame type.
pub const HEADERS: u64 = 0x1;
/// `CANCEL_PUSH` frame type.
pub const CANCEL_PUSH: u64 = 0x3;
/// `SETTINGS` frame type.
pub const SETTINGS: u64 = 0x4;
/// `PUSH_PROMISE` frame type.
pub const PUSH_PROMISE: u64 = 0x5;
/// `GOAWAY` frame type.
pub const GOAWAY: u64 = 0x7;
/// `MAX_PUSH_ID` frame type.
pub const MAX_PUSH_ID: u64 = 0xd;

/// `SETTINGS_QPACK_MAX_TABLE_CAPACITY`.
pub const SETTINGS_QPACK_MAX_TABLE_CAPACITY: u64 = 0x1;
/// `SETTINGS_MAX_FIELD_SECTION_SIZE`.
pub const SETTINGS_MAX_FIELD_SECTION_SIZE: u64 = 0x6;
/// `SETTINGS_QPACK_BLOCKED_STREAMS`.
pub const SETTINGS_QPACK_BLOCKED_STREAMS: u64 = 0x7;
/// `SETTINGS_ENABLE_CONNECT_PROTOCOL`.
pub const SETTINGS_ENABLE_CONNECT_PROTOCOL: u64 = 0x8;
/// `SETTINGS_H3_DATAGRAM`.
pub const SETTINGS_H3_DATAGRAM: u64 = 0x33;

/// Whether `ty` is one of the HTTP/2 reserved frame identifiers.
#[inline]
pub const fn is_h2_reserved(ty: u64) -> bool {
  matches!(ty, 0x2 | 0x6 | 0x8 | 0x9)
}

/// Whether `ty` is a frame type RFC 9114 defines.
#[inline]
pub const fn is_defined(ty: u64) -> bool {
  matches!(
    ty,
    DATA | HEADERS | CANCEL_PUSH | SETTINGS | PUSH_PROMISE | GOAWAY | MAX_PUSH_ID
  )
}

/// Appends one complete frame.
#[inline]
pub fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  varint::put(out, ty);
  varint::put(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

/// Writes a `DATA` frame head into `out`, returning the bytes written.
///
/// The head is at most nine bytes, so a caller streams the payload after this
/// stack buffer without copying it into a frame vector.
#[inline]
pub fn put_data_head(out: &mut [u8; 16], len: u64) -> usize {
  out[0] = DATA as u8;
  1 + varint::put_raw(&mut out[1..9], len)
}

/// Appends one SETTINGS entry.
#[inline]
pub fn put_setting(out: &mut Vec<u8>, id: u64, val: u64) {
  varint::put(out, id);
  varint::put(out, val);
}
