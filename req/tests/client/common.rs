//! Shared mock clients, routing and HTTP/1.1 server fixtures.

use std::{
  io::ErrorKind,
  net::{IpAddr, Ipv4Addr, SocketAddr},
  rc::Rc,
  str::from_utf8,
};

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
#[cfg(feature = "compress")]
use hio_compress::{BuiltinCodec, Encoding, OneShotEncoder};
use hio_dns::{DnsCfg, Resolver};
use hio_exec::spawn_local;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{Client, ClientBuilder};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, IoError, IoResult};
use ihash::{HashMap, HashMapExt};

/// Largest slice one server read offers.
pub(super) const READ_CHUNK: usize = 4096;

/// Payload length of the file upload test.
#[cfg(miri)]
pub(super) const FILE_LEN: usize = 1024;
/// Payload length of the file upload test.
#[cfg(not(miri))]
pub(super) const FILE_LEN: usize = 96 * 1024;

/// Request count of the concurrent HTTP/2 test.
#[cfg(miri)]
pub(super) const H2_STREAM_CNT: usize = 4;
/// Request count of the concurrent HTTP/2 test.
#[cfg(not(miri))]
pub(super) const H2_STREAM_CNT: usize = 24;

/// Builds one client over the mock driver and the mock clock.
pub(super) fn build_client(driver: &Rc<MockDriver>) -> Rc<Client<MockDriver, MockDriver>> {
  let client = ClientBuilder::new(Rc::clone(driver))
    .with_clock(Rc::clone(driver))
    .with_max_redirect(5)
    .build()
    .expect("client");
  Rc::new(client)
}

/// Builds one client with an explicit resolver for `localhost`.
pub(super) fn build_localhost_client(
  driver: &Rc<MockDriver>,
  core: &NetCore<MockDriver>,
) -> Rc<Client<MockDriver, MockDriver>> {
  let mut map = HashMap::new();
  map.insert(
    "localhost".to_owned(),
    vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
  );
  let resolver = Resolver::new(core.clone(), DnsCfg::new().with_host_map(map));
  Rc::new(
    ClientBuilder::new(Rc::clone(driver))
      .with_clock(Rc::clone(driver))
      .with_resolver(resolver)
      .with_max_redirect(5)
      .build()
      .expect("client"),
  )
}

/// Returns the offset just past the first occurrence of `needle`.
pub(super) fn find_slice(raw: &[u8], needle: &[u8]) -> Option<usize> {
  raw.windows(needle.len()).position(|win| win == needle)
}

/// Reads more bytes into `buf`, returning `false` on a clean end of input.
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

/// Builds one HTTP/1.1 response.
pub(super) fn response(status: &str, body: &[u8]) -> Vec<u8> {
  let mut out = format!(
    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: text/plain\r\nX-Test: yes\r\n\r\n",
    body.len()
  )
  .into_bytes();
  out.extend_from_slice(body);
  out
}

/// Encodes `data` with one built-in codec.
#[cfg(feature = "compress")]
pub(super) fn encode(codec: BuiltinCodec, data: &[u8]) -> Vec<u8> {
  let mut enc = codec.one_shot().expect("encoder");
  let mut out = Vec::new();
  enc.compress_into(data, &mut out).expect("compress");
  out
}

/// Builds one HTTP/1.1 response carrying several `content-encoding` fields.
pub(super) fn response_enc_li(status: &str, enc_li: &[&str], body: &[u8]) -> Vec<u8> {
  let mut out = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len()).into_bytes();
  for enc in enc_li {
    out.extend_from_slice(format!("Content-Encoding: {enc}\r\n").as_bytes());
  }
  out.extend_from_slice(b"\r\n");
  out.extend_from_slice(body);
  out
}

/// The plaintext every compression route serves.
#[cfg(feature = "compress")]
pub(super) fn compress_plain() -> Vec<u8> {
  b"compressed response body over hio_req".repeat(32)
}

/// Encodes with one codec selected by an HTTP token.
#[cfg(feature = "compress")]
pub(super) fn coded(encoding: Encoding, data: &[u8]) -> Vec<u8> {
  encode(
    BuiltinCodec::for_encoding(encoding).expect("built-in codec"),
    data,
  )
}

/// Turns a single-segment zstd frame into one declaring a 16 MiB window.
#[cfg(feature = "compress")]
pub(super) fn zstd_big_window(data: &[u8]) -> Vec<u8> {
  let frame = coded(Encoding::Zstd, data);
  assert_eq!(frame[4] & 0x20, 0x20, "expected a single-segment frame");
  let fcs_size = match (frame[4] >> 6) & 0x03 {
    0 => 1,
    1 => 2,
    2 => 4,
    _ => 8,
  };
  let mut out = Vec::with_capacity(frame.len() + 1);
  out.extend_from_slice(&frame[..4]);
  out.push(frame[4] & !0x20);
  out.push(0x70);
  out.extend_from_slice(&frame[5 + fcs_size..]);
  out
}

/// A compression route response: the body and its `content-encoding` fields.
pub(super) type CodedRoute = (Vec<u8>, &'static [&'static str]);

/// Body and `content-encoding` fields of a compression route, or `None` when
/// the path is served by the plain router or this build has no codec.
///
/// The field list is kept as separate wire fields on purpose: RFC 9110 §5.3
/// lets a peer repeat `content-encoding`, and the client must merge them all.
pub(super) fn coded_route(method: &str, path: &str) -> Option<CodedRoute> {
  #[cfg(feature = "compress")]
  {
    if method != "GET" {
      return None;
    }
    match path {
      "/zstd" => Some((coded(Encoding::Zstd, &compress_plain()), &["zstd"])),
      "/br" => Some((coded(Encoding::Br, &compress_plain()), &["br"])),
      "/gzip" => Some((coded(Encoding::Gzip, &compress_plain()), &["gzip"])),
      // One field listing two codings.
      "/multi" => {
        let inner = coded(Encoding::Gzip, &compress_plain());
        Some((coded(Encoding::Zstd, &inner), &["gzip, zstd"]))
      }
      // Two fields with one coding each, in the same order as `/multi`.
      "/split" => {
        let inner = coded(Encoding::Gzip, &compress_plain());
        Some((coded(Encoding::Zstd, &inner), &["gzip", "zstd"]))
      }
      // A leading `identity` costs nothing and must be skipped.
      "/ident" => Some((
        coded(Encoding::Gzip, &compress_plain()),
        &["identity", "gzip"],
      )),
      // Past the two-coding cap: the client must refuse the whole chain.
      "/three" => Some((
        coded(Encoding::Br, &compress_plain()),
        &["gzip", "zstd", "br"],
      )),
      "/bad" => Some((b"not a gzip stream".to_vec(), &["gzip"])),
      "/bomb" => {
        let zeros = vec![0u8; 1024 * 1024];
        Some((coded(Encoding::Gzip, &zeros), &["gzip"]))
      }
      "/bigwin" => Some((zstd_big_window(&compress_plain()), &["zstd"])),
      _ => None,
    }
  }
  #[cfg(not(feature = "compress"))]
  {
    let _ = (method, path);
    None
  }
}

/// Test router shared by every HTTP/1.1 server.
pub(super) fn route(head: &[u8], body: &[u8]) -> Vec<u8> {
  let text = from_utf8(head).unwrap_or_default();
  let line = text.lines().next().unwrap_or_default();
  let mut part = line.split(' ');
  let method = part.next().unwrap_or_default();
  let path = part.next().unwrap_or("/");
  if let Some((coded, enc_li)) = coded_route(method, path) {
    return response_enc_li("200 OK", enc_li, &coded);
  }
  match (method, path) {
    ("GET", "/redir") => {
      b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n".to_vec()
    }
    (_, "/moved") => {
      b"HTTP/1.1 302 Found\r\nLocation: /echo-head\r\nContent-Length: 0\r\n\r\n".to_vec()
    }
    (_, "/moved303") => {
      b"HTTP/1.1 303 See Other\r\nLocation: /echo-head\r\nContent-Length: 0\r\n\r\n".to_vec()
    }
    (_, "/moved307") => {
      b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /echo-head\r\nContent-Length: 0\r\n\r\n"
        .to_vec()
    }
    ("GET", "/chain307") => {
      b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /chain2\r\nContent-Length: 0\r\n\r\n".to_vec()
    }
    ("GET", "/chain2") => {
      b"HTTP/1.1 307 Temporary Redirect\r\nLocation: /echo-head\r\nContent-Length: 0\r\n\r\n"
        .to_vec()
    }
    (_, "/echo-head") => {
      let mut out = head.to_vec();
      out.extend_from_slice(body);
      response("200 OK", &out)
    }
    ("GET", "/final") => response("200 OK", b"final"),
    ("GET", "/chunked") => {
      b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"
        .to_vec()
    }
    ("GET", "/redir-enc") => {
      b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Encoding: gzip\r\nContent-Length: 9\r\n\r\nnot gzip!"
        .to_vec()
    }
    ("HEAD", _) => b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n".to_vec(),
    ("GET", "/mirror") => response("200 OK", head),
    ("GET", _) => response("200 OK", b"ok"),
    _ => response("200 OK", body),
  }
}

/// Serves HTTP/1.1 keep-alive requests until the peer closes.
pub(super) async fn serve_h1<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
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
    let body = buf[head_end..head_end + len].to_vec();
    buf.drain(..head_end + len);
    let out = route(&head, &body);
    if stream
      .write_all(LocalBuf::copy_from_slice(&out))
      .await
      .0
      .is_err()
    {
      return;
    }
    let _ = stream.flush().await;
  }
}

/// Accept loop of one HTTP/1.1 listener.
pub(super) async fn accept_h1(listener: TcpListener<MockDriver>) {
  loop {
    let Ok((stream, _peer)) = listener.accept().await else {
      return;
    };
    drop(spawn_local(serve_h1(stream)));
  }
}

/// Binds a listener and spawns its accept loop.
pub(super) async fn listen_h1(core: &NetCore<MockDriver>) -> SocketAddr {
  let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
  let addr = listener.local_addr().expect("listener address");
  drop(spawn_local(accept_h1(listener)));
  addr
}
