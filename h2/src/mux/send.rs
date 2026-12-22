//! `DATA` streaming shared by the client and the server.

use core::{cell::RefCell, future::poll_fn, task::Poll};
use std::rc::Rc;

use hio_buf::LocalBuf;

use crate::{
  frame::{FLAG_END_STREAM, FRAME_DATA, frame_buf},
  gate::Gate,
  mux::conn::{Conn, Fail, Slot},
};

/// Why one body buffer stopped streaming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendEnd {
  /// Every byte was queued.
  Done,
  /// The connection closed before the body finished.
  Closed,
  /// The stream was aborted.
  Aborted,
}

/// Endpoint view of the shared connection that the mux tasks drive.
///
/// Both endpoint halves implement it once; the writer task and the body sender
/// build on it.
pub trait Env<E> {
  /// Endpoint-specific connection state.
  type X;

  /// Multiplexer state.
  fn state(&self) -> &RefCell<Conn<E, Self::X>>;

  /// Gate woken by `WINDOW_UPDATE` and settings changes.
  fn send_gate(&self) -> &Gate;

  /// Gate woken by queued frames.
  fn write_gate(&self) -> &Gate;

  /// Failure the stream already observed.
  fn stream_fail(&self, _extra: &E) -> Option<Fail> {
    None
  }

  /// Whether the stream was aborted by the peer or the connection.
  fn aborted(&self, _extra: &E) -> bool {
    false
  }
}

/// Per-stream hook publishing the body prefix already queued.
pub trait SendSlot {
  /// Records the offset queued so far and keeps the body for a later resume.
  fn queued(&self, off: usize, data: &LocalBuf);
}

/// Yields once so the other streams of the connection can queue frames.
async fn yield_once() {
  let mut done = false;
  poll_fn(|cx| {
    if done {
      Poll::Ready(())
    } else {
      done = true;
      cx.waker().wake_by_ref();
      Poll::Pending
    }
  })
  .await;
}

/// Streams `data` as `DATA` frames, waiting for flow-control credit.
///
/// `off` continues a send whose future was cancelled after queueing that many
/// bytes. The send waits on the connection gate when either window is
/// exhausted and resumes as soon as a `WINDOW_UPDATE` or a settings change
/// wakes it. A non-zero `fair_cnt` yields after that many frames, so a large
/// buffered body does not starve the other streams waiting for the same
/// connection window.
pub async fn send_body<S, E>(
  env: &S,
  slot: &Rc<Slot<E>>,
  data: &LocalBuf,
  off: usize,
  end_stream: bool,
  fair_cnt: usize,
) -> Result<SendEnd, Fail>
where
  E: SendSlot,
  S: Env<E>,
{
  let total = data.len();
  let mut pos = off;
  let mut sent_end = false;
  let mut frame_cnt = 0usize;
  let mut seen = env.send_gate().ver();
  loop {
    if env.aborted(&slot.extra) {
      return Ok(SendEnd::Aborted);
    }
    if let Some(fail) = env.stream_fail(&slot.extra) {
      return Err(fail);
    }
    let allowed = {
      let st = env.state().borrow();
      if st.closed {
        return Ok(SendEnd::Closed);
      }
      let win = st.flow.send.min(slot.flow.send.get()).max(0) as usize;
      win.min(st.peer_max_frame).min(total - pos)
    };
    if allowed == 0 {
      if pos == total {
        break;
      }
      env.send_gate().wait(seen).await;
      seen = env.send_gate().ver();
      continue;
    }
    let last = pos + allowed == total;
    let flag = if end_stream && last {
      FLAG_END_STREAM
    } else {
      0
    };
    {
      let mut st = env.state().borrow_mut();
      if st.closed {
        return Ok(SendEnd::Closed);
      }
      if env.aborted(&slot.extra) {
        return Ok(SendEnd::Aborted);
      }
      st.flow.send -= allowed as i64;
      let send_win = slot.flow.send.get() - allowed as i64;
      slot.flow.send.set(send_win);
      st.out.push_data(slot.id, data, pos, allowed, flag);
    }
    env.write_gate().bump();
    if flag != 0 {
      sent_end = true;
    }
    pos += allowed;
    // Publishing after the queue push means a cancelled future leaves the
    // exact prefix it already handed to the writer.
    slot.extra.queued(pos, data);
    if fair_cnt != 0 {
      frame_cnt += 1;
      if frame_cnt == fair_cnt && pos < total {
        frame_cnt = 0;
        yield_once().await;
      }
    }
  }
  if end_stream && !sent_end {
    let mut st = env.state().borrow_mut();
    if st.closed {
      return Ok(SendEnd::Closed);
    }
    if env.aborted(&slot.extra) {
      return Ok(SendEnd::Aborted);
    }
    st.out
      .push(frame_buf(FRAME_DATA, FLAG_END_STREAM, slot.id, &[]));
    drop(st);
    env.write_gate().bump();
  }
  Ok(SendEnd::Done)
}
