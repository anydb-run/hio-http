//! Redirect limits, method rewriting, credentials and URI resolution.

use std::{cell::Cell, net::Ipv4Addr, rc::Rc, str::from_utf8};

use hio_buf::{LocalBuf, WriteRentExt};
use hio_exec::{Executor, spawn_local};
use hio_fs::{File, OpenOpt, create_dir_all};
use hio_http_base::vocab::StatusCode;
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::ClientBuilder;
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg};

use super::common::{build_client, content_len, fill, listen_h1, read_head, response};

#[test]
fn h1_follows_redirect_and_honours_the_hop_limit() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let url = format!("http://127.0.0.1:{}/redir", addr.port());
    let resp = client.get(url.clone()).send().await.expect("redirect");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    assert_eq!(
      resp.into_buf().await.expect("redirect body").as_slice(),
      b"final"
    );

    let strict = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_max_redirect(0)
      .build()
      .expect("strict client");
    let resp = strict.get(url).send().await.expect("unfollowed redirect");
    assert_eq!(resp.status(), StatusCode::from_u16(302));
    assert!(resp.header("location").is_some());
    let _ = resp.into_buf().await.expect("redirect body");
  });
}

#[test]
fn h1_redirect_keeps_non_post_methods_and_bodies() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // A 302 leaves a PUT method and body untouched.
    let resp = client
      .put(format!("{base}moved"))
      .body_buf(b"hello".as_slice())
      .send()
      .await
      .expect("put redirect");
    let echo = resp.into_buf().await.expect("put echo");
    assert!(
      echo.starts_with(b"PUT /echo-head"),
      "302 must keep PUT: {}",
      from_utf8(&echo).unwrap_or_default()
    );
    assert!(echo.ends_with(b"hello"));

    // A 302 rewrites POST to a body-less GET.
    let resp = client
      .post(format!("{base}moved"))
      .body_buf(b"hello".as_slice())
      .send()
      .await
      .expect("post redirect");
    let echo = resp.into_buf().await.expect("post echo");
    assert!(
      echo.starts_with(b"GET /echo-head"),
      "302 must rewrite POST: {}",
      from_utf8(&echo).unwrap_or_default()
    );
    assert!(!echo.ends_with(b"hello"));

    // A 303 rewrites PUT to a body-less GET.
    let resp = client
      .put(format!("{base}moved303"))
      .body_buf(b"hello".as_slice())
      .send()
      .await
      .expect("put 303");
    let echo = resp.into_buf().await.expect("303 echo");
    assert!(
      echo.starts_with(b"GET /echo-head"),
      "303 must rewrite PUT: {}",
      from_utf8(&echo).unwrap_or_default()
    );
    assert!(!echo.ends_with(b"hello"));
  });
}

/// A `307` chain rewrites the request in place, keeping owned fields and the
/// body, while a `307` with a file body is handed back unfollowed.
#[test]
fn h1_307_chain_rewrites_in_place_and_keeps_file_redirect() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // Two `307` hops keep the method, the body and an owned caller header.
    let resp = client
      .get(format!("{base}chain307"))
      .header("x-owned", "kept")
      .send()
      .await
      .expect("307 chain");
    let echo = resp.into_buf().await.expect("chain echo");
    assert!(
      echo.starts_with(b"GET /echo-head"),
      "307 must keep GET: {}",
      from_utf8(&echo).unwrap_or_default()
    );
    assert!(
      echo
        .windows(b"x-owned: kept".len())
        .any(|win| win.eq_ignore_ascii_case(b"x-owned: kept")),
      "owned header must survive: {}",
      from_utf8(&echo).unwrap_or_default()
    );

    // A file body cannot be replayed, so the `307` response is returned as is.
    create_dir_all(&*driver, "/w")
      .await
      .expect("create mock root");
    let path = "/w/redirect-body.bin";
    let file = OpenOpt::new(Rc::clone(&driver))
      .read(true)
      .write(true)
      .create(true)
      .truncate(true)
      .open(path)
      .await
      .expect("open redirect body file");
    let (res, _) = file
      .write_all_at(LocalBuf::copy_from_slice(b"payload"), 0)
      .await;
    res.expect("write redirect body file");
    let file = File::open(Rc::clone(&driver), path)
      .await
      .expect("reopen redirect body file");
    let resp = client
      .put(format!("{base}moved307"))
      .body_file(file, 0, 7)
      .send()
      .await
      .expect("file 307");
    assert_eq!(resp.status(), StatusCode::from_u16(307));
    assert!(resp.header("location").is_some());
    assert!(resp.into_buf().await.expect("307 body").is_empty());
  });
}

/// Serves one redirect and mirrors every later request on the same listener.
async fn serve_redirect_conn<S: AsyncReadRent + AsyncWriteRent>(
  mut stream: S,
  location: String,
  first: Rc<Cell<bool>>,
) {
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
    let out = if first.replace(false) {
      format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
        .into_bytes()
    } else {
      response("200 OK", &head)
    };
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

/// Accept loop of one redirecting listener.
async fn accept_redirect(listener: TcpListener<MockDriver>, location: String) {
  let first = Rc::new(Cell::new(true));
  loop {
    let Ok((stream, _peer)) = listener.accept().await else {
      return;
    };
    drop(spawn_local(serve_redirect_conn(
      stream,
      location.clone(),
      Rc::clone(&first),
    )));
  }
}

#[test]
fn cross_origin_redirect_drops_credential() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let target_addr = listen_h1(&core).await;
    let source = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind source");
    let source_addr = source.local_addr().expect("source address");
    let location = format!("http://127.0.0.1:{}/mirror", target_addr.port());
    let _server = spawn_local(accept_redirect(source, location));

    let client = build_client(&driver);
    let resp = client
      .get(format!("http://127.0.0.1:{}/go", source_addr.port()))
      .header("authorization", "Bearer secret")
      .header("x-keep", "1")
      .send()
      .await
      .expect("cross-origin redirect");
    let body = resp.into_buf().await.expect("mirror body");
    let text = from_utf8(body.as_slice())
      .expect("mirror text")
      .to_ascii_lowercase();
    assert!(!text.contains("authorization: bearer secret"));
    assert!(text.contains("x-keep: 1"));
    assert!(text.contains(&format!("host: 127.0.0.1:{}", target_addr.port())));
  });
}

#[test]
fn query_only_redirect_keeps_the_current_path() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _server = spawn_local(accept_redirect(listener, "?page=2".to_owned()));
    let client = build_client(&driver);
    let resp = client
      .get(format!("http://127.0.0.1:{}/go", addr.port()))
      .send()
      .await
      .expect("query redirect");
    let body = resp.into_buf().await.expect("mirror body");
    let text = from_utf8(body.as_slice()).expect("mirror text");
    assert!(text.starts_with("GET /go?page=2 HTTP/1.1"), "{text}");
  });
}

/// Follows one redirect from the target `/x/y` and returns the mirrored head.
///
/// `location` receives the port of the redirecting listener, so absolute
/// locations can point back at it.
fn follow_redirect<F>(location: F) -> String
where
  F: FnOnce(u16) -> String,
{
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async move {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _server = spawn_local(accept_redirect(listener, location(addr.port())));
    let client = build_client(&driver);
    let resp = client
      .get(format!("http://127.0.0.1:{}/x/y", addr.port()))
      .send()
      .await
      .expect("redirect");
    let body = resp.into_buf().await.expect("mirror body");
    from_utf8(body.as_slice()).expect("mirror text").to_owned()
  })
}

#[test]
fn redirect_target_keeps_empty_segment() {
  let head = follow_redirect(|_| "/api//v1".to_owned());
  assert!(head.starts_with("GET /api//v1 "), "{head}");
}

#[test]
fn redirect_target_keeps_trailing_slash_after_dot_segment() {
  // The relative reference merges with the directory `/x/` of the target.
  let head = follow_redirect(|_| "z/..".to_owned());
  assert!(head.starts_with("GET /x/ "), "{head}");
}

#[test]
fn redirect_target_removes_dot_segment() {
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}/a/b/.."));
  assert!(head.starts_with("GET /a/ "), "{head}");
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}/a/.."));
  assert!(head.starts_with("GET / "), "{head}");
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}/a/../.."));
  assert!(head.starts_with("GET / "), "{head}");
  // Shared regression point: both the old and the RFC algorithm drop these.
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}/x/./y/../z"));
  assert!(head.starts_with("GET /x/z "), "{head}");
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}/a/./b"));
  assert!(head.starts_with("GET /a/b "), "{head}");
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}//a//b"));
  assert!(head.starts_with("GET //a//b "), "{head}");
}

#[test]
fn redirect_target_fills_empty_path() {
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}"));
  assert!(head.starts_with("GET / "), "{head}");
  let head = follow_redirect(|port| format!("http://127.0.0.1:{port}?x=1"));
  assert!(head.starts_with("GET /?x=1 "), "{head}");
}

#[test]
fn redirect_target_from_network_path_reference() {
  let head = follow_redirect(|port| format!("//127.0.0.1:{port}/n//p?q=1"));
  assert!(head.starts_with("GET /n//p?q=1 "), "{head}");
}

#[test]
fn redirect_of_a_post_drops_the_body_and_its_field() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let addr = listener.local_addr().expect("address");
    let _server = spawn_local(accept_redirect(listener, "/final".to_owned()));
    let client = build_client(&driver);
    let resp = client
      .post(format!("http://127.0.0.1:{}/go", addr.port()))
      .header("content-type", "text/plain; charset=utf-8")
      .header("content-encoding", "identity")
      .body_buf(b"payload".as_slice())
      .send()
      .await
      .expect("post redirect");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    let body = resp.into_buf().await.expect("mirror body");
    let text = from_utf8(body.as_slice())
      .expect("mirror text")
      .to_ascii_lowercase();
    // The redirected request is a bodyless `GET`, so no field may describe the
    // body the client dropped.
    assert!(text.starts_with("get /final http/1.1"), "{text}");
    assert!(!text.contains("content-type"), "{text}");
    assert!(!text.contains("content-encoding"), "{text}");
    assert!(!text.contains("content-length"), "{text}");
  });
}
