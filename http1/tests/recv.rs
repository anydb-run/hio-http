//! Read-window state across transport failures.
//!
//! The transport is a scripted in-memory source: each read either returns
//! bytes, an I/O error or stays pending, so the window invariants are checked
//! without a socket.

use std::{
  collections::VecDeque,
  future::{Future, pending},
  pin::pin,
  ptr::copy_nonoverlapping,
  task::{Context, Poll, Waker},
  time::Duration,
};

use hio_exec::Executor;
use hio_http1::{FrameErr, Recv};
use hio_mock::MockDriver;
use hio_trait::{AsyncReadRent, BufResult, DriverCfg, ErrorKind, IoBufMut, IoError};

/// One scripted read outcome.
enum Step {
  /// Return these bytes.
  Bytes(Vec<u8>),
  /// Fail with this kind.
  Fail(ErrorKind),
  /// Never become ready.
  Pending,
}

/// Transport that replays its script one read at a time.
struct ScriptIo {
  /// Remaining read outcomes.
  step_li: VecDeque<Step>,
}

impl ScriptIo {
  /// Builds a source over the given script.
  fn new(step_li: impl IntoIterator<Item = Step>) -> Self {
    Self {
      step_li: step_li.into_iter().collect(),
    }
  }
}

impl AsyncReadRent for ScriptIo {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    let step = self
      .step_li
      .pop_front()
      .unwrap_or(Step::Fail(ErrorKind::UnexpectedEof));
    async move {
      match step {
        Step::Bytes(src) => {
          let cnt = src.len().min(buf.buf_cap());
          // SAFETY: the destination offers `cnt` writable bytes and the source
          // holds at least `cnt` readable bytes.
          unsafe {
            copy_nonoverlapping(src.as_ptr(), buf.as_uninit().as_mut_ptr().cast(), cnt);
            buf.set_len(cnt);
          }
          (Ok(cnt), buf)
        }
        Step::Fail(kind) => (Err(IoError::new(kind)), buf),
        Step::Pending => pending().await,
      }
    }
  }
}

/// Runs `fut` on a deterministic executor.
fn block_on<F: Future>(fut: F) -> F::Output {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  Executor::with_driver_clock(driver).block_on(fut)
}

#[test]
fn body_view_keeps_a_left_wider_than_the_address_width() {
  let mut io = ScriptIo::new([Step::Bytes(b"payload".to_vec())]);
  let mut recv = Recv::new();
  block_on(recv.fill(&mut io, 16, None)).expect("fill");
  // A 4 GiB body leaves `left` one past `u32::MAX`. A 32-bit `usize` truncates
  // it to zero, so a truncating view returns nothing and the caller cannot
  // advance the body.
  let view =
    block_on(recv.body_view(&mut io, u64::from(u32::MAX) + 1, 16, None)).expect("body view");
  assert_eq!(view, b"payload");
}

#[test]
fn io_error_keeps_the_consumed_prefix_retired() {
  let mut io = ScriptIo::new([
    Step::Bytes(b"hello world".to_vec()),
    Step::Fail(ErrorKind::ConnectionReset),
  ]);
  let mut recv = Recv::new();
  block_on(recv.fill(&mut io, 16, None)).expect("first fill");
  assert_eq!(recv.data(), b"hello world");
  recv.consume(5);
  assert_eq!(recv.data(), b" world");

  let err = block_on(recv.fill(&mut io, 16, None)).expect_err("read must fail");
  assert!(matches!(err, FrameErr::Io(_)));
  // The failed read produced nothing and the retired prefix stays retired.
  assert_eq!(recv.data(), b" world");
  assert_eq!(recv.avail(), 6);
}

#[test]
fn timeout_poisons_the_window_like_a_dropped_read() {
  let mut io = ScriptIo::new([Step::Bytes(b"head".to_vec()), Step::Pending]);
  let mut recv = Recv::new();
  block_on(recv.fill(&mut io, 16, None)).expect("first fill");
  recv.consume(2);
  assert_eq!(recv.data(), b"ad");

  let err = block_on(recv.fill(&mut io, 16, Some(Duration::from_millis(1))))
    .expect_err("read must time out");
  assert!(matches!(err, FrameErr::Timeout));
  // The timeout dropped the window with the read, so the receiver refuses to
  // resume at a random byte of the stream.
  assert_eq!(recv.avail(), 0);
  let err = block_on(recv.fill(&mut io, 16, None)).expect_err("poisoned window must refuse reads");
  let FrameErr::Io(io_err) = err else {
    panic!("unexpected frame error");
  };
  assert_eq!(io_err.kind(), ErrorKind::ConnectionAborted);
}

#[test]
fn dropped_read_poisons_the_window() {
  let mut io = ScriptIo::new([Step::Bytes(b"hello".to_vec()), Step::Pending]);
  let mut recv = Recv::new();
  block_on(recv.fill(&mut io, 16, None)).expect("first fill");
  recv.consume(2);
  assert_eq!(recv.data(), b"llo");

  {
    let mut fut = pin!(recv.fill(&mut io, 16, None));
    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
  }

  // The dropped future took the window with it; the cursor was zeroed first.
  assert_eq!(recv.avail(), 0);
  assert_eq!(recv.data(), b"");
  let err = block_on(recv.fill(&mut io, 16, None)).expect_err("poisoned window must refuse reads");
  let FrameErr::Io(io_err) = err else {
    panic!("unexpected frame error");
  };
  assert_eq!(io_err.kind(), ErrorKind::ConnectionAborted);
}
