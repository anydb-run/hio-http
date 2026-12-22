//! Streaming body channel capacity contract.

use hio_buf::LocalBuf;
use hio_srv::{ChunkSendErr, StreamBody};

#[test]
#[should_panic]
fn zero_capacity_panics() {
  // A zero-capacity channel could never deliver a chunk, so the underlying
  // channel rejects it instead of silently promoting the capacity.
  let _ = StreamBody::channel(0);
}

#[test]
fn one_capacity_delivers_one_chunk() {
  let (tx, _body) = StreamBody::channel(1);
  tx.try_send(LocalBuf::from_vec(vec![b'x']))
    .expect("one chunk fits");
  assert!(matches!(
    tx.try_send(LocalBuf::from_vec(vec![b'y'])),
    Err(ChunkSendErr::Full(_))
  ));
}
