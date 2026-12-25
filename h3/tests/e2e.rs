//! HTTP/3 request, streaming, cancellation and GOAWAY over real loopback UDP.

use std::{
  cell::{Cell, RefCell},
  future::Future,
  net::SocketAddr,
  rc::Rc,
  sync::Arc,
  time::{Duration, Instant},
};

use hio_buf::LocalBuf;
use hio_exec::{Executor, join, sleep, spawn_local, timeout};
use hio_h3::{
  CANCEL_PUSH, DATA, Error as H3Error, GOAWAY, H3ClientConn, H3ConnCfg, H3ServerConn, HEADERS,
  HeaderField, MAX_PUSH_ID, PUSH_PROMISE, RequestHead, ResponseHead, SETTINGS, code,
};
#[cfg(target_os = "linux")]
use hio_linux::{LinuxDriver as PlatDriver, LinuxWake as PlatWake};
#[cfg(target_os = "macos")]
use hio_mac::{MacDriver as PlatDriver, MacWake as PlatWake};
use hio_net::NetCore;
use hio_quic::{
  ClientCfg, Endpoint, EndpointCfg, Error as QuicError, ServerCfg, crypto::provider, varint,
};
use hio_quic_dcid::DcidRoute;
use hio_signal::ShutdownFlag;
use hio_trait::{DriverCfg, IoResult};
use hio_udp::UdpSock;

thread_local! {
  static CURRENT_NET: RefCell<Option<NetCore<PlatDriver>>> = const { RefCell::new(None) };
}

struct NetGuard(Option<NetCore<PlatDriver>>);

impl Drop for NetGuard {
  fn drop(&mut self) {
    let prev = self.0.take();
    CURRENT_NET.with(|slot| {
      *slot.borrow_mut() = prev;
    });
  }
}

struct Runtime {
  driver: Rc<PlatDriver>,
  _wake: PlatWake,
}

impl Runtime {
  fn new() -> IoResult<Self> {
    let (driver, wake) = PlatDriver::new(&DriverCfg::new())?;
    Ok(Self {
      driver,
      _wake: wake,
    })
  }

  fn block_on<F: Future>(&self, fut: F) -> F::Output {
    let core = NetCore::new(Rc::clone(&self.driver));
    let prev = CURRENT_NET.with(|slot| slot.borrow_mut().replace(core));
    let _guard = NetGuard(prev);
    Executor::new(Rc::clone(&self.driver)).block_on(fut)
  }
}

fn current_net_core() -> NetCore<PlatDriver> {
  CURRENT_NET.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .expect("current_net_core called outside Runtime::block_on")
      .clone()
  })
}
use itoa::Buffer;
use rustls::{
  ClientConfig, RootCertStore, ServerConfig,
  pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

/// Server name carried by the generated certificate.
const SERVER_NAME: &str = "localhost";

/// ALPN protocol both endpoints negotiate.
const ALPN: &[u8] = hio_h3::ALPN_H3;

/// Loopback address on an ephemeral port.
fn any_addr() -> SocketAddr {
  "127.0.0.1:0".parse().expect("loopback address")
}

/// Builds a self-signed client/server pair.
#[expect(
  clippy::disallowed_types,
  reason = "rustls QUIC configuration is shared through Arc"
)]
fn tls_pair() -> (Arc<ClientConfig>, Arc<ServerConfig>) {
  let cert_der = CertificateDer::from(hio_fixture::LOCALHOST_CERT_DER);
  let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(hio_fixture::KEY_DER));
  let mut root = RootCertStore::empty();
  root.add(cert_der.clone()).expect("trust anchor");
  let mut client = ClientConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_root_certificates(root)
    .with_no_client_auth();
  client.alpn_protocols = vec![ALPN.to_vec()];
  let mut server = ServerConfig::builder_with_provider(Arc::new(provider()))
    .with_safe_default_protocol_versions()
    .expect("safe protocol versions")
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key)
    .expect("server configuration");
  server.alpn_protocols = vec![ALPN.to_vec()];
  (Arc::new(client), Arc::new(server))
}

/// Server and client endpoints plus their event-loop tasks.
struct Rig {
  /// Server endpoint.
  server: Rc<Endpoint<PlatDriver>>,
  /// Client endpoint.
  client: Rc<Endpoint<PlatDriver>>,
  /// Address the client dials.
  addr: SocketAddr,
  /// Server shutdown latch.
  server_flag: ShutdownFlag,
  /// Client shutdown latch.
  client_flag: ShutdownFlag,
}

impl Rig {
  /// Builds both endpoints and starts their loops.
  fn new() -> Self {
    let (client_tls, server_tls) = tls_pair();
    let server = Rc::new(
      Endpoint::server(
        UdpSock::bind(current_net_core(), any_addr()).expect("server socket"),
        ServerCfg {
          cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
          tls: server_tls,
        },
      )
      .expect("server endpoint"),
    );
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), any_addr()).expect("client socket"),
        ClientCfg {
          cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
          tls: client_tls,
        },
      )
      .expect("client endpoint"),
    );
    let addr = server.local_addr().expect("server address");
    let server_flag = ShutdownFlag::new();
    let client_flag = ShutdownFlag::new();
    for (endpoint, flag) in [
      (Rc::clone(&server), server_flag.clone()),
      (Rc::clone(&client), client_flag.clone()),
    ] {
      spawn_local(async move {
        let _ = endpoint.run(&flag).await;
      })
      .detach();
    }
    Self {
      server,
      client,
      addr,
      server_flag,
      client_flag,
    }
  }

  /// Completes one QUIC handshake.
  async fn connect(&self) -> (hio_quic::QuicConn, hio_quic::QuicConn) {
    let pair = timeout(
      Duration::from_secs(10),
      join(
        self.server.accept(),
        self.client.connect(self.addr, SERVER_NAME),
      ),
    )
    .await
    .expect("handshake timed out");
    (
      pair.0.expect("server handshake"),
      pair.1.expect("client handshake"),
    )
  }
}

/// Builds a request head.
fn request_head(path: &str, extra: &[(&str, &str)]) -> RequestHead {
  RequestHead {
    method: LocalBuf::from_static(b"POST"),
    scheme: Some(LocalBuf::from_static(b"https")),
    authority: Some(LocalBuf::from_static(SERVER_NAME.as_bytes())),
    path: Some(LocalBuf::copy_from_slice(path.as_bytes())),
    field_li: extra
      .iter()
      .map(|(name, value)| HeaderField::new(name.as_bytes().to_vec(), value.as_bytes().to_vec()))
      .collect(),
    content_length: None,
  }
}

#[test]
fn informational_heads_are_capped() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    for (info_cnt, expect_ok) in [(8_usize, true), (9, false)] {
      let rig = Rig::new();
      let (mut server, client) = h3_pair(&rig).await;
      let client_task = spawn_local(async move {
        let mut reader = client
          .open_request(request_head("/info", &[]), b"")
          .await
          .expect("open request");
        reader.recv_head().await.map(|(status, _)| status)
      });
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1024).await;
      for _ in 0..info_cnt {
        writer
          .write_head(ResponseHead::new(103), false)
          .await
          .expect("informational head");
      }
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("final head");

      let res = client_task.await.expect("client task");
      if expect_ok {
        assert_eq!(res.expect("final response"), 200);
      } else {
        let err = res.expect_err("an info flood must fail");
        assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));
        assert!(!err.is_connection(), "the stream alone must be reset");
      }

      rig.client_flag.set();
      rig.server_flag.set();
    }
  });
}

#[test]
fn request_response_and_dynamic_compression() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      for _ in 0..3 {
        let Ok(Some(req)) = server_h3.accept_request().await else {
          break;
        };
        let (head, mut body, writer) = req.into_part();
        let path = head.path_str().to_string();
        let data = body.read_all(1 << 20).await.expect("request body");
        let mut num = Buffer::new();
        let resp = ResponseHead::new(200)
          .header("x-path", path.into_bytes())
          .header("x-len", num.format(data.len()).as_bytes().to_vec());
        writer.write_head(resp, false).await.expect("response head");
        writer
          .write_chunk(&data, true)
          .await
          .expect("response body");
      }
    });

    for idx in 0..3_u8 {
      let body = vec![b'a' + idx; 128 * 1024];
      let resp = client_h3
        .request(
          request_head("/echo", &[("x-trace", "repeated-value")]),
          &body,
        )
        .await
        .expect("response");
      assert_eq!(resp.status, 200);
      assert_eq!(resp.body, body);
      let path = resp
        .header_li
        .iter()
        .find(|field| field.name.as_slice() == b"x-path")
        .map(|field| field.value.as_slice());
      assert_eq!(path, Some(b"/echo".as_slice()));
    }
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn zero_chunk_size_returns_none_without_panicking() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1024).await;
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("head");
      writer.write_chunk(b"abc", true).await.expect("body");
    });
    let mut reader = client
      .open_request(request_head("/zero", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    assert!(
      reader
        .next_chunk(0)
        .await
        .expect("zero chunk size must not error")
        .is_none()
    );
    assert_eq!(
      reader
        .next_chunk(1024)
        .await
        .expect("body after zero-size read")
        .as_deref(),
      Some(b"abc".as_slice())
    );
    server_task.await.expect("server task");
  });
}

#[test]
fn connection_specific_response_fields_are_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      let mut rejected_li = Vec::new();
      for _ in 0..5 {
        let Ok(Some(req)) = server_h3.accept_request().await else {
          break;
        };
        let (head, mut body, writer) = req.into_part();
        let _ = body.read_all(1 << 20).await;
        let resp = match head.path_str() {
          "/conn" => ResponseHead::new(200).header("connection", b"close".to_vec()),
          "/te" => ResponseHead::new(200).header("te", b"trailers".to_vec()),
          "/upper" => ResponseHead::new(200).header("X-Upper", b"1".to_vec()),
          "/status" => ResponseHead::new(700),
          _ => ResponseHead::new(200)
            .header("set-cookie", b"a=b".to_vec())
            .header("content-type", b"text/plain".to_vec())
            .header("x-ok", b"1".to_vec()),
        };
        rejected_li.push(writer.write_head(resp, true).await.is_err());
      }
      rejected_li
    });

    for path in ["/conn", "/te", "/upper", "/status"] {
      assert!(
        client_h3
          .request(request_head(path, &[]), b"")
          .await
          .is_err(),
        "{path} must be rejected before the field reaches the wire"
      );
    }
    let ok = client_h3
      .request(request_head("/ok", &[]), b"")
      .await
      .expect("ordinary response field");
    assert_eq!(ok.status, 200);
    let set_cookie = ok
      .header_li
      .iter()
      .find(|field| field.name.as_slice() == b"set-cookie")
      .map(|field| field.value.as_slice());
    assert_eq!(set_cookie, Some(b"a=b".as_slice()));
    assert_eq!(
      server_task.await.expect("server task"),
      [true, true, true, true, false]
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn response_oversized_for_peer_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let client_cfg = H3ConnCfg {
      max_head_len: 64,
      ..H3ConnCfg::default()
    };
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, H3ConnCfg::default()),
      H3ClientConn::connect(client_conn, client_cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");

    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_head, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      let resp = ResponseHead::new(200).header("x-test", vec![b'v'; 64]);
      assert!(
        writer.write_head(resp, true).await.is_err(),
        "a field section above the peer limit must not be encoded"
      );
    });
    let result = client_h3.request(request_head("/big", &[]), b"").await;
    assert!(
      result.is_err(),
      "the peer must observe the reset, got {result:?}"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_stop_sending_wakes_the_server_writer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");
    let cancelled = Rc::new(Cell::new(false));

    let server_cancel = Rc::clone(&cancelled);
    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("response head");
      writer.write_data(b"first").await.expect("first chunk");
      let stop = writer.stopped();
      let result = timeout(Duration::from_secs(5), stop).await;
      if let Ok(Ok(_)) = result {
        server_cancel.set(true);
      }
    });

    let mut reader = client_h3
      .open_request(request_head("/stream", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("response head");
    assert_eq!(status, 200);
    let chunk = reader
      .next_chunk(1024)
      .await
      .expect("first chunk")
      .expect("chunk present");
    assert_eq!(chunk, b"first");
    reader
      .cancel(code::H3_REQUEST_CANCELLED)
      .expect("cancel response");
    server_task.await.expect("server task");
    assert!(
      cancelled.get(),
      "server writer did not observe STOP_SENDING"
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn dropped_response_reader_stops_the_server_writer() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_h3, client_h3) = h3_pair(&rig).await;
    let mut server_h3 = server_h3;
    let stopped = Rc::new(Cell::new(false));

    let server_stopped = Rc::clone(&stopped);
    let server_task = spawn_local(async move {
      let req = accept_one(&mut server_h3).await;
      let (_, _body, writer) = req.into_part();
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("response head");
      writer.write_data(b"first").await.expect("first chunk");
      let observed = timeout(Duration::from_secs(5), writer.stopped()).await;
      server_stopped.set(matches!(
        observed,
        Ok(Ok(code)) if code == code::H3_REQUEST_CANCELLED
      ));

      // The same connection must stay usable after the abandoned stream.
      let req = accept_one(&mut server_h3).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("second response head");
    });

    let mut reader = client_h3
      .open_request(request_head("/stream", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("response head");
    assert_eq!(status, 200);
    assert_eq!(
      reader.next_chunk(1024).await.expect("chunk").as_deref(),
      Some(&b"first"[..])
    );
    // Dropping the reader without `cancel` must send STOP_SENDING itself.
    drop(reader);

    // The same connection must stay usable after the abandoned stream.
    let resp = client_h3
      .request(request_head("/again", &[]), b"")
      .await
      .expect("second request");
    assert_eq!(resp.status, 200);

    server_task.await.expect("server task");
    assert!(
      stopped.get(),
      "the server writer did not observe STOP_SENDING after the drop"
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn dropped_request_body_stops_the_client_sender() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server_h3, client_h3) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server_h3).await;
      let (_, body, _writer) = req.into_part();
      // Abandoning the body must stop the peer before it fills the windows.
      drop(body);
      sleep(Duration::from_secs(2)).await;
    });

    let body = vec![7_u8; 2 * 1024 * 1024];
    let result = timeout(
      Duration::from_secs(5),
      client_h3.request(request_head("/big", &[]), &body),
    )
    .await
    .expect("request must not hang");
    assert!(
      matches!(
        result,
        Err(H3Error::Quic(QuicError::StreamStop(code))) if code == code::H3_REQUEST_CANCELLED
      ),
      "expected a STOP_SENDING failure, got {result:?}"
    );

    server_task.await.expect("server task");
    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn invalid_goaway_preserves_the_next_send() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    for limit in [4, varint::MAX - 3] {
      let rig = Rig::new();
      let (mut server, client) = h3_pair(&rig).await;
      for id in [1, 2, 3, 1_u64 << 62] {
        let err = server.goaway_with(id).await.expect_err("invalid stream id");
        assert_eq!(err.code(), Some(code::H3_ID_ERROR));
      }
      // Complete a round trip before checking that the peer saw no GOAWAY.
      let mut reader = client
        .open_request(request_head("/", &[]), b"")
        .await
        .expect("request");
      let (_, _body, writer) = accept_one(&mut server).await.into_part();
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("response");
      assert_eq!(reader.recv_head().await.expect("head").0, 200);
      assert_eq!(client.goaway_id(), None);

      server.goaway_with(limit).await.expect("valid GOAWAY");
      timeout(Duration::from_secs(5), async {
        while client.goaway_id().is_none() {
          sleep(Duration::from_millis(5)).await;
        }
      })
      .await
      .expect("GOAWAY timeout");
      assert_eq!(client.goaway_id(), Some(limit));
      rig.client_flag.set();
      rig.server_flag.set();
    }
  });
}

#[test]
fn goaway_keeps_an_accepted_stream_running() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let cfg = H3ConnCfg::default();
    let (server_h3, client_h3) = join(
      H3ServerConn::accept(server_conn, cfg),
      H3ClientConn::connect(client_conn, cfg),
    )
    .await;
    let mut server_h3 = server_h3.expect("server h3");
    let client_h3 = client_h3.expect("client h3");
    let accepted = Rc::new(Cell::new(None));
    let accepted_task = Rc::clone(&accepted);

    let server_task = spawn_local(async move {
      let Ok(Some(req)) = server_h3.accept_request().await else {
        return;
      };
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      accepted_task.set(server_h3.accepted_max());
      server_h3.goaway().await.expect("goaway");
      writer
        .write_head(ResponseHead::new(200), false)
        .await
        .expect("head");
      for _ in 0..4 {
        writer.write_data(b"chunk").await.expect("chunk");
        sleep(Duration::from_millis(10)).await;
      }
      writer.finish().expect("finish");
    });

    let mut reader = client_h3
      .open_request(request_head("/long", &[]), b"")
      .await
      .expect("open request");
    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    let body = reader.read_all(1 << 20).await.expect("body");
    assert_eq!(body, b"chunkchunkchunkchunk");
    assert_eq!(accepted.get(), Some(0), "server accepted no stream");
    for _ in 0..50 {
      if client_h3.goaway_id().is_some() {
        break;
      }
      sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
      client_h3.goaway_id(),
      Some(4),
      "GOAWAY must name the first refused stream"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

/// Completes the HTTP/3 layer over a fresh QUIC pair.
async fn h3_pair(rig: &Rig) -> (H3ServerConn, H3ClientConn) {
  let (server_conn, client_conn) = rig.connect().await;
  let cfg = H3ConnCfg::default();
  let (server, client) = join(
    H3ServerConn::accept(server_conn, cfg),
    H3ClientConn::connect(client_conn, cfg),
  )
  .await;
  (server.expect("server h3"), client.expect("client h3"))
}

/// Waits for one decoded request.
async fn accept_one(server: &mut H3ServerConn) -> hio_h3::H3Request {
  timeout(Duration::from_secs(5), server.accept_request())
    .await
    .expect("accept timeout")
    .expect("accept")
    .expect("request")
}

/// Waits for the connection error `server` must report.
async fn expect_connection_error(server: &mut H3ServerConn) -> hio_h3::Error {
  timeout(Duration::from_secs(5), server.accept_request())
    .await
    .expect("connection-error timeout")
    .err()
    .expect("connection must fail")
}

/// Waits for the client connection to close with `want`.
async fn expect_close_code(client: &H3ClientConn, want: u64) {
  for _ in 0..200 {
    if let Some((_, err_code, reason)) = client.conn().close_reason() {
      assert_eq!(err_code, want, "{reason}");
      return;
    }
    sleep(Duration::from_millis(10)).await;
  }
  panic!("connection did not close");
}

/// Appends one QUIC variable-length integer.
fn put_varint(out: &mut Vec<u8>, val: u64) {
  if val < 1 << 6 {
    out.push(val as u8);
  } else if val < 1 << 14 {
    out.extend_from_slice(&((val as u16) | 0x4000).to_be_bytes());
  } else if val < 1 << 30 {
    out.extend_from_slice(&((val as u32) | 0x8000_0000).to_be_bytes());
  } else {
    out.extend_from_slice(&(val | 0xc000_0000_0000_0000).to_be_bytes());
  }
}

/// Appends one QPACK prefixed integer.
fn put_qpack_int(out: &mut Vec<u8>, val: u64, prefix: u8, first: u8) {
  let mask = (1_u16 << prefix) - 1;
  if val < u64::from(mask) {
    out.push(first | val as u8);
    return;
  }
  out.push(first | mask as u8);
  let mut rest = val - u64::from(mask);
  while rest >= 128 {
    out.push((rest as u8 & 0x7f) | 0x80);
    rest >>= 7;
  }
  out.push(rest as u8);
}

/// Appends one frame.
fn put_frame(out: &mut Vec<u8>, ty: u64, payload: &[u8]) {
  put_varint(out, ty);
  put_varint(out, payload.len() as u64);
  out.extend_from_slice(payload);
}

/// One literal name and value pair.
type FieldPair<'a> = (&'a [u8], &'a [u8]);

/// Builds a QPACK field section with literal names and no dynamic reference.
fn field_section(field_li: &[FieldPair<'_>]) -> Vec<u8> {
  let mut out = vec![0, 0];
  for (name, value) in field_li {
    put_qpack_int(&mut out, name.len() as u64, 3, 0x20);
    out.extend_from_slice(name);
    put_qpack_int(&mut out, value.len() as u64, 7, 0x00);
    out.extend_from_slice(value);
  }
  out
}

/// Builds a minimal GET request head for `path`.
fn request_section(path: &str) -> Vec<u8> {
  field_section(&[
    (b":method".as_slice(), b"GET".as_slice()),
    (b":scheme".as_slice(), b"https".as_slice()),
    (b":path".as_slice(), path.as_bytes()),
    (b":authority".as_slice(), SERVER_NAME.as_bytes()),
  ])
}

#[test]
fn grease_frame_before_headers_is_skipped() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, 0x21, b"grease");
    put_frame(&mut out, HEADERS, &request_section("/grease"));
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/grease");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn data_before_headers_is_a_connection_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, DATA, b"x");
    put_frame(&mut out, HEADERS, &request_section("/late"));
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_FRAME_UNEXPECTED));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn first_control_frame_must_be_setting() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, DATA, b"");
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_MISSING_SETTINGS));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn duplicate_control_stream_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    for _ in 0..2 {
      let ctrl = client_conn.open_uni().await.expect("control stream");
      let mut out = vec![0];
      put_frame(&mut out, SETTINGS, b"");
      ctrl.send(&out).await.expect("control bytes");
      // Keep both streams open so the duplicate detection, not an early end of
      // the critical stream, must fail the connection.
    }

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_STREAM_CREATION_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn request_trailer_follows_the_body() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/trailer"));
    put_frame(&mut out, DATA, b"abc");
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[(b"x-trailer".as_slice(), b"value".as_slice())]),
    );
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let data = body.read_all(1024).await.expect("request body");
    assert_eq!(data, b"abc");
    assert_eq!(body.trailer_li()[0].name.as_slice(), b"x-trailer");
    assert_eq!(body.trailer_li()[0].value.as_slice(), b"value");
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn body_shorter_than_content_length_is_a_message_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[
        (b":method".as_slice(), b"POST".as_slice()),
        (b":scheme".as_slice(), b"https".as_slice()),
        (b":path".as_slice(), b"/short".as_slice()),
        (b":authority".as_slice(), SERVER_NAME.as_bytes()),
        (b"content-length".as_slice(), b"10".as_slice()),
      ]),
    );
    put_frame(&mut out, DATA, b"12345");
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let err = body.read_all(1024).await.expect_err("short body");
    assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));
    let _ = writer.reset(code::H3_MESSAGE_ERROR);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn goaway_payload_must_encode_exactly_one_identifier() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[0, 0]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_FRAME_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn goaway_identifier_must_not_increase() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[4]);
    put_frame(&mut out, GOAWAY, &[8]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn stream_reset_does_not_close_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    // A request that the client abandons must only end its own stream.
    let doomed = client.conn().open_bidi().await.expect("doomed stream");
    doomed.send(&[HEADERS as u8]).await.expect("partial frame");
    doomed
      .reset(code::H3_REQUEST_CANCELLED)
      .expect("stream reset");

    let client_task = spawn_local(async move {
      client
        .request(request_head("/after-reset", &[]), b"")
        .await
        .expect("response")
    });
    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/after-reset");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn critical_encoder_stream_reset_fails_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");

    // Peer SETTINGS on the control stream, so a request head can decode.
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("control bytes");
    for _ in 0..200 {
      if server.peer_setting().is_some() {
        break;
      }
      sleep(Duration::from_millis(5)).await;
    }
    assert!(
      server.peer_setting().is_some(),
      "peer SETTINGS never arrived"
    );

    // A head that references an insert the encoder stream has not sent blocks
    // in `decode_block` until the critical stream fails.
    let stream = client_conn.open_bidi().await.expect("request stream");
    let mut block = Vec::new();
    put_qpack_int(&mut block, 2, 8, 0x00);
    put_qpack_int(&mut block, 0, 7, 0x00);
    let mut request = Vec::new();
    put_frame(&mut request, HEADERS, &block);
    stream.send(&request).await.expect("blocked request");

    let encoder = client_conn.open_uni().await.expect("encoder stream");
    encoder.send(&[2]).await.expect("encoder stream type");
    sleep(Duration::from_millis(50)).await;
    encoder
      .reset(code::H3_REQUEST_CANCELLED)
      .expect("stream reset");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_CLOSED_CRITICAL_STREAM));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn not_modified_with_content_length_has_no_body() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    let client_task = spawn_local(async move {
      client
        .request(request_head("/cached", &[]), b"")
        .await
        .expect("response")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(
        ResponseHead::new(304).header("content-length", b"100".to_vec()),
        true,
      )
      .await
      .expect("response head");

    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 304);
    assert!(resp.body.is_empty());
    let content_length = resp
      .header_li
      .iter()
      .find(|field| field.name.as_slice() == b"content-length")
      .map(|field| field.value.as_slice());
    assert_eq!(content_length, Some(b"100".as_slice()));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

/// Builds decoded header fields from literal name and value pairs.
fn header_field_li(field_li: &[FieldPair<'_>]) -> Vec<HeaderField> {
  field_li
    .iter()
    .map(|(name, value)| HeaderField::new(name.to_vec(), value.to_vec()))
    .collect()
}

#[test]
fn scheme_case_and_connect_authority_are_validated() {
  // An upper-case HTTP scheme names the same scheme, so it still needs an
  // authority.
  let head = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"GET".as_slice()),
      (b":scheme".as_slice(), b"HTTPS".as_slice()),
      (b":path".as_slice(), b"/".as_slice()),
      (b":authority".as_slice(), SERVER_NAME.as_bytes()),
    ]),
    16,
  )
  .expect("upper-case https scheme");
  assert_eq!(head.scheme.as_deref(), Some(b"HTTPS".as_slice()));

  let err = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"GET".as_slice()),
      (b":scheme".as_slice(), b"HTTPS".as_slice()),
      (b":path".as_slice(), b"/".as_slice()),
    ]),
    16,
  )
  .expect_err("upper-case http scheme still needs an authority");
  assert!(matches!(err, H3Error::Head(_)));

  let err = RequestHead::from_field(
    header_field_li(&[
      (b":method".as_slice(), b"CONNECT".as_slice()),
      (b":authority".as_slice(), b"".as_slice()),
    ]),
    16,
  )
  .expect_err("CONNECT needs a non-empty authority");
  assert!(matches!(err, H3Error::Head(_)));

  let head = RequestHead {
    method: LocalBuf::from_static(b"CONNECT"),
    scheme: None,
    authority: Some(LocalBuf::new()),
    path: None,
    field_li: Vec::new(),
    content_length: None,
  };
  assert!(
    head.validate().is_err(),
    "empty CONNECT authority reached the wire"
  );

  let head = RequestHead {
    method: LocalBuf::from_static(b"GET"),
    scheme: Some(LocalBuf::from_static(b"HTTPS")),
    authority: None,
    path: Some(LocalBuf::from_static(b"/")),
    field_li: Vec::new(),
    content_length: None,
  };
  assert!(
    head.validate().is_err(),
    "upper-case http scheme reached the wire without an authority"
  );
}

#[test]
fn buffered_payload_does_not_block_the_body_read() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/buffered"));
    // The DATA frame announces 32 bytes but only 14 arrive. The payload cached
    // right after the frame head must reach the caller instead of waiting for
    // the rest of the frame.
    put_varint(&mut out, DATA);
    put_varint(&mut out, 32);
    out.extend_from_slice(b"0123456789abcd");
    stream.send(&out).await.expect("partial DATA frame");
    // The stream stays open, so an extra receive would park forever.
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let chunk = timeout(Duration::from_secs(5), body.next_chunk(1024))
      .await
      .expect("buffered payload must not wait for more bytes")
      .expect("body chunk")
      .expect("chunk present");
    assert_eq!(chunk, b"0123456789abcd");
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn malformed_request_only_resets_its_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    // A field section without `:method` fails the head with `Error::Head`.
    let stream = client.conn().open_bidi().await.expect("malformed stream");
    let (send, recv) = stream.split();
    let mut out = Vec::new();
    put_frame(
      &mut out,
      HEADERS,
      &field_section(&[(b":path".as_slice(), b"/bad".as_slice())]),
    );
    send.send(&out).await.expect("malformed request");
    send.finish().expect("finish");
    let mut buf = [0_u8; 64];
    let reset = timeout(Duration::from_secs(5), recv.recv(&mut buf))
      .await
      .expect("reset timeout")
      .expect_err("malformed request must be reset");
    assert!(
      matches!(reset, QuicError::StreamReset(reset_code) if reset_code == code::H3_MESSAGE_ERROR),
      "unexpected reset {reset:?}"
    );

    // The sibling stream on the same connection still completes.
    let client_task = spawn_local(async move {
      client
        .request(request_head("/sibling", &[]), b"")
        .await
        .expect("sibling response")
    });
    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/sibling");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");
    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn not_modified_with_data_is_rejected() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    let client_task = spawn_local(async move {
      client
        .request(request_head("/cached", &[]), b"")
        .await
        .expect_err("bodyless response must fail")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(304), false)
      .await
      .expect("response head");
    writer.write_data(b"forbidden").await.expect("DATA frame");
    writer.finish().expect("finish");

    let err = client_task.await.expect("client task");
    assert_eq!(err.code(), Some(code::H3_MESSAGE_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn stopped_response_head_releases_the_encoder() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    // A single blocked stream makes the dynamic-table budget observable: the
    // failed head has to release its reference before the sibling may use it.
    let (server_conn, client_conn) = rig.connect().await;
    let client_cfg = H3ConnCfg {
      qpack_blocked_stream: 1,
      ..H3ConnCfg::default()
    };
    let (server, client) = join(
      H3ServerConn::accept(server_conn, H3ConnCfg::default()),
      H3ClientConn::connect(client_conn, client_cfg),
    )
    .await;
    let mut server = server.expect("server h3");
    let client = client.expect("client h3");

    let reader = client
      .open_request(request_head("/stop", &[]), b"")
      .await
      .expect("open request");
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    reader.cancel(code::H3_REQUEST_CANCELLED).expect("cancel");
    let stop = timeout(Duration::from_secs(5), writer.stopped())
      .await
      .expect("stop timeout");
    assert!(stop.is_ok(), "server writer did not observe STOP_SENDING");
    // A field outside the static table reserves a dynamic reference, so the
    // failed head exercises the `RefGuard` release path.
    let err = writer
      .write_head(
        ResponseHead::new(200).header("x-test", b"dynamic-value".to_vec()),
        true,
      )
      .await
      .expect_err("a head on a stopped stream must fail");
    assert!(!err.is_connection());

    // The encoder references released by the failed head leave the dynamic
    // table usable for the sibling request.
    let client_task = spawn_local(async move {
      client
        .request(request_head("/after", &[]), b"")
        .await
        .expect("sibling response")
    });
    let req = accept_one(&mut server).await;
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(
        ResponseHead::new(200).header("x-test", b"dynamic-value".to_vec()),
        true,
      )
      .await
      .expect("response head");
    let resp = client_task.await.expect("client task");
    assert_eq!(resp.status, 200);

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_rejects_an_unaligned_goaway_identifier() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, GOAWAY, &[5]);
    ctrl.send(&out).await.expect("control bytes");
    ctrl.finish().expect("finish");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    for _ in 0..200 {
      if client.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(10)).await;
    }
    assert!(
      client.conn().close_reason().is_some(),
      "a GOAWAY identifier not aligned to a client stream must fail the client"
    );

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_rejects_a_server_push_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("control bytes");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    // No MAX_PUSH_ID was sent, so any push stream is an H3_ID_ERROR.
    let push = server_conn.open_uni().await.expect("push stream");
    push.send(&[1]).await.expect("push type");
    for _ in 0..200 {
      if client.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(10)).await;
    }
    let (_, err_code, reason) = client
      .conn()
      .close_reason()
      .expect("a server push stream must fail the client");
    assert_eq!(err_code, code::H3_ID_ERROR, "{reason}");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_cancel_push_without_a_promise() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, CANCEL_PUSH, &[0]);
    ctrl.send(&out).await.expect("control bytes");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_a_decreasing_max_push_id() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    put_frame(&mut out, MAX_PUSH_ID, &[1]);
    ctrl.send(&out).await.expect("control bytes");

    let err = expect_connection_error(&mut server).await;
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_accepts_an_equal_max_push_id() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let mut server = H3ServerConn::accept(server_conn, H3ConnCfg::default())
      .await
      .expect("server h3");
    let ctrl = client_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    // RFC 9114 7.2.7 forbids a reduction, not a repeat, so this must survive.
    put_frame(&mut out, MAX_PUSH_ID, &[4]);
    ctrl.send(&out).await.expect("control bytes");

    let stream = client_conn.open_bidi().await.expect("request stream");
    let mut request = Vec::new();
    put_frame(&mut request, HEADERS, &request_section("/equal-push"));
    stream.send(&request).await.expect("request head");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    assert_eq!(req.head.path_str(), "/equal-push");
    let (_, mut body, writer) = req.into_part();
    let _ = body.read_all(1024).await;
    writer
      .write_head(ResponseHead::new(200), true)
      .await
      .expect("response head");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn client_rejects_cancel_push_without_a_promise() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    put_frame(&mut out, CANCEL_PUSH, &[0]);
    ctrl.send(&out).await.expect("control bytes");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    for _ in 0..200 {
      if client.conn().close_reason().is_some() {
        break;
      }
      sleep(Duration::from_millis(10)).await;
    }
    let (_, err_code, reason) = client
      .conn()
      .close_reason()
      .expect("a CANCEL_PUSH without a promise must fail the client");
    assert_eq!(err_code, code::H3_ID_ERROR, "{reason}");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn head_budget_bounds_a_lazy_response_head_read() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    // The client only opens a request once the server SETTINGS arrived.
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(
      client_conn,
      H3ConnCfg {
        read_timeout: Some(Duration::from_secs(2)),
        head_timeout: Duration::from_millis(100),
        ..H3ConnCfg::default()
      },
    )
    .await
    .expect("client h3");
    let mut reader = client
      .open_request(request_head("/slow", &[]), b"")
      .await
      .expect("open request");

    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut block = Vec::new();
    put_qpack_int(&mut block, 0, 8, 0x00);
    put_qpack_int(&mut block, 0, 7, 0x00);
    // Static index 25 is `:status: 200`.
    put_qpack_int(&mut block, 25, 6, 0xc0);
    let mut head = Vec::new();
    put_frame(&mut head, HEADERS, &block);

    // Five head bytes at 40 ms each spend 200 ms, twice the budget and far
    // inside `read_timeout`, so only the total head budget can stop the read.
    let drip = spawn_local(async move {
      for byte in &head {
        if send.send(&[*byte]).await.is_err() {
          return;
        }
        sleep(Duration::from_millis(40)).await;
      }
      send.finish().expect("finish");
    });
    let start = Instant::now();
    let err = reader
      .next_chunk(4096)
      .await
      .expect_err("the lazy head read must honor the head budget");
    assert_eq!(err.code(), Some(code::H3_INTERNAL_ERROR));
    assert!(
      start.elapsed() < Duration::from_secs(1),
      "the budget must fire before the drip completes: {:?}",
      start.elapsed()
    );
    drip.await.expect("drip task");
    assert!(client.conn().close_reason().is_some());

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn writer_fail_stream_level_only_resets_its_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer.fail(H3Error::Head("rejected"));
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer
        .write_head(ResponseHead::new(200), true)
        .await
        .expect("sibling response head");
    });

    let mut reader = client
      .open_request(request_head("/fail", &[]), b"")
      .await
      .expect("open request");
    let err = reader.recv_head().await.expect_err("reset response");
    assert!(
      matches!(err, H3Error::Quic(QuicError::StreamReset(code)) if code == code::H3_MESSAGE_ERROR),
      "unexpected error {err:?}"
    );
    drop(reader);

    let resp = client
      .request(request_head("/sibling", &[]), b"")
      .await
      .expect("sibling response");
    assert_eq!(resp.status, 200);
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn writer_fail_connection_error_closes_the_connection() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;

    let server_task = spawn_local(async move {
      let req = accept_one(&mut server).await;
      let (_, mut body, writer) = req.into_part();
      let _ = body.read_all(1 << 20).await;
      writer.fail(H3Error::h3(code::H3_FRAME_UNEXPECTED, "test"));
    });

    let mut reader = client
      .open_request(request_head("/boom", &[]), b"")
      .await
      .expect("open request");
    let err = reader.recv_head().await.expect_err("closed response");
    assert!(err.is_connection(), "unexpected error {err:?}");
    drop(reader);
    assert!(
      client
        .request(request_head("/after", &[]), b"")
        .await
        .is_err(),
      "connection must stay closed"
    );
    server_task.await.expect("server task");

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn push_promise_before_the_head_is_an_id_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    // The client opens a request only after the server SETTINGS arrived.
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    let mut reader = client
      .open_request(request_head("/pp-head", &[]), b"")
      .await
      .expect("open request");
    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut frames = Vec::new();
    // Push id 0 against the unset maximum, with the smallest QPACK section.
    put_frame(&mut frames, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    send.send(&frames).await.expect("push promise");
    send.finish().expect("finish");

    let err = reader
      .recv_head()
      .await
      .expect_err("a push promise before the head must fail");
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));
    assert!(err.is_connection(), "unexpected error {err:?}");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn push_promise_after_the_head_is_an_id_error() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (server_conn, client_conn) = rig.connect().await;
    let ctrl = server_conn.open_uni().await.expect("control stream");
    let mut out = vec![0];
    put_frame(&mut out, SETTINGS, b"");
    ctrl.send(&out).await.expect("settings");

    let client = H3ClientConn::connect(client_conn, H3ConnCfg::default())
      .await
      .expect("client h3");
    let mut reader = client
      .open_request(request_head("/pp-body", &[]), b"")
      .await
      .expect("open request");
    let stream = server_conn.accept_bidi().await.expect("request stream");
    let (send, _recv) = stream.split();
    let mut frames = Vec::new();
    put_frame(
      &mut frames,
      HEADERS,
      &field_section(&[(b":status".as_slice(), b"200".as_slice())]),
    );
    put_frame(&mut frames, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    send.send(&frames).await.expect("response frames");
    send.finish().expect("finish");

    let (status, _) = reader.recv_head().await.expect("head");
    assert_eq!(status, 200);
    let err = reader
      .read_all(1024)
      .await
      .expect_err("a push promise after the head must fail");
    assert_eq!(err.code(), Some(code::H3_ID_ERROR));
    assert!(err.is_connection(), "unexpected error {err:?}");
    expect_close_code(&client, code::H3_ID_ERROR).await;

    rig.client_flag.set();
    rig.server_flag.set();
  });
}

#[test]
fn server_rejects_push_promise_on_a_request_stream() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let rig = Rig::new();
    let (mut server, client) = h3_pair(&rig).await;
    let stream = client.conn().open_bidi().await.expect("open bidi");
    let mut out = Vec::new();
    put_frame(&mut out, HEADERS, &request_section("/pp-server"));
    put_frame(&mut out, PUSH_PROMISE, &[0x00, 0x00, 0x00, 0xc0]);
    stream.send(&out).await.expect("request frames");
    stream.finish().expect("finish");

    let req = accept_one(&mut server).await;
    let (_, mut body, _writer) = req.into_part();
    let err = body
      .read_all(1024)
      .await
      .expect_err("a client push promise must fail the server");
    assert_eq!(err.code(), Some(code::H3_FRAME_UNEXPECTED));

    rig.client_flag.set();
    rig.server_flag.set();
  });
}
