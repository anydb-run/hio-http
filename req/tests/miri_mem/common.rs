//! Shared mock client and HTTP/1 fixtures.

use std::{io::ErrorKind, rc::Rc, str::from_utf8};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_mock::MockDriver;
use hio_req::{Client, ClientBuilder};
use hio_trait::{AsyncReadRent, AsyncWriteRent, IoError, IoResult};

/// Largest slice one mock server reads per call.
const READ_CHUNK: usize = 4096;

/// Builds a client over the mock driver and its simulated clock.
pub(super) fn mock_client(driver: &Rc<MockDriver>) -> Client<MockDriver, MockDriver> {
  ClientBuilder::new(Rc::clone(driver))
    .with_clock(Rc::clone(driver))
    .build()
    .expect("mock client")
}

/// Returns the offset just past the first occurrence of `needle`.
fn find_slice(raw: &[u8], needle: &[u8]) -> Option<usize> {
  raw.windows(needle.len()).position(|win| win == needle)
}

/// Reads more bytes into `buf`, returning `false` at end of input.
pub(super) async fn fill<S: AsyncReadRent>(stream: &mut S, buf: &mut Vec<u8>) -> bool {
  let chunk = LocalBufMut::with_cap(READ_CHUNK);
  let (res, chunk) = stream.read(chunk).await;
  match res {
    Ok(0) => false,
    Ok(cnt) => {
      buf.extend_from_slice(&chunk.as_slice()[..cnt]);
      true
    }
    Err(_) => false,
  }
}

/// Reads one request head and returns its length.
pub(super) async fn read_head<S: AsyncReadRent>(
  stream: &mut S,
  buf: &mut Vec<u8>,
) -> IoResult<usize> {
  loop {
    if let Some(pos) = find_slice(buf, b"\r\n\r\n") {
      return Ok(pos + 4);
    }
    if !fill(stream, buf).await {
      return Err(IoError::from(ErrorKind::UnexpectedEof));
    }
  }
}

/// Parses the `content-length` field of one head.
pub(super) fn content_len(head: &[u8]) -> usize {
  for line in head.split(|&byte| byte == b'\n') {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let Some(colon) = line.iter().position(|&byte| byte == b':') else {
      continue;
    };
    if line[..colon].eq_ignore_ascii_case(b"content-length")
      && let Ok(text) = from_utf8(&line[colon + 1..])
    {
      return text.trim().parse().unwrap_or(0);
    }
  }
  0
}

/// Builds one fixed-length HTTP/1.1 response.
pub(super) fn h1_response(body: &[u8]) -> Vec<u8> {
  let mut out = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
  out.extend_from_slice(body);
  out
}

/// Server that answers one keep-alive request and then loops.
pub(super) async fn serve_keep_alive<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
  let mut buf = Vec::new();
  loop {
    let Ok(head_end) = read_head(&mut stream, &mut buf).await else {
      return;
    };
    let head = buf[..head_end].to_vec();
    let len = content_len(&head);
    while buf.len() < head_end + len {
      if !fill(&mut stream, &mut buf).await {
        return;
      }
    }
    buf.drain(..head_end + len);
    if stream
      .write_all(LocalBuf::copy_from_slice(&h1_response(b"ok")))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}
