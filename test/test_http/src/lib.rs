//! Shared HTTP/1.1 wire client and server fixture for integration tests.
//!
//! Only the wire code lives here: one response parser, one connection buffer
//! and one mock-fabric server harness.

use core::{mem, str::from_utf8, time::Duration};
use std::{net::SocketAddr, rc::Rc};

use hio_buf::{LocalBufMut, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_http_base::grammar::bodyless_status;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Router, Server, Service, SrvCfg};
use hio_tcp::{TcpListener, TcpStream};
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};

/// One response parsed from the wire.
#[derive(Debug)]
pub struct Resp {
  /// Numeric status.
  pub status: u16,
  /// Header fields in wire order.
  pub field_li: Vec<(String, String)>,
  /// Decoded body.
  pub body: Vec<u8>,
}

impl Resp {
  /// First value of a field, compared case-insensitively.
  pub fn header(&self, name: &str) -> Option<&str> {
    self
      .field_li
      .iter()
      .find(|(key, _)| key.eq_ignore_ascii_case(name))
      .map(|(_, val)| val.as_str())
  }

  /// Body decoded as UTF-8.
  pub fn text(&self) -> &str {
    from_utf8(&self.body).expect("UTF-8 body")
  }
}

/// Client connection with a persistent read buffer.
pub struct ClientConn<S> {
  /// Transport.
  io: S,
  /// Bytes received but not consumed.
  buf: Vec<u8>,
}

impl<S: AsyncReadRent + AsyncWriteRent> ClientConn<S> {
  /// Wraps a connected transport.
  pub fn new(io: S) -> Self {
    Self {
      io,
      buf: Vec::new(),
    }
  }

  /// Writes every byte of `data`.
  pub async fn send(&mut self, data: &[u8]) {
    let (res, _) = self.io.write_all(data.to_vec()).await;
    res.expect("client write");
  }

  /// Reads once into the buffer; returns `false` on end of input.
  async fn fill(&mut self) -> bool {
    let chunk = LocalBufMut::with_cap(8192);
    let (res, back) = self.io.read(chunk).await;
    match res {
      Ok(0) => false,
      Ok(cnt) => {
        self.buf.extend_from_slice(&back.as_slice()[..cnt]);
        true
      }
      Err(err) => panic!("client read: {err}"),
    }
  }

  /// Ensures at least `need` unconsumed bytes are buffered.
  async fn ensure(&mut self, need: usize) {
    while self.buf.len() < need && self.fill().await {}
  }

  /// Offset of `needle` inside the buffer.
  fn find(&self, needle: &[u8]) -> Option<usize> {
    self
      .buf
      .windows(needle.len())
      .position(|window| window == needle)
  }

  /// Removes the first `cnt` bytes.
  fn consume(&mut self, cnt: usize) {
    self.buf.drain(..cnt);
  }

  /// Parses one response.
  pub async fn recv_response(&mut self) -> Resp {
    let head_end = self.head_end().await;
    let head = from_utf8(&self.buf[..head_end]).expect("response head is UTF-8");
    let mut line_li = head.split("\r\n");
    let status_line = line_li.next().expect("status line");
    let status = status_line
      .split(' ')
      .nth(1)
      .expect("status code")
      .parse::<u16>()
      .expect("numeric status");
    let mut field_li = Vec::new();
    for line in line_li {
      if line.is_empty() {
        continue;
      }
      let (name, val) = line.split_once(':').expect("header field");
      field_li.push((name.to_owned(), val.trim().to_owned()));
    }
    self.consume(head_end);
    let out = Resp {
      status,
      field_li,
      body: Vec::new(),
    };
    // A bodyless status carries neither chunked framing nor a length.
    if bodyless_status(status) {
      return out;
    }
    let chunked = out.field_li.iter().any(|(name, val)| {
      name.eq_ignore_ascii_case("transfer-encoding") && val.eq_ignore_ascii_case("chunked")
    });
    if chunked {
      let body = self.recv_chunked().await;
      return Resp { body, ..out };
    }
    let Some(len) = out
      .header("content-length")
      .map(|val| val.parse::<usize>().expect("numeric content length"))
    else {
      return Resp {
        body: self.recv_to_eof().await,
        ..out
      };
    };
    self.ensure(len).await;
    let body = self.buf[..len].to_vec();
    self.consume(len);
    Resp { body, ..out }
  }

  /// Reads one response head without consuming it.
  pub async fn recv_head(&mut self) -> &[u8] {
    let end = self.head_end().await;
    &self.buf[..end]
  }

  /// Ensures a complete response head is buffered and returns its end offset.
  async fn head_end(&mut self) -> usize {
    loop {
      if let Some(end) = self.find(b"\r\n\r\n") {
        return end + 4;
      }
      assert!(
        self.fill().await,
        "connection closed inside a response head"
      );
    }
  }

  /// Decodes a chunked body.
  async fn recv_chunked(&mut self) -> Vec<u8> {
    let mut body = Vec::new();
    loop {
      let line_end = loop {
        if let Some(end) = self.find(b"\r\n") {
          break end;
        }
        assert!(self.fill().await, "connection closed inside a chunk size");
      };
      let size_text = from_utf8(&self.buf[..line_end]).expect("chunk size is ASCII");
      let size = usize::from_str_radix(size_text.trim(), 16).expect("hex chunk size");
      self.consume(line_end + 2);
      if size == 0 {
        self.ensure(2).await;
        assert_eq!(&self.buf[..2], b"\r\n", "terminating chunk");
        self.consume(2);
        return body;
      }
      self.ensure(size + 2).await;
      body.extend_from_slice(&self.buf[..size]);
      assert_eq!(&self.buf[size..size + 2], b"\r\n", "chunk terminator");
      self.consume(size + 2);
    }
  }

  /// Reads every remaining byte.
  async fn recv_to_eof(&mut self) -> Vec<u8> {
    while self.fill().await {}
    mem::take(&mut self.buf)
  }
}

/// Wildcard loopback address of the mock fabric.
fn any_addr() -> SocketAddr {
  "127.0.0.1:0".parse().expect("loopback address")
}

/// Binds a listener and returns it with its concrete address.
pub fn listen(driver: &Rc<MockDriver>) -> (TcpListener<MockDriver>, SocketAddr) {
  let listener = TcpListener::bind(NetCore::new(Rc::clone(driver)), any_addr()).expect("bind");
  let addr = listener.local_addr().expect("local address");
  (listener, addr)
}

/// Connects a mock client to `addr`.
pub async fn connect(
  driver: &Rc<MockDriver>,
  addr: SocketAddr,
) -> ClientConn<TcpStream<MockDriver>> {
  let stream = TcpStream::connect(NetCore::new(Rc::clone(driver)), addr)
    .await
    .expect("client connect");
  ClientConn::new(stream)
}

/// Builds one request with an explicit host, extra fields and body.
pub fn request(
  method: &str,
  path: &str,
  host: &str,
  field_li: &[(&str, &str)],
  body: &[u8],
) -> Vec<u8> {
  let mut out = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
  for (name, val) in field_li {
    out.push_str(&format!("{name}: {val}\r\n"));
  }
  out.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
  let mut out = out.into_bytes();
  out.extend_from_slice(body);
  out
}

/// Serves one app, sends one request and returns the response.
pub async fn request_once<C>(driver: &Rc<MockDriver>, app: Router<(), C>, req: &[u8]) -> Resp
where
  C: Service<()> + 'static,
{
  let (listener, addr) = listen(driver);
  let flag = ShutdownFlag::new();
  let srv = Server::with_listener(listener)
    .cfg(SrvCfg::new().with_drain_timeout(Duration::from_millis(50)))
    .with_shutdown_flag(flag);
  let task = spawn_local(async move { srv.serve(app).await });
  let stream = TcpStream::connect(NetCore::new(Rc::clone(driver)), addr)
    .await
    .expect("client connect");
  let mut client = ClientConn::new(stream);
  client.send(req).await;
  let resp = client.recv_response().await;
  drop(client);
  drop(task);
  resp
}

/// Runs one app through a fresh driver and executor.
pub fn run_once<C>(app: Router<(), C>, req: &[u8]) -> Resp
where
  C: Service<()> + 'static,
{
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move { request_once(&driver, app, req).await })
}
