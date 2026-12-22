//! HTTP/2 connection handle, stream creation and shutdown.

use core::{
  cell::{Cell, RefCell},
  marker::PhantomData,
};
use std::rc::Rc;

use hio_buf::{LocalBuf, LocalBufMut};
use hio_exec::{JoinHandle, try_spawn_local};
use hio_h2::{
  hpack::{ENTRY_OVERHEAD, MAX_DYNAMIC_TABLE_SIZE},
  mux::{
    conn::{Fail, Role},
    pump::write_pump,
  },
};

use super::{
  CODE_CANCEL, CODE_NO_ERROR, CODE_REFUSED, FRAME_GOAWAY, Gate, H2Io, INITIAL_WINDOW, PREFACE,
  SETTING_ENABLE_PUSH, SETTING_HEADER_TABLE, SETTING_INITIAL_WINDOW, TXT_CLOSED, TXT_GOAWAY,
  TXT_HEAD_LIMIT, TXT_NO_STREAM, frame_buf, goaway_payload,
  head::valid_request,
  pump::read_pump,
  setting_frame,
  state::{Shared, StreamSlot, new_slot, new_state},
  stream::H2Stream,
};
use crate::{
  error::{ReqError, Result},
  h1::HeaderRef,
};

/// Single-core HTTP/2 client connection.
///
/// Construction writes the client preface and the initial `SETTINGS`, then
/// spawns exactly one reader and one writer task on the current executor.
pub struct H2Conn<S: H2Io> {
  /// State shared with the tasks and every stream handle.
  shared: Rc<Shared>,
  /// Join handle of the reader task, aborted by [`H2Conn::close`].
  read_task: RefCell<Option<JoinHandle<()>>>,
  /// Join handle of the writer task, left to drain on close.
  write_task: RefCell<Option<JoinHandle<()>>>,
  /// Keeps the transport type in the signature.
  _io: PhantomData<S>,
}

impl<S: H2Io> H2Conn<S> {
  /// Opens a connection over `io`.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::Exec`] when no executor is entered on this thread.
  pub fn new(io: S) -> Result<Self> {
    let (rx, tx) = io.into_half();
    let shared = Rc::new(Shared {
      state: RefCell::new(new_state()),
      rx_seq: Cell::new(0),
      send_gate: Gate::new(),
      write_gate: Gate::new(),
    });
    {
      let mut st = shared.state.borrow_mut();
      st.out.push(LocalBuf::from_static(PREFACE));
      st.out.push(setting_frame(&[
        (SETTING_HEADER_TABLE, MAX_DYNAMIC_TABLE_SIZE as u32),
        (SETTING_ENABLE_PUSH, 0),
        (SETTING_INITIAL_WINDOW, INITIAL_WINDOW as u32),
      ]));
    }
    let read_task = try_spawn_local(read_pump(rx, Rc::clone(&shared)))?;
    let write_task = match try_spawn_local(write_pump(tx, Rc::clone(&shared))) {
      Ok(write_task) => write_task,
      // The reader owns half of an `Rc` cycle and would run unreachable, so a
      // failed writer spawn aborts it before the error is reported.
      Err(err) => {
        read_task.abort();
        return Err(err.into());
      }
    };
    Ok(Self {
      shared,
      read_task: RefCell::new(Some(read_task)),
      write_task: RefCell::new(Some(write_task)),
      _io: PhantomData,
    })
  }

  /// Whether the connection accepts another request.
  pub fn is_usable(&self) -> bool {
    let st = self.shared.state.borrow();
    !st.closed && !st.goaway && st.peer_max_stream > 0
  }

  /// Whether the peer sent `GOAWAY`.
  pub fn goaway_received(&self) -> bool {
    self.shared.state.borrow().goaway
  }

  /// Number of streams still tracked by the connection.
  pub fn active_cnt(&self) -> usize {
    self.shared.state.borrow().stream_map.len()
  }

  /// Monotonic count of decoded wire frames received on this connection.
  #[inline]
  pub(crate) fn rx_seq(&self) -> u64 {
    self.shared.rx_seq.get()
  }

  /// Opens one request stream and queues its `HEADERS` block.
  ///
  /// `header_li` must contain `:method`, `:scheme` and `:path`. `end_stream`
  /// sends `END_STREAM` on the last header
  /// frame, which is the case of a request without a body. When the peer
  /// concurrent stream limit is already reached, the call waits on the send
  /// gate until a stream ends, so the caller is throttled instead of failing.
  ///
  /// Regular fields are not re-validated here: the request builder filters and
  /// checks each one before the head reaches this call, so a direct caller must
  /// hold every regular field to the same HTTP/2 field grammar.
  ///
  /// # Errors
  ///
  /// Returns [`ReqError::InvalidHeader`] for malformed pseudo-headers and
  /// [`ReqError::H2`] once the connection is closed or received `GOAWAY`, the
  /// head exceeds the peer advertised `SETTINGS_MAX_HEADER_LIST_SIZE`.
  pub async fn start_request(
    &self,
    header_li: &[HeaderRef<'_>],
    end_stream: bool,
  ) -> Result<H2Stream> {
    let is_head = valid_request(header_li)?;
    // RFC 9113 section 6.5.2 accounts `name + value + 32` bytes per field
    // against `SETTINGS_MAX_HEADER_LIST_SIZE`. The check runs before encoding
    // because a dropped block would leave its entries inside the HPACK dynamic
    // table without the peer ever seeing them.
    let head_size = header_li
      .iter()
      .map(|field| field.name.len() + field.val.len() + ENTRY_OVERHEAD)
      .sum::<usize>();
    let slot = loop {
      let seen = self.shared.send_gate.ver();
      if let Some(slot) = self.try_start(header_li, end_stream, head_size, is_head)? {
        break slot;
      }
      self.shared.send_gate.wait(seen).await;
    };
    self.shared.write_gate.bump();
    Ok(H2Stream {
      shared: Rc::clone(&self.shared),
      slot,
      poisoned: false,
    })
  }

  /// Queues one `HEADERS` block when a concurrency slot is free.
  ///
  /// Returns `Ok(None)` when the peer concurrent stream limit is reached, so
  /// the caller waits for a slot instead of failing.
  fn try_start(
    &self,
    header_li: &[HeaderRef<'_>],
    end_stream: bool,
    head_size: usize,
    is_head: bool,
  ) -> Result<Option<Rc<StreamSlot>>> {
    let mut st = self.shared.state.borrow_mut();
    if st.closed {
      return Err(ReqError::H2 {
        code: CODE_CANCEL,
        detail: TXT_CLOSED,
      });
    }
    if st.goaway {
      return Err(ReqError::H2 {
        code: CODE_REFUSED,
        detail: TXT_GOAWAY,
      });
    }
    // RFC 9113 section 6.5.2 allows a zero stream limit; no slot can ever free
    // up, so waiting on the gate would hang the caller forever.
    if st.peer_max_stream == 0 {
      return Err(ReqError::H2 {
        code: CODE_REFUSED,
        detail: TXT_NO_STREAM,
      });
    }
    // RFC 9113 section 5.1.2: "Streams that are in the 'open' state or in
    // either of the 'half-closed' states count toward the maximum number of
    // streams that an endpoint is permitted to open." A stream leaves
    // `stream_map` only after both directions ended, so the map length is
    // exactly that count: a request whose `END_STREAM` already left still
    // holds a slot while its half-closed response side stays open.
    if st.stream_map.len() >= st.peer_max_stream as usize {
      return Ok(None);
    }
    if head_size > st.peer_max_head {
      return Err(ReqError::H2 {
        code: CODE_CANCEL,
        detail: TXT_HEAD_LIMIT,
      });
    }
    let Some(id) = st.ids.alloc() else {
      return Err(ReqError::H2 {
        code: CODE_REFUSED,
        detail: TXT_GOAWAY,
      });
    };
    let mut block = LocalBufMut::new();
    for field in header_li {
      st.encoder.encode_header(&mut block, field.name, field.val);
    }
    let block = block.freeze();
    let slot = Rc::new(new_slot(id, st.peer_win, !is_head));
    slot.local_end.set(end_stream);
    st.stream_map.insert(id, Rc::clone(&slot));
    let new_slot = slot;
    let max = st.peer_max_frame;
    st.out.push_head(id, &block, end_stream, max);
    Ok(Some(new_slot))
  }

  /// Closes the connection and fails every active stream.
  ///
  /// A `GOAWAY` frame is queued for the peer, the reader task stops, and the
  /// writer task drains what is already queued before shutting the transport
  /// down. Stream handles observe [`ReqError::H2`] with [`CODE_CANCEL`].
  pub fn close(&self) {
    {
      let mut st = self.shared.state.borrow_mut();
      if !st.closed {
        st.closed = true;
        let fail = Fail {
          code: CODE_CANCEL,
          detail: TXT_CLOSED,
          link_eof: false,
        };
        let mut role = self.shared.role();
        role.fail_all(&mut st, fail);
        let payload = goaway_payload(0, CODE_NO_ERROR);
        st.out.push(frame_buf(FRAME_GOAWAY, 0, 0, &payload));
      }
    }
    self.shared.write_gate.bump();
    if let Some(handle) = self.read_task.borrow_mut().take() {
      handle.abort();
    }
  }
}

impl<S: H2Io> Drop for H2Conn<S> {
  fn drop(&mut self) {
    self.close();
    // The writer keeps draining the queue while the executor runs; detaching
    // the handle lets it finish even after this connection value is gone.
    let _ = self.write_task.borrow_mut().take();
  }
}
