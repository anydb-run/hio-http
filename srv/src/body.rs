//! Streaming response body, deferred head state and sender handle.

use core::{
  cell::{Cell, RefCell},
  future::Future,
};
use std::{borrow::Cow, rc::Rc};

use hio_buf::LocalBuf;
use hio_exec::{Either, select};
// `hio_chan` bounds its item type by `Send`, which `LocalBuf` deliberately is
// not. This single-core channel accepts the zero-copy local block directly and
// never crosses a thread; the endpoints are `!Send` for the same reason.
use hio_sync::{
  Notify, SendError, TrySendError,
  mpsc::{self, Receiver, Sender},
};

use crate::http::{HeaderLi, StatusCode};

/// Terminal outcome of a streaming response body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamOutcome {
  /// Every buffered chunk was written and the stream ended cleanly.
  Completed,
  /// The stream or connection was aborted or cancelled before completion.
  Aborted,
  /// Writing to the underlying transport failed.
  IoErr,
}

/// Summary delivered when a streaming response body finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamDone {
  /// Final HTTP status code written to the wire (including deferred updates).
  pub status: StatusCode,
  /// Payload bytes written across the stream chunks.
  pub byte_cnt: u64,
  /// Terminal outcome of the stream write.
  pub outcome: StreamOutcome,
}

/// One wakeup while a deferred head waits for its release.
enum HeadStep {
  /// The head was released or the last sender dropped.
  Release,
  /// One chunk arrived, or the channel closed.
  Chunk(Option<LocalBuf>),
}

/// Buffers response chunks until the deferred head is released.
///
/// The channel is drained continuously while the head waits, so a producer
/// that fills it before calling [`ChunkTx::write_head`] never blocks the
/// connection. `abort` resolves when the connection or the stream went away;
/// the helper then returns `false` without touching the channel, and it is
/// polled before every wait so a cancelled stream never blocks on a producer
/// that will not run again.
pub(crate) async fn buffer_until_release<A>(
  deferred: &DeferredHead,
  rx: &mut Receiver<LocalBuf>,
  pending: &mut Vec<LocalBuf>,
  abort: A,
) -> bool
where
  A: AsyncFn(),
{
  while !deferred.is_released() && !deferred.is_tx_aborted() && deferred.tx_cnt() != 0 {
    let step = async {
      match select(deferred.notified(), rx.recv()).await {
        Either::Left(()) => HeadStep::Release,
        Either::Right(chunk) => HeadStep::Chunk(chunk),
      }
    };
    match select(abort(), step).await {
      Either::Left(()) => return false,
      Either::Right(HeadStep::Release) => {}
      Either::Right(HeadStep::Chunk(Some(data))) => pending.push(data),
      // `tx_cnt` counts every live sender, so a still-open channel cannot
      // report its senders gone.
      Either::Right(HeadStep::Chunk(None)) => {
        unreachable!("a channel with live senders cannot be closed")
      }
    }
  }
  true
}

/// Error reported when the response stream no longer has a receiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamClosed;

/// Error reported by the non-blocking sender.
///
/// [`ChunkSendErr::Full`] hands the unsent buffer back so the caller can
/// retry on the awaiting path without a clone.
#[derive(Debug)]
pub enum ChunkSendErr {
  /// The channel buffer is full, carrying the unsent buffer.
  Full(LocalBuf),
  /// The connection writer already dropped the receiver.
  Closed,
}

/// Shared state of a deferred response head.
///
/// The writer and every sender clone share this cell. A release or the last
/// sender dropping wakes the writer, so a handler may either release the head
/// explicitly or disappear without deadlocking the connection.
pub(crate) struct DeferredHead {
  /// Whether [`ChunkTx::write_head`] already ran.
  released: Cell<bool>,
  /// Number of live [`ChunkTx`] handles.
  tx_cnt: Cell<usize>,
  /// Single-waiter wake for release or sender-count change.
  notify: Notify,
  /// Whether the stream body receiver was dropped.
  closed: Cell<bool>,
  /// Waiters notified when the stream body receiver drops.
  close_notify: Notify,
  /// Whether the producer explicitly aborted the stream mid-response.
  tx_aborted: Cell<bool>,
  /// Waiter notified when the producer aborts the stream.
  abort_notify: Notify,
  /// Status override applied when the head is encoded.
  status: Cell<Option<StatusCode>>,
  /// Header fields appended when the head is encoded.
  header_li: RefCell<HeaderLi>,
}

impl DeferredHead {
  /// Creates the state for one original sender handle.
  fn new() -> Rc<Self> {
    Rc::new(Self {
      released: Cell::new(false),
      tx_cnt: Cell::new(1),
      notify: Notify::new(),
      closed: Cell::new(false),
      close_notify: Notify::new(),
      tx_aborted: Cell::new(false),
      abort_notify: Notify::new(),
      status: Cell::new(None),
      header_li: RefCell::new(HeaderLi::new()),
    })
  }

  /// Releases the head and wakes the writer.
  fn release(&self) {
    if !self.released.replace(true) {
      self.notify.notify_one();
    }
  }

  /// Registers one sender clone.
  fn tx_inc(&self) {
    self.tx_cnt.set(self.tx_cnt.get() + 1);
  }

  /// Unregisters one sender handle and wakes the writer when the last one is
  /// gone.
  fn tx_dec(&self) {
    let left = self.tx_cnt.get().saturating_sub(1);
    self.tx_cnt.set(left);
    if left == 0 {
      self.notify.notify_one();
    }
  }

  /// Whether the head was released.
  pub(crate) fn is_released(&self) -> bool {
    self.released.get()
  }

  /// Number of live sender handles.
  pub(crate) fn tx_cnt(&self) -> usize {
    self.tx_cnt.get()
  }

  /// Waits for one release or sender-count notification.
  pub(crate) fn notified(&self) -> impl Future<Output = ()> + '_ {
    self.notify.notified()
  }

  /// Marks the stream receiver as dropped and wakes disconnect waiters.
  pub(crate) fn mark_closed(&self) {
    if !self.closed.replace(true) {
      self.close_notify.notify_waiter_li();
    }
  }

  /// Whether the stream receiver was marked closed.
  #[inline]
  pub(crate) fn is_closed(&self) -> bool {
    self.closed.get()
  }

  /// Waits for a stream close notification.
  pub(crate) fn close_notified(&self) -> impl Future<Output = ()> + '_ {
    self.close_notify.notified()
  }

  /// Marks the stream as explicitly aborted by the producer and wakes writers.
  pub(crate) fn mark_tx_aborted(&self) {
    if !self.tx_aborted.replace(true) {
      self.abort_notify.notify_waiter_li();
      self.notify.notify_one();
    }
  }

  /// Whether the producer explicitly aborted the stream.
  #[inline]
  pub(crate) fn is_tx_aborted(&self) -> bool {
    self.tx_aborted.get()
  }

  /// Waits for a producer-initiated abort notification.
  pub(crate) fn abort_notified(&self) -> impl Future<Output = ()> + '_ {
    self.abort_notify.notified()
  }

  /// Appends one field that will be encoded into the head.
  fn push_header(&self, name: impl Into<Cow<'static, str>>, val: impl Into<Cow<'static, str>>) {
    self.header_li.borrow_mut().push((name.into(), val.into()));
  }

  /// Overrides the status encoded into the head.
  fn set_status(&self, status: StatusCode) {
    self.status.set(Some(status));
  }

  /// Applies every late head change to the response parts.
  pub(crate) fn apply(&self, status: &mut StatusCode, header_li: &mut HeaderLi) {
    if let Some(late) = self.status.get() {
      *status = late;
    }
    header_li.extend(self.header_li.borrow_mut().drain(..));
  }
}

/// Sender handle of a streaming response body.
///
/// A handler clones the handle into the task that produces chunks. When the
/// connection writer fails (a client that reset the connection, for example) it
/// drops the receiver, so the next [`ChunkTx::send`] or [`ChunkTx::try_send`]
/// fails and the producer can cancel its work immediately.
///
/// A deferred response may still add headers or change the status until
/// [`ChunkTx::write_head`] runs: the writer encodes the head only after the
/// release, so a write-head barrier above the server can collect `Set-Cookie`
/// fields or a final status first.
pub struct ChunkTx {
  /// Chunks to the writer.
  tx: Sender<LocalBuf>,
  /// Shared deferred-head state.
  head: Rc<DeferredHead>,
}

impl ChunkTx {
  /// Sends one chunk, waiting for room when the channel is full.
  ///
  /// # Errors
  ///
  /// Returns [`StreamClosed`] once the connection writer dropped the body.
  pub async fn send(&self, chunk: impl Into<LocalBuf>) -> Result<(), StreamClosed> {
    self
      .tx
      .send(chunk.into())
      .await
      .map_err(|_: SendError<LocalBuf>| StreamClosed)
  }

  /// Attempts to enqueue one chunk without waiting.
  ///
  /// # Errors
  ///
  /// Returns [`ChunkSendErr::Full`] with the unsent buffer when the channel
  /// has no room, and [`ChunkSendErr::Closed`] once the writer dropped the
  /// body.
  pub fn try_send(&self, chunk: impl Into<LocalBuf>) -> Result<(), ChunkSendErr> {
    self.tx.try_send(chunk.into()).map_err(|err| match err {
      TrySendError::Full(buf) => ChunkSendErr::Full(buf),
      TrySendError::Closed(_) => ChunkSendErr::Closed,
    })
  }

  /// Appends one header field before the head is released.
  ///
  /// A field appended after [`ChunkTx::write_head`] may already have missed the
  /// encoded head; keep head changes before the release.
  pub fn header(&self, name: impl Into<Cow<'static, str>>, val: impl Into<Cow<'static, str>>) {
    self.head.push_header(name, val);
  }

  /// Appends one `Set-Cookie` field before the head is released.
  pub fn set_cookie(&self, val: impl Into<Cow<'static, str>>) {
    self.head.push_header("set-cookie", val);
  }

  /// Replaces the status encoded into the head.
  pub fn set_status(&self, status: StatusCode) {
    self.head.set_status(status);
  }

  /// Aborts the streaming response with an error instead of finishing cleanly.
  ///
  /// Once called, HTTP/1.1 closes the connection without emitting the
  /// terminating `0\r\n\r\n` chunk, and HTTP/2 and HTTP/3 reset the stream.
  /// Any completion callback receives [`StreamOutcome::Aborted`].
  #[inline]
  pub fn abort(&self) {
    self.head.mark_tx_aborted();
  }

  /// Releases the response head of a deferred body without waiting.
  ///
  /// Returns `false` once the connection writer dropped the body. This is the
  /// synchronous half of [`ChunkTx::write_head`], so a `Drop` guard above the
  /// server can still release the head while unwinding or cancelling a task.
  #[must_use]
  pub fn release_head(&self) -> bool {
    if self.is_closed() {
      return false;
    }
    self.head.release();
    true
  }

  /// Releases the response head of a deferred body.
  ///
  /// Chunks sent before this call are buffered by the writer and follow the
  /// head in order. A normal stream ignores it.
  ///
  /// # Errors
  ///
  /// Returns [`StreamClosed`] once the connection writer dropped the body.
  pub async fn write_head(&self) -> Result<(), StreamClosed> {
    if self.release_head() {
      Ok(())
    } else {
      Err(StreamClosed)
    }
  }

  /// Whether the connection writer already dropped the body.
  #[inline]
  pub fn is_closed(&self) -> bool {
    self.tx.is_closed()
  }

  /// Resolves once the connection writer drops the body receiver.
  pub async fn closed(&self) {
    loop {
      if self.head.is_closed() || self.is_closed() {
        return;
      }
      self.head.close_notified().await;
    }
  }
}

impl Clone for ChunkTx {
  #[inline]
  fn clone(&self) -> Self {
    self.head.tx_inc();
    Self {
      tx: self.tx.clone(),
      head: Rc::clone(&self.head),
    }
  }
}

impl Drop for ChunkTx {
  fn drop(&mut self) {
    self.head.tx_dec();
  }
}

/// Marks [`DeferredHead`] closed when the body receiver drops.
pub(crate) struct CloseGuard(Rc<DeferredHead>);

impl Drop for CloseGuard {
  fn drop(&mut self) {
    self.0.mark_closed();
  }
}

/// Optional completion callback carried on [`StreamBody`].
///
/// Fires [`StreamOutcome::Aborted`] if the body is dropped before a writer
/// takes ownership via [`StreamDoneGuard`].
type DoneFn = Box<dyn FnOnce(StreamDone)>;

/// Holder for the optional stream completion callback.
pub(crate) struct DoneHook {
  /// Completion callback.
  f: Option<DoneFn>,
  /// Initial status before a writer tracks updates.
  status: StatusCode,
}

impl DoneHook {
  /// Empty hook.
  fn empty() -> Self {
    Self {
      f: None,
      status: StatusCode::OK,
    }
  }

  /// Extracts the callback so `Drop` will not fire again.
  fn take(&mut self) -> Option<DoneFn> {
    self.f.take()
  }
}

impl Drop for DoneHook {
  fn drop(&mut self) {
    if let Some(f) = self.f.take() {
      f(StreamDone {
        status: self.status,
        byte_cnt: 0,
        outcome: StreamOutcome::Aborted,
      });
    }
  }
}

/// Tracks stream status and byte count for a response writer and fires the
/// completion hook once when the stream finishes or drops.
pub(crate) struct StreamDoneGuard {
  /// Completion callback.
  f: Option<DoneFn>,
  /// Latest known HTTP status.
  status: StatusCode,
  /// Written payload bytes.
  byte_cnt: u64,
}

impl StreamDoneGuard {
  /// Starts tracking from `hook` and the initial response `status`.
  pub(crate) fn new(mut hook: DoneHook, status: StatusCode) -> Self {
    Self {
      f: hook.take(),
      status,
      byte_cnt: 0,
    }
  }

  /// Updates the HTTP status after deferred-head fields are applied.
  #[inline]
  pub(crate) fn set_status(&mut self, status: StatusCode) {
    self.status = status;
  }

  /// Accumulates written payload bytes.
  #[inline]
  pub(crate) fn add_byte(&mut self, len: usize) {
    self.byte_cnt = self.byte_cnt.saturating_add(len as u64);
  }

  /// Fires the completion callback once with `outcome`.
  pub(crate) fn finish(&mut self, outcome: StreamOutcome) {
    if let Some(f) = self.f.take() {
      f(StreamDone {
        status: self.status,
        byte_cnt: self.byte_cnt,
        outcome,
      });
    }
  }
}

impl Drop for StreamDoneGuard {
  fn drop(&mut self) {
    if let Some(f) = self.f.take() {
      f(StreamDone {
        status: self.status,
        byte_cnt: self.byte_cnt,
        outcome: StreamOutcome::Aborted,
      });
    }
  }
}

/// Streaming response body.
///
/// [`StreamBody::channel`] returns the sender and the body together, so a
/// handler can move the sender into a producer task and return the body.
pub struct StreamBody {
  /// Chunks from the producer.
  pub(crate) rx: Receiver<LocalBuf>,
  /// Shared deferred-head state.
  pub(crate) head: Rc<DeferredHead>,
  /// Whether the head waits for an explicit [`ChunkTx::write_head`].
  pub(crate) deferred: bool,
  /// Signals `ChunkTx::closed` when the stream drops.
  pub(crate) close_guard: CloseGuard,
  /// Optional completion callback invoked when the stream ends.
  pub(crate) done_hook: DoneHook,
}

impl StreamBody {
  /// Creates a bounded stream with room for `cap` chunks.
  ///
  /// # Panics
  ///
  /// `cap` must be at least one. A zero-capacity channel could never deliver a
  /// chunk, so the underlying `hio_sync::mpsc::channel` panics instead of
  /// silently promoting the capacity.
  pub fn channel(cap: usize) -> (ChunkTx, Self) {
    let (tx, rx) = mpsc::channel::<LocalBuf>(cap);
    let head = DeferredHead::new();
    (
      ChunkTx {
        tx,
        head: Rc::clone(&head),
      },
      Self {
        rx,
        close_guard: CloseGuard(Rc::clone(&head)),
        head,
        deferred: false,
        done_hook: DoneHook::empty(),
      },
    )
  }

  /// Delays the response head until the producer releases it.
  #[inline]
  pub fn deferred(mut self) -> Self {
    self.deferred = true;
    self
  }

  /// Whether the head waits for an explicit release.
  #[inline]
  pub const fn is_deferred(&self) -> bool {
    self.deferred
  }

  /// Registers a completion callback invoked when the stream finishes or aborts.
  #[inline]
  pub fn on_done(mut self, f: impl FnOnce(StreamDone) + 'static) -> Self {
    chain_done(&mut self.done_hook.f, f);
    self
  }

  /// Registers a completion callback with an explicit fallback status.
  #[inline]
  pub(crate) fn set_on_done(&mut self, status: StatusCode, f: impl FnOnce(StreamDone) + 'static) {
    self.done_hook.status = status;
    chain_done(&mut self.done_hook.f, f);
  }
}

/// Composes a new completion callback after any previously registered one.
fn chain_done(slot: &mut Option<DoneFn>, next: impl FnOnce(StreamDone) + 'static) {
  let wrapped: DoneFn = match slot.take() {
    Some(prev) => Box::new(move |done| {
      prev(done);
      next(done);
    }),
    None => Box::new(next),
  };
  *slot = Some(wrapped);
}
