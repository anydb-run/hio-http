//! HTTP/3 and QPACK for hio.
//!
//! The crate implements RFC 9114 framing, unidirectional control streams and
//! bidirectional request streams on top of [`hio_quic`]. RFC 9204 QPACK
//! keeps a static table of 99 entries and a bounded dynamic table shared by
//! every request of one connection, so header blocks compress across streams.
//!
//! [`H3ServerConn`] accepts request streams and exposes the decoded head plus a
//! streaming body reader. [`H3ClientConn`] opens a request stream, sends the
//! request head and body and consumes the response. Both sides expose a
//! `goaway` drain that stops new requests while accepted streams finish, and a
//! send half whose [`hio_quic::QuicSendStream::stopped`] signal lets a
//! producer cancel immediately when the peer resets or stops the stream.

pub mod error;
mod frame;
mod head;
mod stream;

mod qpack;

mod conn;

pub use self::{
  conn::{
    DEFAULT_HEAD_TIMEOUT, H3ClientConn, H3ConnCfg, H3Request, H3Response, H3ResponseReader,
    H3ServerConn, H3Setting, RequestBody, ResponseWriter,
  },
  error::{Error, Result},
  frame::{
    CANCEL_PUSH, DATA, GOAWAY, HEADERS, MAX_PUSH_ID, PUSH_PROMISE, SETTINGS, is_defined,
    is_h2_reserved,
  },
  head::{
    HeaderField, RequestHead, ResponseHead, response_from_field, trailer_from_field, validate_field,
  },
  qpack::{Decoder as QpackDecoder, DynTable, Encoder as QpackEncoder, STATIC_TABLE, static_entry},
};

/// ALPN token negotiated for HTTP/3.
pub const ALPN_H3: &[u8] = b"h3";

/// HTTP/3 application error codes of RFC 9114 section 8.1.
pub mod code {
  /// No error.
  pub const H3_NO_ERROR: u64 = 0x0100;
  /// Peer violated the protocol in a way the codes below do not cover.
  pub const H3_GENERAL_PROTOCOL_ERROR: u64 = 0x0101;
  /// An internal error stopped the endpoint.
  pub const H3_INTERNAL_ERROR: u64 = 0x0102;
  /// A unidirectional stream type was opened twice or a stream of a critical
  /// type could not be created.
  pub const H3_STREAM_CREATION_ERROR: u64 = 0x0103;
  /// A critical unidirectional stream was closed.
  pub const H3_CLOSED_CRITICAL_STREAM: u64 = 0x0104;
  /// A frame arrived where the stream type does not allow it.
  pub const H3_FRAME_UNEXPECTED: u64 = 0x0105;
  /// A frame ended before its declared length.
  pub const H3_FRAME_ERROR: u64 = 0x0106;
  /// The peer exceeded a limit of this endpoint.
  pub const H3_EXCESSIVE_LOAD: u64 = 0x0107;
  /// A stream or push identifier was malformed.
  pub const H3_ID_ERROR: u64 = 0x0108;
  /// A SETTINGS frame carried an invalid value.
  pub const H3_SETTINGS_ERROR: u64 = 0x0109;
  /// The control stream did not start with SETTINGS.
  pub const H3_MISSING_SETTINGS: u64 = 0x010a;
  /// A request was not processed and can be retried.
  pub const H3_REQUEST_REJECTED: u64 = 0x010b;
  /// The request was cancelled by its sender.
  pub const H3_REQUEST_CANCELLED: u64 = 0x010c;
  /// The request stream ended before a complete request arrived.
  pub const H3_REQUEST_INCOMPLETE: u64 = 0x010d;
  /// A malformed request or response message.
  pub const H3_MESSAGE_ERROR: u64 = 0x010e;
  /// A CONNECT request failed.
  pub const H3_CONNECT_ERROR: u64 = 0x010f;
  /// The requested protocol version is not supported.
  pub const H3_VERSION_FALLBACK: u64 = 0x0110;
  /// A field section could not be decoded.
  pub const QPACK_DECOMPRESSION_FAILED: u64 = 0x0200;
  /// The peer's QPACK encoder stream was malformed.
  pub const QPACK_ENCODER_STREAM_ERROR: u64 = 0x0201;
  /// The peer's QPACK decoder stream was malformed.
  pub const QPACK_DECODER_STREAM_ERROR: u64 = 0x0202;
}
