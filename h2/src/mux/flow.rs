//! Flow-control accounting shared by the client and the server.

use core::cell::Cell;

use crate::frame::{INITIAL_WINDOW, MAX_WINDOW};

/// Connection-level windows and the receive credit waiting for a
/// `WINDOW_UPDATE`.
///
/// Every received payload byte is accounted against the receive window on
/// arrival and becomes pending credit. The credit is folded back into the
/// window and acknowledged once half a window accumulated, so one
/// `WINDOW_UPDATE` covers a burst of frames instead of one frame each.
#[derive(Debug, Clone, Copy)]
pub struct ConnFlow {
  /// Bytes this endpoint may still send.
  pub send: i64,
  /// Bytes the peer may still send.
  pub recv: i64,
  /// Initial receive window used to size the half-window update threshold.
  pub recv_init: i64,
  /// Received bytes whose credit is not acknowledged yet.
  pub credit: usize,
}

impl ConnFlow {
  /// Creates a connection with the default 65535-byte windows.
  #[must_use]
  pub const fn new() -> Self {
    Self::with_recv_win(INITIAL_WINDOW)
  }

  /// Creates a connection with an explicit receive window.
  #[must_use]
  pub const fn with_recv_win(recv: i64) -> Self {
    Self {
      send: INITIAL_WINDOW,
      recv,
      recv_init: recv,
      credit: 0,
    }
  }

  /// Accounts one received payload against the receive window.
  ///
  /// Returns `false`, leaving the state untouched, when the payload overruns
  /// the window; the caller turns that into a connection error.
  pub fn spend(&mut self, len: i64) -> bool {
    if len > self.recv {
      return false;
    }
    self.recv -= len;
    self.credit += len as usize;
    true
  }

  /// Adds a peer `WINDOW_UPDATE` increment to the send window.
  ///
  /// Returns `false` when the window would pass the 31-bit ceiling.
  pub fn grant(&mut self, inc: u32) -> bool {
    let next = self.send + i64::from(inc);
    if next > MAX_WINDOW {
      return false;
    }
    self.send = next;
    true
  }

  /// Whether the pending receive credit reached half a window.
  #[inline]
  #[must_use]
  pub fn due(&self) -> bool {
    let half = (self.recv_init.max(1) as usize).div_ceil(2);
    self.credit >= half
  }

  /// Moves `len` credited bytes back into the receive window.
  ///
  /// A caller that acknowledges a payload immediately, without batching, drops
  /// it from the pending credit instead of leaving it for [`ConnFlow::take`].
  pub fn return_credit(&mut self, len: usize) {
    self.credit -= len;
    self.recv += len as i64;
  }

  /// Folds every pending byte back into the receive window.
  ///
  /// Returns the increment to announce in a connection `WINDOW_UPDATE`, or
  /// `None` when nothing is pending.
  pub fn take(&mut self) -> Option<usize> {
    let inc = self.credit;
    if inc == 0 {
      return None;
    }
    self.credit = 0;
    self.recv += inc as i64;
    Some(inc)
  }
}

impl Default for ConnFlow {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}

/// Windows and receive credit of one stream.
#[derive(Debug)]
pub struct StreamFlow {
  /// Bytes this endpoint may still send on the stream.
  pub send: Cell<i64>,
  /// Bytes the peer may still send on the stream.
  pub recv: Cell<i64>,
  /// Initial receive window used to size the half-window update threshold.
  pub recv_init: i64,
  /// Received bytes whose credit is not acknowledged yet.
  pub credit: Cell<usize>,
}

impl StreamFlow {
  /// Creates the flow-control cells of a fresh stream.
  #[must_use]
  pub fn new(send: i64) -> Self {
    Self::with_recv_win(send, INITIAL_WINDOW)
  }

  /// Creates the flow-control cells of a stream with an explicit receive window.
  #[must_use]
  pub fn with_recv_win(send: i64, recv: i64) -> Self {
    Self {
      send: Cell::new(send),
      recv: Cell::new(recv),
      recv_init: recv,
      credit: Cell::new(0),
    }
  }

  /// Accounts `len` received payload bytes.
  ///
  /// Returns `false`, leaving the window untouched, when the payload overruns
  /// it.
  #[inline]
  pub fn spend(&self, len: i64) -> bool {
    let left = self.recv.get();
    if len > left {
      return false;
    }
    self.recv.set(left - len);
    true
  }

  /// Adds a peer `WINDOW_UPDATE` increment to the send window.
  ///
  /// Returns `false` when the window would pass the 31-bit ceiling.
  pub fn grant(&self, inc: u32) -> bool {
    let next = self.send.get() + i64::from(inc);
    if next > MAX_WINDOW {
      return false;
    }
    self.send.set(next);
    true
  }

  /// Accumulates `len` consumed bytes, acknowledging them once a half window
  /// is due.
  ///
  /// Returns the increment to announce in a stream `WINDOW_UPDATE`; the window
  /// is already increased in that case.
  pub fn consume(&self, len: usize) -> Option<usize> {
    if len == 0 {
      return None;
    }
    let next = self.credit.get() + len;
    let half = ((self.recv_init / 2).max(1)) as usize;
    if next >= half {
      self.credit.set(0);
      self.recv.set(self.recv.get() + next as i64);
      Some(next)
    } else {
      self.credit.set(next);
      None
    }
  }
}

impl Default for StreamFlow {
  #[inline]
  fn default() -> Self {
    Self::new(INITIAL_WINDOW)
  }
}
