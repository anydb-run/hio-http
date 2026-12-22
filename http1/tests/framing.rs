//! Shared framing-field fold used by the HTTP/1.1 client and server.

use hio_http1::{ContentLenPolicy, Framing, FramingErr, parse_chunk_size};

#[test]
fn content_length_merge_accepts_equal_and_rejects_conflict() {
  let mut framing = Framing::default();
  framing
    .fold_content_len(b"12", ContentLenPolicy::MergeEqual)
    .unwrap();
  framing
    .fold_content_len(b"12", ContentLenPolicy::MergeEqual)
    .unwrap();
  assert_eq!(framing.content_len(), Some(12));
  assert_eq!(
    framing.fold_content_len(b"13", ContentLenPolicy::MergeEqual),
    Err(FramingErr::ContentLenMismatch)
  );
  assert_eq!(
    framing.fold_content_len(b"x", ContentLenPolicy::MergeEqual),
    Err(FramingErr::BadContentLen)
  );
}

#[test]
fn content_length_reject_mode_refuses_every_repeat() {
  let mut framing = Framing::default();
  framing
    .fold_content_len(b"12", ContentLenPolicy::Reject)
    .unwrap();
  assert_eq!(
    framing.fold_content_len(b"12", ContentLenPolicy::Reject),
    Err(FramingErr::DuplicateContentLen)
  );
}

#[test]
fn transfer_encoding_client_keeps_unknown_coding_before_chunked() {
  let mut framing = Framing::default();
  framing
    .fold_transfer_encoding(b"gzip, chunked", true)
    .unwrap();
  assert!(framing.te_present());
  assert!(framing.te_chunked());
  assert!(framing.te_other());
  assert!(!framing.has_cl_te_conflict());
}

#[test]
fn transfer_encoding_rejects_coding_after_chunked_and_duplicates() {
  let mut framing = Framing::default();
  assert_eq!(
    framing.fold_transfer_encoding(b"chunked, gzip", true),
    Err(FramingErr::BadTransferEncoding)
  );
  let mut framing = Framing::default();
  assert_eq!(
    framing.fold_transfer_encoding(b"chunked, chunked", true),
    Err(FramingErr::DuplicateChunked)
  );
  let mut framing = Framing::default();
  assert_eq!(
    framing.fold_transfer_encoding(b"chunked\r", true),
    Err(FramingErr::BadTransferEncoding)
  );
}

#[test]
fn transfer_encoding_server_rejects_every_unknown_coding() {
  let mut framing = Framing::default();
  assert_eq!(
    framing.fold_transfer_encoding(b"gzip", false),
    Err(FramingErr::UnsupportedCoding)
  );
  let mut framing = Framing::default();
  framing
    .fold_transfer_encoding(b"gzip, chunked", false)
    .unwrap_err();
  let mut framing = Framing::default();
  framing.fold_transfer_encoding(b"chunked", false).unwrap();
  assert!(framing.te_chunked());
  assert!(!framing.te_other());
}

#[test]
fn connection_tokens_and_keep_alive_match_both_versions() {
  let mut framing = Framing::default();
  framing.fold_connection(b"Close, Keep-Alive").unwrap();
  assert!(!framing.keep_alive(true));
  assert!(!framing.keep_alive(false));

  let mut framing = Framing::default();
  framing.fold_connection(b"keep-alive").unwrap();
  assert!(framing.keep_alive(true));
  assert!(framing.keep_alive(false));

  let mut framing = Framing::default();
  assert_eq!(
    framing.fold_connection(b"close,"),
    Err(FramingErr::BadConnection)
  );
}

#[test]
fn content_length_and_transfer_encoding_conflict() {
  let mut framing = Framing::default();
  framing
    .fold_content_len(b"0", ContentLenPolicy::Reject)
    .unwrap();
  framing.fold_transfer_encoding(b"chunked", false).unwrap();
  assert!(framing.has_cl_te_conflict());
}

#[test]
fn chunk_size_parses_hex_and_optional_ext() {
  assert_eq!(parse_chunk_size(b"1a;ext=1").ok(), Some(0x1a));
  assert!(parse_chunk_size(b"").is_err());
}
