//! Content negotiation, streaming decompression and decoding limits.

use std::{net::Ipv4Addr, rc::Rc, str::from_utf8};

use hio_buf::LocalBuf;
use hio_compress::{CompressError, Encoding};
use hio_exec::{Executor, spawn_local};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{ClientBuilder, ReqError, Response};
use hio_tcp::TcpListener;
use hio_trait::{Clock, DriverCfg};

use super::{
  common::{build_client, coded, compress_plain, listen_h1},
  h2_common::{accept_h2, build_h2_client},
};

/// Collects a body through the streaming interface.
#[cfg(feature = "compress")]
async fn read_stream<D: hio_req::ReqDriver, C: Clock + 'static>(
  resp: &mut Response<D, C>,
) -> Vec<u8> {
  let mut out = Vec::new();
  while let Some(chunk) = resp.chunk_managed().await.expect("chunk") {
    out.extend_from_slice(&chunk);
  }
  out
}

#[cfg(feature = "compress")]
#[test]
fn h1_auto_negotiation_decodes_every_builtin_coding() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    for path in ["zstd", "br", "gzip"] {
      let mut resp = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("get");
      assert_eq!(resp.header("content-encoding"), Some(path));
      assert_eq!(read_stream(&mut resp).await, compress_plain(), "{path}");
    }

    let body = client
      .get(format!("{base}multi"))
      .send()
      .await
      .expect("multi")
      .into_buf()
      .await
      .expect("multi body");
    assert_eq!(body.as_slice(), compress_plain());
  });
}

#[cfg(feature = "compress")]
#[test]
fn h1_request_headers_control_injection_and_decoding() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let echoed = |body: LocalBuf| from_utf8(body.as_slice()).unwrap_or_default().to_owned();

    let head = echoed(
      client
        .get(format!("{base}echo-head"))
        .send()
        .await
        .expect("default")
        .into_buf()
        .await
        .expect("default body"),
    )
    .to_ascii_lowercase();
    assert_eq!(head.matches("accept-encoding:").count(), 1);
    assert!(head.contains("accept-encoding: zstd, br, gzip"));

    let explicit = echoed(
      client
        .get(format!("{base}echo-head"))
        .header("accept-encoding", "identity")
        .send()
        .await
        .expect("explicit")
        .into_buf()
        .await
        .expect("explicit body"),
    )
    .to_ascii_lowercase();
    assert_eq!(explicit.matches("accept-encoding:").count(), 1);
    assert!(explicit.contains("accept-encoding: identity"));

    let ranged = echoed(
      client
        .get(format!("{base}echo-head"))
        .header("range", "bytes=0-1")
        .send()
        .await
        .expect("range")
        .into_buf()
        .await
        .expect("range body"),
    )
    .to_ascii_lowercase();
    assert!(!ranged.contains("accept-encoding:"));

    let raw_client = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_auto_decompress(false)
        .build()
        .expect("raw client"),
    );
    let raw = raw_client
      .get(format!("{base}gzip"))
      .send()
      .await
      .expect("raw")
      .into_buf()
      .await
      .expect("raw body");
    assert_ne!(raw.as_slice(), compress_plain());
    assert_eq!(raw.as_slice(), coded(Encoding::Gzip, &compress_plain()));
  });
}

#[cfg(feature = "compress")]
#[test]
fn h1_decode_failure_poisons_the_connection() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let resp = client.get(format!("{base}bad")).send().await.expect("bad");
    assert!(matches!(
      resp.into_buf().await,
      Err(ReqError::Decompress(CompressError::CorruptData))
    ));
    assert_eq!(client.idle_conn_cnt(), 0, "poisoned lease must not pool");

    let body = client
      .get(format!("{base}ok"))
      .send()
      .await
      .expect("fresh request")
      .into_buf()
      .await
      .expect("fresh body");
    assert_eq!(body.as_slice(), b"ok");
  });
}

#[cfg(feature = "compress")]
#[test]
fn h1_decompression_limits_are_enforced() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let limited = Rc::new(
      ClientBuilder::new(Rc::clone(&driver))
        .with_clock(Rc::clone(&driver))
        .with_max_decompress_len(4096)
        .build()
        .expect("limited client"),
    );
    let resp = limited
      .get(format!("{base}bomb"))
      .send()
      .await
      .expect("bomb");
    assert!(matches!(
      resp.into_buf().await,
      Err(ReqError::Decompress(CompressError::OutputLimitExceeded))
    ));

    let client = build_client(&driver);
    let resp = client
      .get(format!("{base}bigwin"))
      .send()
      .await
      .expect("window");
    assert!(matches!(
      resp.into_buf().await,
      Err(ReqError::Decompress(CompressError::WindowTooLarge))
    ));
    assert_eq!(client.idle_conn_cnt(), 0);
  });
}

#[cfg(feature = "compress")]
#[test]
fn redirect_drain_skips_decompression() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());
    let body = client
      .get(format!("{base}redir-enc"))
      .send()
      .await
      .expect("redirect")
      .into_buf()
      .await
      .expect("final body");
    assert_eq!(body.as_slice(), b"final");
  });
}

#[cfg(feature = "compress")]
#[test]
fn h2_auto_negotiation_decodes_and_echoes_the_field() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    drop(spawn_local(accept_h2(listener)));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    for path in ["zstd", "br", "gzip"] {
      let mut resp = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("get");
      assert_eq!(resp.header("content-encoding"), Some(path));
      assert_eq!(read_stream(&mut resp).await, compress_plain(), "{path}");
    }
    let body = client
      .get(format!("{base}multi"))
      .send()
      .await
      .expect("multi")
      .into_buf()
      .await
      .expect("multi body");
    assert_eq!(body.as_slice(), compress_plain());

    let accept = client
      .get(format!("{base}accept"))
      .send()
      .await
      .expect("accept")
      .into_buf()
      .await
      .expect("accept body");
    assert_eq!(accept.as_slice(), b"zstd, br, gzip");

    let resp = client.get(format!("{base}bad")).send().await.expect("bad");
    assert!(matches!(
      resp.into_buf().await,
      Err(ReqError::Decompress(CompressError::CorruptData))
    ));
    // Resetting one stream must leave the multiplexed connection usable.
    let body = client
      .get(format!("{base}ok"))
      .send()
      .await
      .expect("later stream")
      .into_buf()
      .await
      .expect("later body");
    assert_eq!(body.as_slice(), b"h2:/ok");
  });
}

#[cfg(feature = "compress")]
#[test]
fn h1_merges_repeated_content_encoding_fields() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let addr = listen_h1(&core).await;
    let client = build_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    for path in ["split", "ident"] {
      let mut resp = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("coded response");
      assert_eq!(read_stream(&mut resp).await, compress_plain(), "{path}");
    }

    // Three wire fields exceed the two-coding cap, so the chain never builds
    // and the lease must not return to the pool.
    let err = client
      .get(format!("{base}three"))
      .send()
      .await
      .expect_err("three fields");
    assert!(matches!(
      err,
      ReqError::Decompress(CompressError::TooManyLayer)
    ));
    assert_eq!(
      client.idle_conn_cnt(),
      0,
      "rejected chain must poison the lease"
    );
  });
}

#[cfg(feature = "compress")]
#[test]
fn h2_merges_repeated_content_encoding_fields() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core.clone(), (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 address");
    drop(spawn_local(accept_h2(listener)));
    let client = build_h2_client(&driver);
    let base = format!("http://127.0.0.1:{}/", addr.port());

    for path in ["split", "ident"] {
      let mut resp = client
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("coded response");
      assert_eq!(read_stream(&mut resp).await, compress_plain(), "{path}");
    }

    let err = client
      .get(format!("{base}three"))
      .send()
      .await
      .expect_err("three fields");
    assert!(matches!(
      err,
      ReqError::Decompress(CompressError::TooManyLayer)
    ));
    // Rejecting one stream must leave the multiplexed connection usable.
    let body = client
      .get(format!("{base}ok"))
      .send()
      .await
      .expect("later stream")
      .into_buf()
      .await
      .expect("later body");
    assert_eq!(body.as_slice(), b"h2:/ok");
  });
}
