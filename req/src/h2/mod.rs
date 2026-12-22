//! Single-core HTTP/2 client multiplexer.
//!
//! One reader task and one writer task own the two halves of the transport; no
//! per-stream task exists. Incoming frames land directly in the per-stream slot
//! that a [`H2Stream`] polls, so a hundred concurrent exchanges share exactly two
//! futures. Connection and stream flow-control windows are plain `Cell` values
//! guarded by `RefCell`, and a small generation-based [`Gate`] wakes blocked
//! senders without atomics, locks or lost wakeups.
//!
//! The client advertises a 4 KB HPACK table with push disabled, acknowledges
//! peer settings, and rejects a push promise. Stream
//! cancellation is synchronous: dropping a half-open stream queues
//! `RST_STREAM(CANCEL)`, releases every queued frame view, and flushes the
//! connection credit it still owes before the writer drains the queue.
//!
//! Frame layout, constants and the read-ahead reader come from `hio_h2`, so the
//! client and the server share one RFC 9113 implementation.

pub(crate) use hio_h2::{
  frame::{
    CODE_CALM, CODE_CANCEL, CODE_FRAME_SIZE, CODE_INTERNAL, CODE_NO_ERROR, CODE_PROTOCOL,
    CODE_REFUSED, FRAME_GOAWAY, FRAME_RST_STREAM, FrameReader, INITIAL_WINDOW, MAX_HEADER_BLOCK,
    PREFACE, SETTING_ENABLE_PUSH, SETTING_HEADER_TABLE, SETTING_INITIAL_WINDOW, frame_buf,
    goaway_payload, read_frame, setting_frame,
  },
  gate::Gate,
};
use hio_trait::{AsyncReadRent, AsyncWriteRentVec};

pub(crate) use self::head::{field_name, field_val};
pub use self::{conn::H2Conn, head::H2Head, stream::H2Stream};
use crate::error::ReqError;

mod conn;
mod head;
mod proto;
mod pump;
mod state;
mod stream;

/// Frame header announcing more bytes than this client accepts.
pub(crate) use hio_h2::mux::conn::TXT_FRAME_SIZE;

/// Header field list that is not a response head.
const TXT_BAD_HEAD: &str = "malformed response header list";
/// Connection that is already closed or failed.
const TXT_CLOSED: &str = "HTTP/2 connection is closed";
/// Connection that received `GOAWAY` refuses new streams.
const TXT_GOAWAY: &str = "HTTP/2 connection received GOAWAY";
/// Peer advertised `SETTINGS_MAX_CONCURRENT_STREAMS=0`.
const TXT_NO_STREAM: &str = "peer accepts no new streams";
/// `send_data` called after the local side already ended.
const TXT_LOCAL_END: &str = "stream already sent END_STREAM";
/// `send_data` resumed with a buffer that does not repeat the queued prefix.
const TXT_SEND_RESUME: &str = "body does not repeat the bytes already queued";
/// Response stream that ended before a head arrived.
const TXT_NO_HEAD: &str = "stream ended before a response head";
/// Transport failure reported to every stream of a broken connection.
const TXT_TRANSPORT: &str = "transport failure";
/// Peer closing the connection before every stream finished.
const TXT_LINK_EOF: &str = "connection closed by the peer";

/// Whether a pooled connection refused the request before its `HEADERS` left.
///
/// Both errors are raised by `try_start` before any request byte is queued, so
/// an idempotent request may replay on a fresh connection just as it does after
/// a stale-lease failure.
pub(crate) fn pre_dispatch_unusable(err: &ReqError) -> bool {
  matches!(err, ReqError::H2 { detail, .. } if *detail == TXT_GOAWAY || *detail == TXT_CLOSED)
}

/// Request head above the peer advertised `SETTINGS_MAX_HEADER_LIST_SIZE`.
const TXT_HEAD_LIMIT: &str = "request head exceeds the peer header list limit";

/// Full-duplex byte stream that can be split into owned halves.
///
/// The reader and writer tasks each own one half for their whole life, so the
/// multiplexer never needs a borrow across an await. A tuple of two halves and
/// every transport that provides its own owned split can implement this trait.
pub trait H2Io: Sized + 'static {
  /// Owned reading half.
  type Rx: AsyncReadRent + 'static;
  /// Owned writing half.
  type Tx: AsyncWriteRentVec + 'static;

  /// Splits the transport into its two owned halves.
  fn into_half(self) -> (Self::Rx, Self::Tx);
}

impl<R, W> H2Io for (R, W)
where
  R: AsyncReadRent + 'static,
  W: AsyncWriteRentVec + 'static,
{
  type Rx = R;
  type Tx = W;

  #[inline]
  fn into_half(self) -> (R, W) {
    self
  }
}
