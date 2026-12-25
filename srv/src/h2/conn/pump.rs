//! Reader, writer and drain tasks of one HTTP/2 connection.

use core::{cell::RefCell, pin::pin};
use std::{net::SocketAddr, rc::Rc, time::Duration};

use hio_exec::{Either, now_ns, select, sleep_until, timeout, timeout_at};
use hio_h2::{
  frame::{
    CODE_CANCEL, CODE_FRAME_SIZE, CODE_NO_ERROR, FRAME_GOAWAY, Frame, FrameReader, frame_buf,
    goaway_payload, read_frame_bounded,
  },
  gate::Gate,
  mux::{pump::Writer, send::Env},
};
use hio_signal::ShutdownFlag;
use hio_sync::Notify;
use hio_trait::{AsyncReadRent, ErrorKind, IoError, IoResult};

use super::{
  dispatch::{RequestEnv, ServerRole, Shared},
  lifecycle::reset_stream,
  state::{ServerExtra, ServerSide, State, read_watchdog},
};
use crate::{
  error::SrvError,
  h2::H2Cfg,
  layer::Service,
  server::{App, dur_to_ns, wait_shutdown},
};

/// Reader task that turns frames into per-stream work.
pub(crate) async fn read_pump<R, S, C>(
  mut rx: R,
  shared: Rc<Shared>,
  router: Rc<App<S, C>>,
  cfg: H2Cfg,
  peer: SocketAddr,
  alt_svc: Option<&'static str>,
) where
  R: AsyncReadRent + 'static,
  S: 'static,
  C: Service<S> + 'static,
{
  let env = RequestEnv {
    router,
    cfg,
    peer,
    alt_svc,
  };
  let mut fr = FrameReader::new();
  loop {
    match read_next(&mut rx, &mut fr, &shared, &env).await {
      Ok(Some(frame)) => {
        if !shared.handle_frame(frame, &env) {
          return;
        }
      }
      Ok(None) => {
        shared.fail_link();
        return;
      }
      Err(err) => {
        // A frame above the advertised size still leaves a readable transport,
        // so the peer gets a `GOAWAY`; every other failure means the link is
        // gone and no frame can reach the peer anymore.
        if err.kind() == ErrorKind::InvalidData {
          shared.fail_conn(&env, CODE_FRAME_SIZE);
        } else {
          shared.fail_link();
        }
        return;
      }
    }
  }
}

/// Keep one transport read alive across stream timeouts. Cancelling a read
/// would lose its in-flight buffer and poison the frame reader.
async fn read_next<R, S, C>(
  rx: &mut R,
  fr: &mut FrameReader,
  shared: &Rc<Shared>,
  env: &RequestEnv<S, C>,
) -> IoResult<Option<Frame>>
where
  R: AsyncReadRent,
  S: 'static,
  C: Service<S> + 'static,
{
  let mut read = pin!(read_frame_bounded(rx, fr, Some(env.cfg.head_timeout)));
  let idle = env
    .cfg
    .read_timeout
    .map(|dur| (now_ns().saturating_add(dur_to_ns(dur)), dur));
  loop {
    let (body, watch) = {
      let st = shared.state.borrow();
      if st.closed {
        return Ok(None);
      }
      let body = st
        .extra
        .deadline
        .first_key_value()
        .map(|(&id, &at)| (id, at));
      (body, read_watchdog(&st))
    };
    // Race only the earliest deadline. Expiring a body never refreshes idle
    // time or cancels a handler whose request has already finished arriving.
    if let Some((id, at)) = body
      && idle.is_none_or(|(limit, _)| at <= limit)
    {
      if let Either::Right(frame) = select(sleep_until(at), &mut read).await {
        return frame;
      }
      let mut st = shared.state.borrow_mut();
      if st.closed {
        return Ok(None);
      }
      let Some(slot) = st.stream_map.get(&id).cloned() else {
        st.extra.deadline.remove(&id);
        continue;
      };
      if let Some(queue) = slot.extra.req_queue.borrow_mut().take() {
        st.extra.deadline.remove(&id);
        slot.extra.body_timed_out.set(true);
        queue.fail(SrvError::Timeout);
        continue;
      }
      if !reset_stream(&mut ServerRole { shared, env }, &mut st, &slot, CODE_CANCEL) {
        return Ok(None);
      }
      continue;
    }
    let Some((at, dur)) = idle else {
      return read.await;
    };
    let result = if watch {
      timeout_at(at, read).await
    } else {
      // A response is still running. Start a fresh keep-alive wait only
      // when the last response finishes without another incoming frame.
      if let Either::Left(frame) = select(&mut read, wait_drain(shared)).await {
        return frame;
      }
      timeout(dur, read).await
    };
    return result.map_err(|_| IoError::new(ErrorKind::TimedOut))?;
  }
}

impl Env<ServerSide> for Shared {
  type X = ServerExtra;

  fn state(&self) -> &RefCell<State> {
    &self.state
  }

  fn send_gate(&self) -> &Gate {
    &self.send_gate
  }

  fn write_gate(&self) -> &Gate {
    &self.write_gate
  }

  fn aborted(&self, extra: &ServerSide) -> bool {
    extra.aborted.get()
  }
}

impl Writer<ServerSide> for Shared {
  fn stop(&self) -> bool {
    // A drained `GOAWAY` lets the writer flush and leave; a closed connection
    // also leaves at once, so the queued `GOAWAY` of a failed connection still
    // reaches the peer before the transport shuts down.
    let st = self.state.borrow();
    st.closed || (st.goaway && st.stream_map.is_empty())
  }

  fn fail_write(&self) {
    let mut st = self.state.borrow_mut();
    if st.closed {
      return;
    }
    st.closed = true;
    self.abort_all(&mut st);
    drop(st);
    self.write_gate.bump();
  }
}

/// Watches the shutdown latch and drains the connection with `GOAWAY`.
pub(crate) async fn control(
  shared: Rc<Shared>,
  flag: Option<ShutdownFlag>,
  notify: Rc<Notify>,
  drain: Duration,
) {
  wait_shutdown(flag, notify).await;
  {
    let mut st = shared.state.borrow_mut();
    if st.closed {
      return;
    }
    st.goaway = true;
    // Latch the first reported id: a later connection error must not raise it.
    let last = match st.extra.goaway_last {
      Some(last) => last,
      None => {
        let last = st.ids.last();
        st.extra.goaway_last = Some(last);
        last
      }
    };
    let payload = goaway_payload(last, CODE_NO_ERROR);
    st.out.push(frame_buf(FRAME_GOAWAY, 0, 0, &payload));
  }
  shared.write_gate.bump();
  shared.send_gate.bump();
  if timeout(drain, wait_drain(&shared)).await.is_err() {
    // The drain window expired: abort whatever is left and let the connection
    // task stop the writer even if its transport write is stuck.
    let mut st = shared.state.borrow_mut();
    if !st.closed {
      st.closed = true;
      shared.abort_all(&mut st);
    }
  }
  // On a natural drain the writer sees `goaway` with an empty stream table and
  // flushes the queued `GOAWAY` itself; the bump wakes it for both paths.
  shared.write_gate.bump();
  shared.send_gate.bump();
}

/// Resolves once the connection state is closed.
pub(crate) async fn wait_closed(shared: Rc<Shared>) {
  shared
    .write_gate
    .wait_for(|| shared.state.borrow().closed.then_some(()))
    .await
}

/// Resolves once every accepted stream finished.
async fn wait_drain(shared: &Shared) {
  shared
    .drain_gate
    .wait_for(|| shared.state.borrow().stream_map.is_empty().then_some(()))
    .await
}
