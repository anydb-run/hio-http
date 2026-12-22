//! HTTP/1.1 protocol error text shared by the client and the server.
//!
//! Request and response folding live in their own crates, but the wire grammar
//! they enforce is one protocol: a malformed field, framing value or request
//! target reads the same on both sides. These strings are protocol vocabulary,
//! not backend error text, so they belong beside the grammar in `hio_http1`.

/// Text of a header name outside the token grammar.
pub const TXT_BAD_NAME: &str = "invalid header name";
/// Text of a control byte inside a header value.
pub const TXT_BAD_VALUE: &str = "control byte in a header value";
/// Text of a rejected request target.
pub const TXT_BAD_TARGET: &str = "invalid request target";
/// Text of a malformed `Content-Length`.
pub const TXT_BAD_CL: &str = "invalid Content-Length";
/// Text of a message carrying both `Content-Length` and `Transfer-Encoding`.
pub const TXT_CL_AND_TE: &str = "both Content-Length and Transfer-Encoding";
/// Text of a second `chunked` coding.
pub const TXT_DUP_CHUNKED: &str = "duplicate chunked coding";
/// Text of a transfer coding that is not `chunked`.
pub const TXT_TE_CODING: &str = "transfer coding other than chunked";
/// Text of a malformed `Connection` field.
pub const TXT_BAD_CONNECTION: &str = "invalid Connection field";
/// Text of an invalid `Transfer-Encoding` value.
pub const TXT_BAD_TE: &str = "invalid Transfer-Encoding";
