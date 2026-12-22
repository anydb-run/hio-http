//! Prefixed read and vectored-read behaviour.

use core::{
  future::Future,
  pin::pin,
  task::{Context, Poll, Waker},
};

use hio_buf::LocalBufMut;
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, BufResult, ErrorKind, IoBufMut, IoError, IoVecBufMut,
};

use super::{PREFIX_VEC_CNT, PrefixedIo};

/// Transport that is never reached: the prefix answers every read.
struct NullIo;

impl AsyncReadRent for NullIo {
  async fn read<B: IoBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }
}

impl AsyncReadRentVec for NullIo {
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }
}

/// Polls a future that must finish without ever parking.
fn poll_ready<F: Future>(fut: F) -> F::Output {
  let mut fut = pin!(fut);
  let mut cx = Context::from_waker(Waker::noop());
  match fut.as_mut().poll(&mut cx) {
    Poll::Ready(out) => out,
    Poll::Pending => panic!("prefix-only read parked"),
  }
}

#[test]
fn read_vec_reaches_segments_past_the_stack_table() {
  let mut prefix = LocalBufMut::with_cap(4);
  prefix.put_slice(b"h2!!");
  let mut io = PrefixedIo::new(NullIo, prefix);
  let mut seg_li = (0..PREFIX_VEC_CNT)
    .map(|_| LocalBufMut::new())
    .collect::<Vec<_>>();
  seg_li.push(LocalBufMut::with_cap(2));
  seg_li.push(LocalBufMut::with_cap(2));
  let (res, seg_li) = poll_ready(io.read_vec(seg_li));
  assert_eq!(res.expect("prefix fits the trailing segments"), 4);
  assert_eq!(seg_li[PREFIX_VEC_CNT].as_slice(), b"h2");
  assert_eq!(seg_li[PREFIX_VEC_CNT + 1].as_slice(), b"!!");
}
