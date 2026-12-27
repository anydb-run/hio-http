//! HTTP/2 read-idle timeouts and multiplexed connection recovery.

use std::{cell::Cell, net::Ipv4Addr, rc::Rc, str::from_utf8, time::Duration};

use hio_buf::{LocalBufMut, ReadRentExt};
use hio_exec::{Executor, sleep, spawn_local};
use hio_h2::{
  frame::PREFACE,
  hpack::{HpackDecoder, HpackEncoder},
};
use hio_mock::MockDriver;
use hio_net::NetCore;
use hio_req::{AlpnPolicy, ReqError};
use hio_tcp::TcpListener;
use hio_trait::{AsyncReadRent, AsyncWriteRent, DriverCfg, IoResult};

use super::common::{build_client, write_all_flush};

/// Frame type identifiers from RFC 9113.
const FRAME_DATA: u8 = 0x0;
const FRAME_HEADER: u8 = 0x1;
const FRAME_RST_STREAM: u8 = 0x3;
const FRAME_SETTING: u8 = 0x4;
const FRAME_PING: u8 = 0x6;
const FRAME_CONTINUATION: u8 = 0x9;

/// Frame flags from RFC 9113.
const FLAG_END_STREAM: u8 = 0x1;
const FLAG_ACK: u8 = 0x1;
const FLAG_END_HEADER: u8 = 0x4;

/// Reads exact `len` bytes from `stream`.
async fn read_exact_raw<S: AsyncReadRent>(stream: &mut S, len: usize) -> IoResult<Vec<u8>> {
  if len == 0 {
    return Ok(Vec::new());
  }
  let buf = LocalBufMut::with_cap(len);
  let (res, buf) = stream.read_exact(buf).await;
  res?;
  Ok(buf.as_slice()[..len].to_vec())
}

/// Reads one HTTP/2 frame `(kind, flag, id, payload)`.
async fn read_h2_frame<S: AsyncReadRent>(stream: &mut S) -> IoResult<(u8, u8, u32, Vec<u8>)> {
  let raw = read_exact_raw(stream, 9).await?;
  let len = (usize::from(raw[0]) << 16) | (usize::from(raw[1]) << 8) | usize::from(raw[2]);
  let kind = raw[3];
  let flag = raw[4];
  let id = u32::from_be_bytes([raw[5], raw[6], raw[7], raw[8]]) & 0x7fff_ffff;
  let payload = read_exact_raw(stream, len).await?;
  Ok((kind, flag, id, payload))
}

/// Writes one HTTP/2 frame.
async fn write_h2_frame<S: AsyncWriteRent>(
  stream: &mut S,
  kind: u8,
  flag: u8,
  id: u32,
  payload: &[u8],
) -> bool {
  let mut dst = LocalBufMut::with_cap(9 + payload.len());
  let len = payload.len();
  dst.put_u8((len >> 16) as u8);
  dst.put_u8((len >> 8) as u8);
  dst.put_u8(len as u8);
  dst.put_u8(kind);
  dst.put_u8(flag);
  dst.put_slice(&(id & 0x7fff_ffff).to_be_bytes());
  dst.put_slice(payload);
  write_all_flush(stream, dst.as_slice()).await
}

/// Reads one HTTP/2 HEADERS (+ optional CONTINUATION) and returns `:path`.
async fn decode_h2_path<S: AsyncReadRent>(
  stream: &mut S,
  decoder: &mut HpackDecoder,
  flag: u8,
  id: u32,
  payload: Vec<u8>,
) -> IoResult<String> {
  let mut block = payload;
  let mut end_head = flag & FLAG_END_HEADER != 0;
  while !end_head {
    let (next_kind, next_flag, next_id, next) = read_h2_frame(stream).await?;
    assert_eq!(next_kind, FRAME_CONTINUATION);
    assert_eq!(next_id, id);
    block.extend_from_slice(&next);
    end_head = next_flag & FLAG_END_HEADER != 0;
  }
  let field_li = decoder
    .decode(&block, 1 << 20, usize::MAX)
    .expect("decode h2 head")
    .field_li;
  Ok(
    field_li
      .iter()
      .find(|field| field.name.as_slice() == b":path")
      .map_or("/", |field| from_utf8(field.val.as_slice()).unwrap_or("/"))
      .to_owned(),
  )
}

/// Writes a `:status: 200` `text/plain` HEADERS frame.
async fn write_h2_200_head<S: AsyncWriteRent>(
  stream: &mut S,
  encoder: &mut HpackEncoder,
  id: u32,
) -> bool {
  let mut resp = LocalBufMut::new();
  encoder.encode_header(&mut resp, ":status", "200");
  encoder.encode_header(&mut resp, "content-type", "text/plain");
  write_h2_frame(stream, FRAME_HEADER, FLAG_END_HEADER, id, resp.as_slice()).await
}

/// Single-connection HTTP/2 server script covering slow DATA frames and stalls.
async fn serve_h2_single<S: AsyncReadRent + AsyncWriteRent>(mut stream: S) {
  if read_exact_raw(&mut stream, PREFACE.len()).await.is_err() {
    return;
  }
  let mut decoder = HpackDecoder::new();
  let mut encoder = HpackEncoder::new();
  loop {
    let Ok((kind, flag, id, payload)) = read_h2_frame(&mut stream).await else {
      return;
    };
    match kind {
      FRAME_SETTING if flag & FLAG_ACK == 0 => {
        if !write_h2_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await {
          return;
        }
      }
      FRAME_PING if flag & FLAG_ACK == 0 => {
        if !write_h2_frame(&mut stream, FRAME_PING, FLAG_ACK, 0, &payload).await {
          return;
        }
      }
      FRAME_HEADER => {
        let Ok(path) = decode_h2_path(&mut stream, &mut decoder, flag, id, payload).await else {
          return;
        };
        match path.as_str() {
          "/slow-stream" => {
            if !write_h2_200_head(&mut stream, &mut encoder, id).await {
              return;
            }
            for (idx, part) in [b"aa".as_slice(), b"bb".as_slice(), b"cc".as_slice()]
              .into_iter()
              .enumerate()
            {
              sleep(Duration::from_millis(60)).await;
              let data_flag = if idx == 2 { FLAG_END_STREAM } else { 0 };
              if !write_h2_frame(&mut stream, FRAME_DATA, data_flag, id, part).await {
                return;
              }
            }
          }
          "/hang-head" => {}
          "/stall-body" => {
            if !write_h2_200_head(&mut stream, &mut encoder, id).await {
              return;
            }
            if !write_h2_frame(&mut stream, FRAME_DATA, 0, id, b"part").await {
              return;
            }
            sleep(Duration::from_secs(10)).await;
            return;
          }
          _ => {
            if !write_h2_200_head(&mut stream, &mut encoder, id).await {
              return;
            }
            if !write_h2_frame(&mut stream, FRAME_DATA, FLAG_END_STREAM, id, b"fresh").await {
              return;
            }
          }
        }
      }
      _ => {}
    }
  }
}

/// Accept loop for HTTP/2 read-timeout scenarios.
async fn accept_h2_single(listener: TcpListener<MockDriver>, accept_cnt: Rc<Cell<usize>>) {
  loop {
    let Ok((stream, _)) = listener.accept().await else {
      return;
    };
    accept_cnt.set(accept_cnt.get() + 1);
    drop(spawn_local(serve_h2_single(stream)));
  }
}

#[test]
fn h2_slow_stream_succeeds_and_zombie_connection_is_evicted() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind h2");
    let addr = listener.local_addr().expect("h2 addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h2_single(
      listener,
      Rc::clone(&accept_cnt),
    )));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let client = build_client(
      &driver,
      Some(Duration::from_millis(100)),
      AlpnPolicy::H2PriorKnowledge,
    );

    // 1. Slow HTTP/2 stream (total 180ms > 100ms, each DATA gap 60ms) succeeds & stays pooled.
    let body = client
      .get(format!("{base}slow-stream"))
      .send()
      .await
      .expect("h2 slow stream")
      .into_buf()
      .await
      .expect("h2 slow body");
    assert_eq!(body.as_slice(), b"aabbcc");
    assert_eq!(client.h2_conn_cnt(), 1);
    assert_eq!(accept_cnt.get(), 1);

    // 2. Stalled HTTP/2 body times out and evicts the silent zombie H2 connection,
    // so the next request dials a fresh connection (`accept_cnt == 2`) and succeeds.
    let resp = client
      .get(format!("{base}stall-body"))
      .send()
      .await
      .expect("h2 stall head");
    let err = resp.into_buf().await.expect_err("h2 stall body timeout");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");

    let fresh_body = client
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("fresh h2 request after zombie eviction")
      .into_buf()
      .await
      .expect("fresh h2 body");
    assert_eq!(fresh_body.as_slice(), b"fresh");
    assert_eq!(accept_cnt.get(), 2);

    // 3. Stalled HTTP/2 head also times out and evicts the dead connection.
    let err = client
      .get(format!("{base}hang-head"))
      .send()
      .await
      .expect_err("h2 hang head timeout");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");

    let recovered = client
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("recovered h2 request")
      .into_buf()
      .await
      .expect("recovered h2 body");
    assert_eq!(recovered.as_slice(), b"fresh");
    assert_eq!(accept_cnt.get(), 3);
  });
}

#[test]
fn h2_multiplex_keeps_healthy_conn_when_one_stream_stalls() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind h2 mux");
    let addr = listener.local_addr().expect("h2 mux addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    let mux_accept = Rc::clone(&accept_cnt);
    drop(spawn_local(async move {
      loop {
        let Ok((mut stream, _)) = listener.accept().await else {
          return;
        };
        mux_accept.set(mux_accept.get() + 1);
        drop(spawn_local(async move {
          if read_exact_raw(&mut stream, PREFACE.len()).await.is_err() {
            return;
          }
          let mut decoder = HpackDecoder::new();
          let mut encoder = HpackEncoder::new();
          let mut stall_id = None;
          let mut slow_id = None;
          loop {
            let Ok((kind, flag, id, payload)) = read_h2_frame(&mut stream).await else {
              return;
            };
            match kind {
              FRAME_SETTING if flag & FLAG_ACK == 0 => {
                let _ = write_h2_frame(&mut stream, FRAME_SETTING, FLAG_ACK, 0, &[]).await;
              }
              FRAME_HEADER => {
                let Ok(path) = decode_h2_path(&mut stream, &mut decoder, flag, id, payload).await
                else {
                  return;
                };
                if path == "/warm" {
                  if !write_h2_200_head(&mut stream, &mut encoder, id).await {
                    return;
                  }
                  if !write_h2_frame(&mut stream, FRAME_DATA, FLAG_END_STREAM, id, b"ok").await {
                    return;
                  }
                } else if path == "/stall" {
                  stall_id = Some(id);
                } else {
                  slow_id = Some(id);
                }
                if stall_id.is_some()
                  && let Some(active_id) = slow_id
                {
                  // Answer only `/slow` every 30ms for 150ms total while `/stall` never receives
                  // headers. The connection keeps seeing wire frames, so stream `/stall` times out
                  // at 80ms without tearing down the healthy multiplexed connection for `/slow`.
                  if !write_h2_200_head(&mut stream, &mut encoder, active_id).await {
                    return;
                  }
                  for step in 0..5 {
                    sleep(Duration::from_millis(30)).await;
                    let data_flag = if step == 4 { FLAG_END_STREAM } else { 0 };
                    if !write_h2_frame(&mut stream, FRAME_DATA, data_flag, active_id, b"b").await {
                      return;
                    }
                  }
                }
              }
              FRAME_RST_STREAM => {}
              _ => {}
            }
          }
        }));
      }
    }));

    let client = Rc::new(build_client(
      &driver,
      Some(Duration::from_millis(80)),
      AlpnPolicy::H2PriorKnowledge,
    ));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    let warm = client
      .get(format!("{base}warm"))
      .send()
      .await
      .expect("warm head")
      .into_buf()
      .await
      .expect("warm body");
    assert_eq!(warm.as_slice(), b"ok");
    assert_eq!(client.h2_conn_cnt(), 1);

    let c1 = Rc::clone(&client);
    let url_stall = format!("{base}stall");
    let stall_task = spawn_local(async move { c1.get(url_stall).send().await });

    let c2 = Rc::clone(&client);
    let url_slow = format!("{base}slow");
    let slow_task = spawn_local(async move { c2.get(url_slow).send().await?.into_buf().await });

    let stall_res = stall_task.await.expect("stall join");
    assert!(matches!(stall_res, Err(ReqError::Timeout)));

    let slow_body = slow_task
      .await
      .expect("slow join")
      .expect("slow stream must complete on same H2Conn");
    assert_eq!(slow_body.as_slice(), b"bbbbb");
    assert_eq!(accept_cnt.get(), 1);
    assert_eq!(client.h2_conn_cnt(), 1);
  });
}

#[test]
fn h2_zero_timeout_and_dual_stall_and_response_setter() {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let core = NetCore::new(Rc::clone(&driver));
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  exec.block_on(async {
    let listener = TcpListener::bind(core, (Ipv4Addr::LOCALHOST, 0)).expect("bind h2 edge");
    let addr = listener.local_addr().expect("h2 edge addr");
    let accept_cnt = Rc::new(Cell::new(0usize));
    drop(spawn_local(accept_h2_single(
      listener,
      Rc::clone(&accept_cnt),
    )));
    let base = format!("http://127.0.0.1:{}/", addr.port());

    // 1. Warm the connection, then verify `Duration::ZERO` on one stream does NOT close the
    // healthy multiplexed `H2Conn` because of `!dur.is_zero()` guard.
    let client = Rc::new(build_client(&driver, None, AlpnPolicy::H2PriorKnowledge));
    let warm = client
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("warm")
      .into_buf()
      .await
      .expect("warm body");
    assert_eq!(warm.as_slice(), b"fresh");
    assert_eq!(accept_cnt.get(), 1);

    let err = client
      .get(format!("{base}hang-head"))
      .read_timeout(Duration::ZERO)
      .send()
      .await
      .expect_err("zero read timeout must return Timeout");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");
    let still_reused = client
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("zero timeout must leave healthy H2Conn reusable")
      .into_buf()
      .await
      .expect("fresh body");
    assert_eq!(still_reused.as_slice(), b"fresh");
    assert_eq!(accept_cnt.get(), 1);

    // 2. H2 `Response::set_read_timeout` triggers Timeout dynamically on stalled body.
    let mut resp = client
      .get(format!("{base}stall-body"))
      .send()
      .await
      .expect("h2 stall head");
    let first = resp.chunk_managed().await.expect("part").expect("chunk");
    assert_eq!(first.as_slice(), b"part");
    resp.set_read_timeout(Some(Duration::from_millis(50)));
    assert_eq!(resp.read_timeout(), Some(Duration::from_millis(50)));
    let err = resp
      .chunk_managed()
      .await
      .expect_err("dynamic h2 read_timeout");
    assert!(matches!(err, ReqError::Timeout), "got {err:?}");

    // 3. Two concurrent H2 streams both silent (`active_cnt() > 1 && rx_seq == seq`): the first
    // timeout closes the dead connection so both finish quickly and next request dials conn #2+.
    let dual = Rc::new(build_client(
      &driver,
      Some(Duration::from_millis(80)),
      AlpnPolicy::H2PriorKnowledge,
    ));
    let warm2 = dual
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("dual warm")
      .into_buf()
      .await
      .expect("dual warm body");
    assert_eq!(warm2.as_slice(), b"fresh");
    let prev_accept = accept_cnt.get();

    let d1 = Rc::clone(&dual);
    let d2 = Rc::clone(&dual);
    let u1 = format!("{base}hang-head");
    let u2 = format!("{base}hang-head");
    // A non-idempotent method keeps the second stream's failure on the table;
    // an idempotent request would instead replay on a fresh connection, which
    // is covered by the GOAWAY replay test.
    let t1 = spawn_local(async move { d1.post(u1).send().await });
    let t2 = spawn_local(async move { d2.post(u2).send().await });
    let r1 = t1.await.expect("d1 join");
    let r2 = t2.await.expect("d2 join");
    assert!(matches!(r1, Err(ReqError::Timeout)));
    assert!(r2.is_err(), "second silent stream must also fail on close");

    let next_ok = dual
      .get(format!("{base}fresh"))
      .send()
      .await
      .expect("fresh conn after dual stall")
      .into_buf()
      .await
      .expect("fresh body");
    assert_eq!(next_ok.as_slice(), b"fresh");
    assert_eq!(accept_cnt.get(), prev_accept + 1);
  });
}
