//! Shared HTTP/1.1 framing and connection read state.
//!
//! `hio_req` (client) and `hio_srv` (server) parse the same wire grammar:
//! the vectorized control-byte scanner and RFC 9110 `tchar` token table from
//! `hio_http_base`, field-line splitting, the pre-read window and the chunked
//! transfer decoder. This crate owns the framing part of that security-sensitive
//! core so a rule change lands once and the two directions cannot drift apart.
//!
//! It also owns the connection state that follows a parsed head: [`H1Cfg`],
//! [`BodyMode`] and [`BodyReader`] keep the read window, the body framing, the
//! timeout and the retire/refill transitions in one place. The start line,
//! framing-field folding and the whole-body collection policy stay in each
//! protocol layer: a response keeps its status line and `Connection` fold,
//! while a request keeps its request line and `Host` check.
//!
//! Both directions share one incremental head scanner: [`HeadScan`] owns the
//! line cursor, the CRLF and blank-line checks, the field count and both
//! limits, while [`HeadLine`] supplies the start-line grammar, the framing-field
//! fold and the direction's error values.

mod body;
mod chunk;
mod error;
mod framing;
mod grammar;
mod header;
mod recv;
mod scan;
pub mod text;

pub use self::{
  body::{BodyMode, BodyReader, DEFAULT_MAX_HEAD_LEN, H1Cfg},
  chunk::parse_chunk_size,
  error::FrameErr,
  framing::{ContentLenPolicy, Framing, FramingErr},
  grammar::{
    Field, HeaderSpan, INLINE_SPAN_CNT, Span, TXT_BARE_LF, check_trailer, field_split, find_byte,
    find_colon, find_lf,
  },
  header::HeaderView,
  recv::Recv,
  scan::{HeadLine, HeadScan},
};
