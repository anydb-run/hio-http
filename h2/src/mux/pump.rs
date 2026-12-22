//! Writer task shared by the client and the server.

use core::mem;
use std::rc::Rc;

use hio_buf::{LocalBuf, LocalBufMut, WriteRentExt};
use hio_trait::AsyncWriteRentVec;

use crate::mux::send::Env;

/// Frames coalesced into one vectored write.
const WRITE_BATCH_CNT: usize = 64;
/// Payload bytes coalesced into one vectored write.
const WRITE_BATCH_BYTES: usize = 64 * 1024;
/// Exclusive byte ceiling below which a multi-chunk batch is copied into a
/// contiguous scratch buffer and sent with a single `write_all`.
///
/// Kept strictly below 4 KiB so coalesced small frames stay off the `SEND_ZC`
/// zero-copy path while avoiding `writev` overhead.
pub const COALESCE_MAX_BYTES: usize = 4096;

/// Endpoint view of one connection the writer task drives.
pub trait Writer<E>: Env<E> {
  /// Whether the writer must flush the queue, shut the transport down and
  /// stop.
  fn stop(&self) -> bool;

  /// Marks the connection failed after a write error.
  fn fail_write(&self);

  /// Moves queued frames into `batch` and returns their payload byte count.
  fn fill_batch(&self, batch: &mut Vec<LocalBuf>) -> usize {
    let mut st = self.state().borrow_mut();
    let mut total = 0usize;
    while batch.len() < WRITE_BATCH_CNT && total < WRITE_BATCH_BYTES {
      let Some(buf) = st.out.pop() else {
        break;
      };
      total += buf.len();
      batch.push(buf);
    }
    total
  }
}

/// Writer task that drains the outbound queue in order.
///
/// A single-buffer batch goes straight to `write_all` (one `OP_SEND`). A
/// multi-chunk batch strictly smaller than [`COALESCE_MAX_BYTES`] is copied
/// into a reusable contiguous scratch buffer and sent with one `write_all`.
/// Larger multi-chunk batches go through `write_vec_all` so zero-copy payloads
/// keep their separate views without copying.
pub async fn write_pump<W: AsyncWriteRentVec, E, C: Writer<E>>(mut tx: W, conn: Rc<C>) {
  let mut batch = Vec::new();
  let mut scratch = LocalBufMut::new();
  loop {
    // Capture the gate generation before reading the queue so any push racing
    // with an empty drain is observed by `wait(seen)`.
    let seen = conn.write_gate().ver();
    let total = conn.fill_batch(&mut batch);
    if !batch.is_empty() {
      if batch.len() == 1
        && let Some(buf) = batch.pop()
      {
        let (res, _back) = tx.write_all(buf).await;
        if res.is_err() {
          conn.fail_write();
          return;
        }
      } else if total < COALESCE_MAX_BYTES {
        scratch.clear();
        scratch.reserve(total);
        for chunk in batch.drain(..) {
          scratch.put_slice(chunk.as_slice());
        }
        let (res, back) = tx.write_all(mem::take(&mut scratch)).await;
        scratch = back;
        if res.is_err() {
          conn.fail_write();
          return;
        }
      } else {
        let (res, _accepted, mut back) = tx.write_vec_all(mem::take(&mut batch)).await;
        if res.is_err() {
          conn.fail_write();
          return;
        }
        back.clear();
        batch = back;
      }
      continue;
    }
    if conn.stop() {
      let _ = tx.flush().await;
      let _ = tx.shutdown().await;
      return;
    }
    conn.write_gate().wait(seen).await;
  }
}
