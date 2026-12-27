//! HTTP/1.1 methods, streaming, timeout budgets, file upload and JSON.

use std::{rc::Rc, time::Duration};

use hio_buf::LocalBuf;
use hio_exec::Executor;
use hio_fs::{File, OpenOpt, create_dir_all};
use hio_http_base::vocab::{Method, StatusCode};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{ClientBuilder, ReqError, custom_method};
use hio_trait::DriverCfg;
#[cfg(feature = "json")]
use serde::{Deserialize, Serialize};

use super::common::{FILE_LEN, build_client, listen_h1};

/// A total budget of exactly 2^64 nanoseconds, one past the `u64` range.
const TIMEOUT_OVERFLOW: Duration = Duration::new(18_446_744_073, 709_551_616);

#[test]
fn h1_method_header_and_chunked_body() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let resp = client.get(format!("{base}ok")).send().await.expect("get");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    assert_eq!(resp.header("x-test"), Some("yes"));
    assert!(
      resp
        .header_li()
        .any(|field| field.name.eq_ignore_ascii_case("content-type"))
    );
    assert_eq!(resp.into_buf().await.expect("get body").as_slice(), b"ok");

    let resp = client
      .post(format!("{base}echo"))
      .body_buf(b"hello".as_slice())
      .send()
      .await
      .expect("post");
    assert_eq!(
      resp.into_buf().await.expect("post body").as_slice(),
      b"hello"
    );

    let resp = client
      .put(format!("{base}echo"))
      .body_local(LocalBuf::copy_from_slice(b"put-data"))
      .send()
      .await
      .expect("put");
    assert_eq!(
      resp.into_buf().await.expect("put body").as_slice(),
      b"put-data"
    );

    let resp = client
      .delete(format!("{base}gone"))
      .send()
      .await
      .expect("delete");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    let _ = resp.into_buf().await.expect("delete body");

    let resp = client
      .head(format!("{base}head"))
      .send()
      .await
      .expect("head");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    assert_eq!(resp.header("content-length"), Some("5"));
    assert!(resp.into_buf().await.expect("head body").is_empty());

    let mut resp = client
      .get(format!("{base}chunked"))
      .send()
      .await
      .expect("chunked");
    let first = resp.chunk_managed().await.expect("chunk one");
    assert_eq!(first.expect("chunk one data").as_slice(), b"hello");
    let second = resp.chunk_managed().await.expect("chunk two");
    assert_eq!(second.expect("chunk two data").as_slice(), b" world");
    assert!(resp.chunk_managed().await.expect("chunk end").is_none());
    // The lease returns to the pool when the response value itself is dropped.
    drop(resp);

    // The keep-alive server left at least one idle connection in the pool.
    assert!(client.idle_conn_cnt() >= 1);
    assert_eq!(client.buf_live_block_cnt(), 0);
  });
}

/// A total budget beyond the `u64` nanosecond range saturates instead of
/// wrapping to zero, while a zero budget still times out at once.
#[test]
fn huge_total_timeout_does_not_wrap_to_zero() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let url = format!("http://127.0.0.1:{}/ok", addr.port());

    // The client policy carries the overflowing budget.
    let client = ClientBuilder::new(Rc::clone(&driver))
      .with_clock(Rc::clone(&driver))
      .with_timeout(TIMEOUT_OVERFLOW)
      .build()
      .expect("client");
    let resp = client.get(url.clone()).send().await.expect("policy budget");
    assert_eq!(
      resp.into_buf().await.expect("policy body").as_slice(),
      b"ok"
    );

    // A per-request override saturates the same way.
    let resp = client
      .get(url.clone())
      .timeout(TIMEOUT_OVERFLOW)
      .send()
      .await
      .expect("request budget");
    assert_eq!(
      resp.into_buf().await.expect("request body").as_slice(),
      b"ok"
    );

    // A zero budget must still fail before the request leaves.
    let err = client
      .get(url)
      .timeout(Duration::ZERO)
      .send()
      .await
      .expect_err("zero budget");
    assert!(matches!(err, ReqError::Timeout), "{err:?}");
  });
}

#[test]
fn h1_request_close_is_not_returned_to_the_pool() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let resp = client
      .get(format!("{base}ok"))
      .header("connection", "close")
      .send()
      .await
      .expect("close request");
    assert_eq!(resp.status(), StatusCode::from_u16(200));
    assert_eq!(resp.into_buf().await.expect("body").as_slice(), b"ok");
    // The server closes after this message, so parking the lease would hand a
    // dead socket to the next request.
    assert_eq!(client.idle_conn_cnt(), 0);

    // An ordinary request still reuses the pool.
    let resp = client.get(format!("{base}ok")).send().await.expect("get");
    assert_eq!(resp.into_buf().await.expect("body").as_slice(), b"ok");
    assert!(client.idle_conn_cnt() >= 1);
  });
}

#[test]
fn h1_file_body_uses_the_zero_copy_path() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let path = "/w/upload.bin";
    create_dir_all(&*driver, "/w")
      .await
      .expect("create mock root");
    let payload: Vec<u8> = (0..FILE_LEN).map(|idx| (idx % 251) as u8).collect();
    let file = OpenOpt::new(Rc::clone(&driver))
      .read(true)
      .write(true)
      .create(true)
      .truncate(true)
      .open(path)
      .await
      .expect("open upload file");
    let (res, _) = file
      .write_all_at(LocalBuf::copy_from_slice(&payload), 0)
      .await;
    res.expect("write upload file");
    let file = File::open(Rc::clone(&driver), path)
      .await
      .expect("reopen upload file");

    let url = format!("http://127.0.0.1:{}/echo", addr.port());
    let resp = client
      .post(url)
      .body_file(file, 0, FILE_LEN as u64)
      .send()
      .await
      .expect("file upload");
    let body = resp.into_buf().await.expect("file echo");
    assert_eq!(body.as_slice(), payload.as_slice());
    assert_eq!(client.buf_live_block_cnt(), 0);
  });
}

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

#[cfg(feature = "json")]
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Payload {
  /// Payload identifier.
  id: u64,
  /// Payload label.
  label: String,
}

#[cfg(feature = "json")]
#[test]
fn json_round_trips_through_sonic_rs() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let url = format!("http://127.0.0.1:{}/echo", addr.port());
    let want = Payload {
      id: 7,
      label: "七".to_owned(),
    };
    let resp = client
      .post(url)
      .json_body(&want)
      .expect("encode json")
      .send()
      .await
      .expect("json request");
    let got: Payload = resp.json().await.expect("decode json");
    assert_eq!(got, want);
  });
}

#[test]
fn custom_method_keeps_unknown_token_and_rejects_reserved_spellings() {
  let (method, raw) = custom_method("PURGE").expect("extension token");
  assert_eq!(method, Method::Other);
  assert_eq!(raw.as_deref(), Some("PURGE"));

  let (method, raw) = custom_method("GET").expect("named token");
  assert_eq!(method, Method::Get);
  assert!(raw.is_none());

  assert!(custom_method("CONNECT").is_err());
  assert!(custom_method("get").is_err());
  assert!(custom_method("BAD TOKEN").is_err());
}
