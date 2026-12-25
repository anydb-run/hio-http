//! Shared stream-identifier space and flow-control accounting.

use core::{
  cell::{Cell, RefCell},
  ops::Range,
  slice,
};
use std::rc::Rc;

use hio_buf::LocalBuf;
use hio_h2::{
  frame::{
    CODE_CALM, CODE_PROTOCOL, FRAME_GOAWAY, FRAME_HEAD_LEN, FRAME_PING, FRAME_SETTING, Frame,
    FrameReader, MAX_FRAME_SIZE, MAX_FRAME_SIZE_LIMIT, SETTING_ENABLE_PUSH, SETTING_MAX_FRAME,
    data_head, read_u32,
  },
  gate::Gate,
  mux::{
    conn::{Conn, Fail, Role, Slot},
    flow::{ConnFlow, StreamFlow},
    id::StreamId,
    out::{MAX_PENDING_CTRL, Out},
    pump::{COALESCE_MAX_BYTES, Writer, write_pump},
    send::Env,
  },
};
use hio_http_base::field::{FieldErr, scan_pseudo};
use hio_test_support::block_on;
use hio_trait::{
  AsyncWriteRent, AsyncWriteRentVec, BufResult, ErrorKind, IoBuf, IoError, IoResult, IoSliceRaw,
  IoVecBuf,
};

#[test]
fn ids_alternate_from_the_first_odd_identifier() {
  let mut ids = StreamId::new();
  assert_eq!(ids.alloc(), Some(1));
  assert_eq!(ids.alloc(), Some(3));
  assert_eq!(ids.last(), 3);
  assert!(ids.is_used(1));
  assert!(ids.is_used(3));
  assert!(!ids.is_used(5));
}

#[test]
fn even_and_future_ids_stay_idle() {
  let mut ids = StreamId::new();
  assert!(ids.is_idle(2));
  assert!(ids.is_idle(1));
  ids.alloc();
  assert!(!ids.is_idle(1));
  assert!(ids.is_idle(3));
  assert!(ids.is_idle(4));
}

#[test]
fn accepted_ids_move_the_frontier_and_goaway_last() {
  let mut ids = StreamId::new();
  ids.accept(5);
  assert_eq!(ids.last(), 5);
  assert!(ids.is_used(3));
  assert!(!ids.is_idle(5));
  assert!(ids.is_idle(7));
}

#[test]
fn connection_credit_acknowledges_once_half_a_window_arrived() {
  let mut flow = ConnFlow::new();
  assert!(flow.spend(1024));
  assert!(!flow.due());
  assert_eq!(flow.take(), Some(1024));
  assert_eq!(flow.recv, INITIAL_WINDOW_I64);
  assert!(flow.spend(INITIAL_WINDOW_I64 / 2 + 1));
  assert!(flow.due());
  assert_eq!(flow.take(), Some(32_768));
  assert_eq!(flow.recv, INITIAL_WINDOW_I64);
}

#[test]
fn overrun_leaves_both_windows_untouched() {
  let mut conn = ConnFlow::new();
  assert!(!conn.spend(INITIAL_WINDOW_I64 + 1));
  assert_eq!(conn.recv, INITIAL_WINDOW_I64);
  let flow = StreamFlow::new(INITIAL_WINDOW_I64);
  assert!(!flow.spend(INITIAL_WINDOW_I64 + 1));
  assert_eq!(flow.recv.get(), INITIAL_WINDOW_I64);
}

#[test]
fn grants_stop_at_the_31_bit_ceiling() {
  let mut conn = ConnFlow::new();
  assert!(!conn.grant(u32::MAX));
  assert_eq!(conn.send, INITIAL_WINDOW_I64);
  let flow = StreamFlow::new(INITIAL_WINDOW_I64);
  assert!(!flow.grant(u32::MAX));
  assert_eq!(flow.send.get(), INITIAL_WINDOW_I64);
}

#[test]
fn stream_credit_folds_consumed_bytes_into_the_window() {
  let flow = StreamFlow::new(INITIAL_WINDOW_I64);
  assert_eq!(flow.consume(1024), None);
  assert_eq!(flow.recv.get(), INITIAL_WINDOW_I64);
  assert_eq!(flow.consume(32_767), Some(33_791));
  assert_eq!(flow.recv.get(), INITIAL_WINDOW_I64 + 33_791);
  assert_eq!(flow.credit.get(), 0);
}

const INITIAL_WINDOW_I64: i64 = 65_535;

/// One field name and value pair.
type Field<'a> = (&'a [u8], &'a [u8]);

#[test]
fn pseudo_scan_collects_request_headers_in_order() {
  let li: [Field<'_>; 4] = [
    (b":method", b"GET"),
    (b":scheme", b"https"),
    (b":path", b"/a"),
    (b"accept", b"*/*"),
  ];
  let mut regular = 0;
  let pseudo = scan_pseudo(li, |name, _val| {
    assert_eq!(name, b"accept");
    regular += 1;
    Ok::<(), ()>(())
  })
  .expect("legal head");
  assert_eq!(pseudo.method, Some(&b"GET"[..]));
  assert_eq!(pseudo.path, Some(&b"/a"[..]));
  assert_eq!(pseudo.authority, None);
  assert_eq!(regular, 1);
}

#[test]
fn pseudo_scan_rejects_order_duplicate_and_unknown() {
  let order: [Field<'_>; 2] = [(b"x", b"1"), (b":path", b"/")];
  assert!(matches!(
    scan_pseudo(order, |_, _| Ok::<(), ()>(())),
    Err(FieldErr::Order)
  ));
  let dup: [Field<'_>; 2] = [(b":path", b"/a"), (b":path", b"/b")];
  assert!(matches!(
    scan_pseudo(dup, |_, _| Ok::<(), ()>(())),
    Err(FieldErr::Duplicate)
  ));
  let unknown: [Field<'_>; 1] = [(b":status", b"200")];
  assert!(matches!(
    scan_pseudo(unknown, |_, _| Ok::<(), ()>(())),
    Err(FieldErr::Unknown)
  ));
}

/// Role with no endpoint state, enough to drive the shared state machine.
struct TestRole;

impl Role<(), ()> for TestRole {
  const HEAD_OPENS_STREAM: bool = true;

  fn on_data(
    &mut self,
    _conn: &mut Conn<(), ()>,
    _frame: Frame,
    _full: i64,
    _range: Range<usize>,
  ) -> bool {
    true
  }

  fn on_head(&mut self, _conn: &mut Conn<(), ()>, _id: u32, _block: LocalBuf, _end: bool) -> bool {
    true
  }

  fn reset(
    &mut self,
    _conn: &mut Conn<(), ()>,
    _slot: &Rc<Slot<()>>,
    _code: u32,
    _detail: &'static str,
  ) -> bool {
    true
  }

  fn abort(&mut self, _conn: &mut Conn<(), ()>, _slot: &Rc<Slot<()>>, _code: u32) -> bool {
    true
  }

  fn fail_all(&mut self, _conn: &mut Conn<(), ()>, _fail: Fail) {}

  fn wake_send(&self) {}

  fn wake_write(&self) {}
}

fn ping() -> Frame {
  Frame {
    kind: FRAME_PING,
    flag: 0,
    id: 0,
    payload: LocalBuf::copy_from_slice(&[1u8; 8]),
  }
}

#[test]
fn control_flood_fails_the_connection_and_drops_the_backlog() {
  let mut conn = Conn::<(), ()>::new(());
  let mut role = TestRole;
  // The writer never runs, so every PING leaves one ACK queued.
  for _ in 0..MAX_PENDING_CTRL {
    assert!(conn.handle_frame(ping(), &mut role));
  }
  assert_eq!(conn.out.ctrl_pending(), MAX_PENDING_CTRL);
  assert!(!conn.handle_frame(ping(), &mut role));
  assert!(conn.closed);
  // Only the closing GOAWAY survives the dropped backlog.
  assert_eq!(conn.out.ctrl_pending(), 1);
  let goaway = conn.out.pop().expect("queued GOAWAY");
  let raw = goaway.as_slice();
  assert_eq!(raw[3], FRAME_GOAWAY);
  assert_eq!(read_u32(&raw[13..17]), CODE_CALM);
  assert!(conn.out.pop().is_none());
}

#[test]
fn ctrl_backlog_counts_only_control_frames() {
  let mut out = Out::new();
  out.push_frame(FRAME_PING, 0, 0, &[0u8; 8]);
  out.push(LocalBuf::new());
  assert_eq!(out.ctrl_pending(), 1);
  out.pop();
  assert_eq!(out.ctrl_pending(), 0);
  assert!(out.pop().is_some());
  assert!(out.pop().is_none());
}

#[test]
fn custom_recv_windows_scale_half_window_thresholds() {
  let mut flow = ConnFlow::with_recv_win(16 * 1024 * 1024);
  assert!(flow.spend(8 * 1024 * 1024 - 1));
  assert!(!flow.due());
  assert!(flow.spend(1));
  assert!(flow.due());
  assert_eq!(flow.take(), Some(8 * 1024 * 1024));
  assert_eq!(flow.recv, 16 * 1024 * 1024);

  let sflow = StreamFlow::with_recv_win(65_535, 4 * 1024 * 1024);
  assert_eq!(sflow.consume(2 * 1024 * 1024 - 1), None);
  assert_eq!(sflow.consume(1), Some(2 * 1024 * 1024));
  assert_eq!(sflow.recv.get(), 6 * 1024 * 1024);
}

#[test]
fn goaway_forwards_last_stream_and_error_code() {
  struct GoawayRole(Option<(u32, u32)>);
  impl Role<(), ()> for GoawayRole {
    const HEAD_OPENS_STREAM: bool = false;
    fn on_data(&mut self, _: &mut Conn<(), ()>, _: Frame, _: i64, _: Range<usize>) -> bool {
      true
    }
    fn on_head(&mut self, _: &mut Conn<(), ()>, _: u32, _: LocalBuf, _: bool) -> bool {
      true
    }
    fn reset(&mut self, _: &mut Conn<(), ()>, _: &Rc<Slot<()>>, _: u32, _: &'static str) -> bool {
      true
    }
    fn abort(&mut self, _: &mut Conn<(), ()>, _: &Rc<Slot<()>>, _: u32) -> bool {
      true
    }
    fn fail_all(&mut self, _: &mut Conn<(), ()>, _: Fail) {}
    fn peer_goaway(&mut self, _: &mut Conn<(), ()>, last: u32, code: u32) -> bool {
      self.0 = Some((last, code));
      code == 0
    }
    fn wake_send(&self) {}
    fn wake_write(&self) {}
  }

  let mut conn = Conn::<(), ()>::with_cfg((), 1024 * 1024, 32 * 1024);
  let mut role = GoawayRole(None);
  let goaway = Frame {
    kind: FRAME_GOAWAY,
    flag: 0,
    id: 0,
    payload: LocalBuf::copy_from_slice(&[0, 0, 0, 5, 0, 0, 0, 11]),
  };
  assert!(!conn.handle_frame(goaway, &mut role));
  assert_eq!(role.0, Some((5, 11)));
}

struct TestEnv {
  st: RefCell<Conn<(), ()>>,
  send_gate: Gate,
  write_gate: Gate,
  closed: Cell<bool>,
}

impl TestEnv {
  fn new() -> Rc<Self> {
    Rc::new(Self {
      st: RefCell::new(Conn::new(())),
      send_gate: Gate::new(),
      write_gate: Gate::new(),
      closed: Cell::new(true),
    })
  }
}

impl Env<()> for TestEnv {
  type X = ();
  fn state(&self) -> &RefCell<Conn<(), ()>> {
    &self.st
  }
  fn send_gate(&self) -> &Gate {
    &self.send_gate
  }
  fn write_gate(&self) -> &Gate {
    &self.write_gate
  }
}

impl Writer<()> for TestEnv {
  fn stop(&self) -> bool {
    self.closed.get()
  }
  fn fail_write(&self) {
    self.closed.set(true);
  }
}

/// Captured bytes and submission counts from [`ProbeSink`].
#[derive(Default)]
struct ProbeLog {
  out: Vec<u8>,
  write_call_li: Vec<usize>,
  vec_call_li: Vec<usize>,
}

/// Sink recording every `write` and `write_vec` submission separately.
struct ProbeSink {
  log: Rc<RefCell<ProbeLog>>,
  vec_err: Option<ErrorKind>,
}

impl ProbeSink {
  fn new() -> (Self, Rc<RefCell<ProbeLog>>) {
    let log = Rc::new(RefCell::new(ProbeLog::default()));
    (
      Self {
        log: Rc::clone(&log),
        vec_err: None,
      },
      log,
    )
  }
}

impl AsyncWriteRent for ProbeSink {
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    let raw = buf.as_init();
    let mut log = self.log.borrow_mut();
    log.write_call_li.push(raw.len());
    log.out.extend_from_slice(raw);
    drop(log);
    let len = raw.len();
    (Ok(len), buf)
  }
  async fn flush(&mut self) -> IoResult<()> {
    Ok(())
  }
  async fn shutdown(&mut self) -> IoResult<()> {
    Ok(())
  }
}

impl AsyncWriteRentVec for ProbeSink {
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    if let Some(kind) = self.vec_err {
      self.log.borrow_mut().vec_call_li.push(0);
      return (Err(IoError::new(kind)), buf);
    }
    let mut dst_li = vec![IoSliceRaw::EMPTY; buf.vec_len()];
    let (raw, cnt) = buf.into_raw_vec(&mut dst_li);
    let mut len = 0usize;
    let mut log = self.log.borrow_mut();
    for item in &dst_li[..cnt] {
      // SAFETY: `raw` keeps every element allocation alive until `from_raw`,
      // and `into_raw_vec` guarantees each entry covers `item.len` initialized bytes.
      let part = unsafe { slice::from_raw_parts(item.ptr, item.len) };
      log.out.extend_from_slice(part);
      len += item.len;
    }
    log.vec_call_li.push(len);
    drop(log);
    // SAFETY: `raw` came directly from `into_raw_vec` above and is restored once.
    let buf = unsafe { B::from_raw(raw) };
    (Ok(len), buf)
  }
}

#[test]
fn write_pump_fails_on_unsupported_vectored_write_without_fallback() {
  let env = TestEnv::new();
  {
    let mut st = env.st.borrow_mut();
    // Total >= COALESCE_MAX_BYTES forces the vectored path.
    st.out.push(LocalBuf::copy_from_slice(&[b'a'; 2048]));
    st.out.push(LocalBuf::copy_from_slice(&[b'b'; 2048]));
  }
  let (mut sink, log) = ProbeSink::new();
  sink.vec_err = Some(ErrorKind::Unsupported);
  block_on(write_pump(sink, env));
  let log = log.borrow();
  assert!(log.out.is_empty());
  assert!(log.write_call_li.is_empty());
  assert_eq!(log.vec_call_li.len(), 1);
}

#[test]
fn write_pump_routes_single_small_coalesce_and_large_vec() {
  // 1. Single buffer goes straight through `write_all`.
  let env = TestEnv::new();
  env
    .st
    .borrow_mut()
    .out
    .push(LocalBuf::from_static(b"hello"));
  let (sink, log) = ProbeSink::new();
  block_on(write_pump(sink, env));
  {
    let log = log.borrow();
    assert_eq!(log.out.as_slice(), b"hello");
    assert_eq!(log.write_call_li.as_slice(), &[5]);
    assert!(log.vec_call_li.is_empty());
  }

  // 2. Multiple chunks strictly below 4 KiB coalesce into one `write_all`.
  let env = TestEnv::new();
  let mut expect = Vec::new();
  let part_li = [
    &[1u8; 64][..],
    &[2u8; 180][..],
    &[3u8; COALESCE_MAX_BYTES - 1 - 64 - 180][..],
  ];
  {
    let mut st = env.st.borrow_mut();
    for part in part_li {
      expect.extend_from_slice(part);
      st.out.push(LocalBuf::copy_from_slice(part));
    }
  }
  let (sink, log) = ProbeSink::new();
  block_on(write_pump(sink, env));
  {
    let log = log.borrow();
    assert_eq!(log.out.as_slice(), expect.as_slice());
    assert_eq!(log.write_call_li.as_slice(), &[COALESCE_MAX_BYTES - 1]);
    assert!(log.vec_call_li.is_empty());
  }

  // 3. Exact threshold (4096 B) across multiple chunks uses `write_vec_all`.
  let env = TestEnv::new();
  {
    let mut st = env.st.borrow_mut();
    st.out.push(LocalBuf::copy_from_slice(&[0x11; 9]));
    st.out
      .push(LocalBuf::copy_from_slice(&[0x22; COALESCE_MAX_BYTES - 9]));
  }
  let (sink, log) = ProbeSink::new();
  block_on(write_pump(sink, env));
  {
    let log = log.borrow();
    assert_eq!(log.out.len(), COALESCE_MAX_BYTES);
    assert!(log.write_call_li.is_empty());
    assert_eq!(log.vec_call_li.as_slice(), &[COALESCE_MAX_BYTES]);
  }

  // 4. Large 256 KiB DATA frame (head + payload) stays on zero-copy `write_vec_all`.
  let env = TestEnv::new();
  let payload = LocalBuf::copy_from_slice(&vec![0x7au8; 256 * 1024]);
  let head = data_head(payload.len(), 0, 1);
  let mut expect = head.as_slice().to_vec();
  expect.extend_from_slice(payload.as_slice());
  env
    .st
    .borrow_mut()
    .out
    .push_data(1, &payload, 0, payload.len(), 0);
  let (sink, log) = ProbeSink::new();
  block_on(write_pump(sink, env));
  {
    let log = log.borrow();
    assert_eq!(log.out.as_slice(), expect.as_slice());
    assert!(log.write_call_li.is_empty());
    assert_eq!(
      log.vec_call_li.as_slice(),
      &[FRAME_HEAD_LEN + payload.len()]
    );
  }
}

fn setting_payload(pair_li: &[(u16, u32)]) -> LocalBuf {
  let mut raw = Vec::with_capacity(pair_li.len() * 6);
  for &(k, v) in pair_li {
    raw.extend_from_slice(&k.to_be_bytes());
    raw.extend_from_slice(&v.to_be_bytes());
  }
  LocalBuf::copy_from_slice(&raw)
}

#[test]
fn conn_max_frame_size_advertises_syncs_and_rejects_illegal_peer_settings() {
  assert_eq!(
    Conn::<(), ()>::new(())
      .with_max_frame_size(MAX_FRAME_SIZE - 1)
      .err()
      .map(|e| e.kind()),
    Some(ErrorKind::InvalidInput)
  );
  assert_eq!(
    Conn::<(), ()>::new(())
      .with_max_frame_size(MAX_FRAME_SIZE_LIMIT + 1)
      .err()
      .map(|e| e.kind()),
    Some(ErrorKind::InvalidInput)
  );

  let mut conn = Conn::<(), ()>::new(())
    .with_max_frame_size(256 * 1024)
    .expect("legal local max_frame_size");
  let mut fr = FrameReader::new();
  conn.sync_reader(&mut fr).expect("sync reader");
  assert_eq!(fr.max_frame_size(), 256 * 1024);

  conn.push_init_settings(&[(SETTING_ENABLE_PUSH, 0), (SETTING_MAX_FRAME, 16_384)]);
  let wire = conn.out.pop().expect("initial SETTINGS frame");
  let raw = wire.as_slice();
  assert_eq!(raw[3], FRAME_SETTING);
  let pairs = &raw[FRAME_HEAD_LEN..];
  assert_eq!(
    pairs.len(),
    12,
    "duplicate SETTING_MAX_FRAME must be replaced"
  );
  assert_eq!(
    u16::from_be_bytes([pairs[0], pairs[1]]),
    SETTING_ENABLE_PUSH
  );
  assert_eq!(u16::from_be_bytes([pairs[6], pairs[7]]), SETTING_MAX_FRAME);
  assert_eq!(read_u32(&pairs[8..12]), 256 * 1024);

  // Legal peer SETTINGS_MAX_FRAME_SIZE updates peer_max_frame without changing local cap.
  let mut role = TestRole;
  for val in [
    MAX_FRAME_SIZE as u32,
    262_144,
    1_048_576,
    MAX_FRAME_SIZE_LIMIT as u32,
  ] {
    let frame = Frame {
      kind: FRAME_SETTING,
      flag: 0,
      id: 0,
      payload: setting_payload(&[(SETTING_MAX_FRAME, val)]),
    };
    assert!(conn.handle_frame(frame, &mut role));
    assert_eq!(conn.peer_max_frame, val as usize);
    assert_eq!(conn.max_frame_size, 256 * 1024);
  }

  // Illegal peer SETTINGS_MAX_FRAME_SIZE closes with PROTOCOL_ERROR.
  for bad in [
    0u32,
    MAX_FRAME_SIZE as u32 - 1,
    MAX_FRAME_SIZE_LIMIT as u32 + 1,
    u32::MAX,
  ] {
    let mut bad_conn = Conn::<(), ()>::new(());
    let frame = Frame {
      kind: FRAME_SETTING,
      flag: 0,
      id: 0,
      payload: setting_payload(&[(SETTING_MAX_FRAME, bad)]),
    };
    assert!(!bad_conn.handle_frame(frame, &mut role));
    assert!(bad_conn.closed);
    let goaway = bad_conn.out.pop().expect("GOAWAY");
    assert_eq!(goaway.as_slice()[3], FRAME_GOAWAY);
    assert_eq!(read_u32(&goaway.as_slice()[13..17]), CODE_PROTOCOL);
  }
}
