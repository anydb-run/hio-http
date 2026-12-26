//! File-backed response transfer: kernel `send_file_exact` on plaintext TCP
//! and bounded `64 KiB` positional reads for TLS, HTTP/2, HTTP/3, and mocks.

#[cfg(unix)]
use core::any::TypeId;
#[cfg(unix)]
use core::mem::ManuallyDrop;
use core::{
  cell::RefCell,
  ffi::c_void,
  future::Future,
  marker::{PhantomData, PhantomPinned},
  mem::{self, MaybeUninit, align_of, size_of},
  pin::Pin,
  ptr,
  result::Result as StdResult,
  task::{Context, Poll},
};
#[cfg(not(unix))]
use std::io::{Read, Seek, SeekFrom};
use std::{fs::File, io::ErrorKind as StdErrorKind};
#[cfg(unix)]
use std::{
  os::{
    fd::{AsFd, AsRawFd, RawFd},
    unix::fs::FileExt,
  },
  rc::Rc,
};

use hio_exec::try_spawn_blocking;
#[cfg(unix)]
use hio_fs::send_file_exact;
use hio_tcp::TcpStream;
#[cfg(feature = "tls")]
use hio_tls::{TlsIo, TlsStream};
#[cfg(unix)]
use hio_trait::{AsDriverFile, AsDriverSock, FsDriver};
use hio_trait::{
  AsyncReadRent, AsyncReadRentVec, AsyncWriteRent, AsyncWriteRentVec, BufResult, ErrorKind,
  FsExtDriver, IoBuf, IoBufMut, IoError, IoResult, IoVecBuf, IoVecBufMut, SendFileDriver,
  TcpDriver,
};

use crate::error::{Result, SrvError};
#[cfg(feature = "h2")]
use crate::h2::PrefixedIo;

/// Bounded chunk size used when reading [`crate::Body::File`] in userspace.
const FILE_CHUNK_SIZE: usize = 64 * 1024;

/// Maximum number of reusable `64 KiB` scratch buffers cached per core thread.
const FILE_SCRATCH_POOL_MAX: usize = 4;

/// Byte capacity reserved inline for [`SendFileFut`] before spilling to heap.
const SEND_FILE_INLINE_BYTES: usize = 512;

thread_local! {
  static FILE_SCRATCH_POOL: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}

type PollSendFileFn = unsafe fn(*mut c_void, &mut Context<'_>) -> Poll<Result<bool>>;
type DropSendFileFn = unsafe fn(*mut c_void);
type BoxedSendFileFut<'a> = Pin<Box<dyn Future<Output = Result<bool>> + 'a>>;

#[repr(C, align(16))]
struct InlineSlot([u128; SEND_FILE_INLINE_BYTES / size_of::<u128>()]);

/// Polls an inline-stored concrete `SendFileFut` future.
unsafe fn poll_inline<F: Future<Output = Result<bool>>>(
  ptr: *mut c_void,
  cx: &mut Context<'_>,
) -> Poll<Result<bool>> {
  // SAFETY: caller ensures `ptr` points to a pinned, initialized `F`.
  let fut = unsafe { Pin::new_unchecked(&mut *ptr.cast::<F>()) };
  fut.poll(cx)
}

/// Drops an inline-stored concrete `SendFileFut` future in place.
unsafe fn drop_inline<F>(ptr: *mut c_void) {
  // SAFETY: caller drops the initialized `F` exactly once inside `Drop`.
  unsafe { ptr::drop_in_place(ptr.cast::<F>()) };
}

/// Polls a boxed fallback `SendFileFut` stored inside `InlineSlot`.
unsafe fn poll_boxed(ptr: *mut c_void, cx: &mut Context<'_>) -> Poll<Result<bool>> {
  // SAFETY: caller ensures `ptr` points to an initialized `BoxedSendFileFut`.
  let fut = unsafe { &mut *ptr.cast::<BoxedSendFileFut<'_>>() };
  fut.as_mut().poll(cx)
}

/// Drops a boxed fallback `SendFileFut` stored inside `InlineSlot`.
unsafe fn drop_boxed(ptr: *mut c_void) {
  // SAFETY: caller drops the initialized `BoxedSendFileFut` once inside `Drop`.
  unsafe { ptr::drop_in_place(ptr.cast::<BoxedSendFileFut<'_>>()) };
}

/// Type-erased zero-copy future kept inline on the stack when it fits.
pub(crate) struct SendFileFut<'a> {
  slot: MaybeUninit<InlineSlot>,
  poll: PollSendFileFn,
  drop_fn: DropSendFileFn,
  _life: PhantomData<&'a ()>,
  _pinned: PhantomPinned,
}

impl<'a> SendFileFut<'a> {
  /// Places `fut` inline in the stack slot when size and alignment fit,
  /// spilling to a heap box only for oversized custom driver futures.
  #[inline]
  pub(crate) fn new<F: Future<Output = Result<bool>> + 'a>(fut: F) -> Self {
    let mut slot = MaybeUninit::<InlineSlot>::uninit();
    if size_of::<F>() <= size_of::<InlineSlot>() && align_of::<F>() <= align_of::<InlineSlot>() {
      // SAFETY: size and alignment checks above guarantee `slot` can hold `F`;
      // routing through `c_void` preserves alignment without false lints.
      unsafe {
        slot.as_mut_ptr().cast::<c_void>().cast::<F>().write(fut);
      }
      Self {
        slot,
        poll: poll_inline::<F>,
        drop_fn: drop_inline::<F>,
        _life: PhantomData,
        _pinned: PhantomPinned,
      }
    } else {
      let boxed: BoxedSendFileFut<'a> = Box::pin(fut);
      // SAFETY: `BoxedSendFileFut` is a 16-byte wide pointer whose size and
      // alignment always fit inside the 512-byte `align(16)` `InlineSlot`.
      unsafe {
        slot
          .as_mut_ptr()
          .cast::<c_void>()
          .cast::<BoxedSendFileFut<'a>>()
          .write(boxed);
      }
      Self {
        slot,
        poll: poll_boxed,
        drop_fn: drop_boxed,
        _life: PhantomData,
        _pinned: PhantomPinned,
      }
    }
  }
}

impl Future for SendFileFut<'_> {
  type Output = Result<bool>;

  fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
    // SAFETY: `self` is pinned and `slot` stays pinned in place until `Drop`.
    let this = unsafe { self.get_unchecked_mut() };
    // SAFETY: `slot` holds an initialized future compatible with `this.poll`.
    unsafe { (this.poll)(this.slot.as_mut_ptr().cast::<c_void>(), cx) }
  }
}

impl Drop for SendFileFut<'_> {
  fn drop(&mut self) {
    // SAFETY: `slot` holds an initialized value dropped once here.
    unsafe { (self.drop_fn)(self.slot.as_mut_ptr().cast::<c_void>()) };
  }
}

/// Type-erased zero-copy hook installed when [`crate::Server::with_send_file`] is enabled.
pub(crate) type SendFileHook<D> =
  for<'a> fn(&'a TcpStream<D>, &'a File, u64, u64) -> SendFileFut<'a>;

/// Transport capability enabling [`crate::write::write_response`] to attempt
/// kernel `sendfile` before falling back to bounded positional reads.
pub(crate) trait FileWriteIo: AsyncWriteRentVec {
  /// Attempts zero-copy transfer of `[offset, offset + len)` from `file`.
  ///
  /// Returns `Ok(true)` when the entire range was written via `hio_fs::send_file_exact`,
  /// `Ok(false)` when this transport requires the `64 KiB` userspace fallback, or
  /// `Err` when the transfer failed after starting or reached premature EOF.
  async fn try_send_file(&mut self, file: &File, offset: u64, len: u64) -> Result<bool>;
}

/// Extracts the underlying plaintext [`TcpStream`] for zero-copy socket writes.
pub(crate) trait AsPlainTcp<D: TcpDriver> {
  /// Borrows the underlying connected TCP stream.
  fn plain_tcp(&self) -> &TcpStream<D>;
}

impl<D: TcpDriver> AsPlainTcp<D> for TcpStream<D> {
  #[inline]
  fn plain_tcp(&self) -> &TcpStream<D> {
    self
  }
}

#[cfg(feature = "h2")]
impl<D: TcpDriver> AsPlainTcp<D> for PrefixedIo<TcpStream<D>> {
  #[inline]
  fn plain_tcp(&self) -> &TcpStream<D> {
    self.inner_ref()
  }
}

/// Plaintext connection wrapper carrying an optional zero-copy sendfile hook.
pub(crate) struct PlainTcpIo<I, D: TcpDriver> {
  io: I,
  send_file: Option<SendFileHook<D>>,
}

impl<I, D: TcpDriver> PlainTcpIo<I, D> {
  /// Wraps `io` with an optional `send_file` hook.
  #[inline]
  pub(crate) const fn new(io: I, send_file: Option<SendFileHook<D>>) -> Self {
    Self { io, send_file }
  }
}

impl<I: AsyncReadRent, D: TcpDriver> AsyncReadRent for PlainTcpIo<I, D> {
  #[inline]
  async fn read<B: IoBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.read(buf).await
  }
}

impl<I: AsyncReadRentVec, D: TcpDriver> AsyncReadRentVec for PlainTcpIo<I, D> {
  #[inline]
  async fn read_vec<B: IoVecBufMut>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.read_vec(buf).await
  }
}

impl<I: AsyncWriteRent, D: TcpDriver> AsyncWriteRent for PlainTcpIo<I, D> {
  #[inline]
  async fn write<B: IoBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.write(buf).await
  }

  #[inline]
  async fn flush(&mut self) -> IoResult<()> {
    self.io.flush().await
  }

  #[inline]
  async fn shutdown(&mut self) -> IoResult<()> {
    self.io.shutdown().await
  }
}

impl<I: AsyncWriteRentVec, D: TcpDriver> AsyncWriteRentVec for PlainTcpIo<I, D> {
  #[inline]
  async fn write_vec<B: IoVecBuf>(&mut self, buf: B) -> BufResult<usize, B> {
    self.io.write_vec(buf).await
  }
}

impl<I: AsPlainTcp<D> + AsyncWriteRentVec, D: TcpDriver> FileWriteIo for PlainTcpIo<I, D> {
  async fn try_send_file(&mut self, file: &File, offset: u64, len: u64) -> Result<bool> {
    let Some(hook) = self.send_file else {
      return Ok(false);
    };
    hook(self.io.plain_tcp(), file, offset, len).await
  }
}

#[cfg(feature = "tls")]
impl<S: TlsIo> FileWriteIo for TlsStream<S> {
  #[inline]
  async fn try_send_file(&mut self, _file: &File, _offset: u64, _len: u64) -> Result<bool> {
    // Userspace TLS must encrypt every payload chunk before writing to TCP.
    Ok(false)
  }
}

/// Temporarily adopted OS file descriptor owned by `driver` for one transfer.
#[cfg(unix)]
struct AdoptedDriverFile<D: FsDriver> {
  driver: Rc<D>,
  file: ManuallyDrop<D::File>,
}

#[cfg(unix)]
impl<D: FsDriver> AsDriverFile<D> for AdoptedDriverFile<D> {
  #[inline]
  fn driver(&self) -> &Rc<D> {
    &self.driver
  }

  #[inline]
  fn driver_file(&self) -> &D::File {
    &self.file
  }
}

#[cfg(unix)]
impl<D: FsDriver> Drop for AdoptedDriverFile<D> {
  fn drop(&mut self) {
    // SAFETY: `self.file` is initialized on construction and released here at most once.
    let raw = unsafe { ManuallyDrop::take(&mut self.file) };
    self.driver.file_drop(raw);
  }
}

/// Converts a `RawFd` into `D::RawHandle` when `D` uses Unix descriptors,
/// returning `None` on non-fd backends such as `MockDriver`.
#[cfg(unix)]
#[inline]
fn raw_fd_to_handle<H: Copy + 'static>(fd: RawFd) -> Option<H> {
  if TypeId::of::<H>() != TypeId::of::<RawFd>() {
    return None;
  }
  let bytes = fd.to_ne_bytes();
  let mut dst = MaybeUninit::<H>::uninit();
  // SAFETY: `TypeId::of::<H>() == TypeId::of::<RawFd>()` guarantees `H` and
  // `RawFd` share identical size and alignment; copying `bytes` initializes `dst`.
  unsafe {
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst.as_mut_ptr().cast::<u8>(), bytes.len());
    Some(dst.assume_init())
  }
}

/// Executes [`send_file_exact`] over `tcp` for a Unix file descriptor.
#[cfg(unix)]
pub(crate) async fn send_file_via_driver<D>(
  tcp: &TcpStream<D>,
  file: &File,
  offset: u64,
  len: u64,
) -> Result<bool>
where
  D: SendFileDriver + FsExtDriver,
  D::RawHandle: 'static,
{
  let driver = tcp.driver();
  if !driver.cap().send_file {
    return Ok(false);
  }
  let cloned_fd = file
    .as_fd()
    .try_clone_to_owned()
    .map_err(|err| SrvError::Io(IoError::from(err)))?;
  let Some(raw_handle) = raw_fd_to_handle::<D::RawHandle>(cloned_fd.as_raw_fd()) else {
    return Ok(false);
  };
  // SAFETY: `cloned_fd` is an exclusively owned duplicate whose ownership moves
  // into `driver.file_from_raw` on success; `mem::forget(cloned_fd)` prevents a
  // double close because `AdoptedDriverFile::drop` releases it via `file_drop`.
  let raw_file = match unsafe { driver.file_from_raw(raw_handle) } {
    Ok(raw_file) => {
      mem::forget(cloned_fd);
      raw_file
    }
    Err(err) if err.kind() == ErrorKind::Unsupported => return Ok(false),
    Err(err) => return Err(SrvError::Io(err)),
  };
  let adopted = AdoptedDriverFile {
    driver: Rc::clone(driver),
    file: ManuallyDrop::new(raw_file),
  };
  // Once `send_file_exact` starts writing to `tcp`, partial bytes may already
  // have reached the peer; never fall back to re-sending from `offset + 0`.
  send_file_exact(&adopted, tcp, offset, len)
    .await
    .map_err(SrvError::Io)?;
  Ok(true)
}

/// Non-Unix targets fall back to positional userspace file reads.
#[cfg(not(unix))]
pub(crate) async fn send_file_via_driver<D>(
  _tcp: &TcpStream<D>,
  _file: &File,
  _offset: u64,
  _len: u64,
) -> Result<bool>
where
  D: SendFileDriver + FsExtDriver,
  D::RawHandle: 'static,
{
  Ok(false)
}

/// Validates that `[offset, offset + len)` does not overflow `u64`.
#[inline]
pub(crate) fn check_file_range(offset: u64, len: u64) -> Result<()> {
  if offset.checked_add(len).is_none() {
    return Err(SrvError::Io(IoError::new(ErrorKind::InvalidInput)));
  }
  Ok(())
}

/// Outcome failure while pumping [`crate::Body::File`] chunks in userspace.
pub(crate) enum FilePumpErr<E> {
  /// Positional file read failed or hit premature EOF.
  Read(SrvError),
  /// Transport write callback failed.
  Write(E),
  /// Caller requested early termination before the next read.
  Stopped,
}

/// Result returned by a [`pump_file_chunks`] chunk consumer.
///
/// Returning `Ok(Some(buf))` or `Err((err, Some(buf)))` hands the unconsumed
/// scratch buffer back to the caller so it returns to `FILE_SCRATCH_POOL`
/// instead of being dropped on error paths. Consumers that transfer ownership
/// of `buf` (such as HTTP/2 zero-copy `LocalBuf::from_vec`) return `Ok(None)`
/// or `Err((err, None))`.
pub(crate) type ChunkWriteResult<E> = StdResult<Option<Vec<u8>>, (E, Option<Vec<u8>>)>;

/// Returns a thread-local scratch buffer to its bounded cache on drop.
struct ScratchBufGuard(Vec<u8>);

impl ScratchBufGuard {
  fn acquire(cap: usize) -> Self {
    let mut guard = Self(Vec::new());
    guard.ensure(cap);
    guard
  }

  fn ensure(&mut self, cap: usize) {
    let want = cap.min(FILE_CHUNK_SIZE);
    if self.0.capacity() == 0
      && let Some(cached) = FILE_SCRATCH_POOL.with(|pool| pool.borrow_mut().pop())
    {
      self.0 = cached;
    }
    if self.0.len() < want {
      self.0.resize(want, 0);
    }
  }
}

impl Drop for ScratchBufGuard {
  fn drop(&mut self) {
    let buf = mem::take(&mut self.0);
    if buf.capacity() >= FILE_CHUNK_SIZE && buf.capacity() <= FILE_CHUNK_SIZE * 2 {
      FILE_SCRATCH_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        if pool.len() < FILE_SCRATCH_POOL_MAX {
          pool.push(buf);
        }
      });
    }
  }
}

/// Reads up to `dst.len()` bytes from `file` at positional `offset` without
/// moving the descriptor cursor.
fn read_file_into(file: &File, offset: u64, dst: &mut [u8]) -> IoResult<usize> {
  if dst.is_empty() {
    return Ok(0);
  }
  loop {
    #[cfg(unix)]
    let res = file.read_at(dst, offset);
    #[cfg(not(unix))]
    let res = {
      let mut handle = file;
      handle
        .seek(SeekFrom::Start(offset))
        .and_then(|_| handle.read(dst))
    };
    match res {
      Ok(0) => return Err(IoError::new(ErrorKind::UnexpectedEof)),
      Ok(n) => return Ok(n),
      Err(err) if err.kind() == StdErrorKind::Interrupted => continue,
      Err(err) => return Err(IoError::from(err)),
    }
  }
}

/// Streams `[offset, offset + len)` from `file` through `write_chunk` while
/// offloading blocking positional reads to [`try_spawn_blocking`] and reusing
/// a bounded scratch buffer across every chunk.
pub(crate) async fn pump_file_chunks<E, S, F>(
  file: &File,
  offset: u64,
  len: u64,
  mut should_stop: S,
  mut write_chunk: F,
) -> StdResult<(), FilePumpErr<E>>
where
  S: FnMut() -> bool,
  F: AsyncFnMut(Vec<u8>, usize, bool) -> ChunkWriteResult<E>,
{
  if len == 0 {
    return Ok(());
  }
  let mut bg_file = file
    .try_clone()
    .map_err(|err| FilePumpErr::Read(SrvError::Io(IoError::from(err))))?;
  let mut guard = ScratchBufGuard::acquire(len.min(FILE_CHUNK_SIZE as u64) as usize);
  let mut sent = 0u64;
  while sent < len {
    if should_stop() {
      return Err(FilePumpErr::Stopped);
    }
    let want = (len - sent).min(FILE_CHUNK_SIZE as u64) as usize;
    guard.ensure(want);
    let mut buf = mem::take(&mut guard.0);
    let read_offset = offset + sent;
    let handle = try_spawn_blocking(move || {
      let res = read_file_into(&bg_file, read_offset, &mut buf[..want]);
      (res, bg_file, buf)
    })
    .map_err(|err| FilePumpErr::Read(SrvError::Io(IoError::from(err))))?;
    let (read_res, returned_file, returned_buf) = handle
      .await
      .map_err(|err| FilePumpErr::Read(SrvError::Io(IoError::from(err))))?;
    bg_file = returned_file;
    guard.0 = returned_buf;
    if should_stop() {
      return Err(FilePumpErr::Stopped);
    }
    let read_len = read_res.map_err(|err| FilePumpErr::Read(SrvError::Io(err)))?;
    let n = read_len as u64;
    let is_last = sent + n == len;
    let buf = mem::take(&mut guard.0);
    match write_chunk(buf, read_len, is_last).await {
      Ok(Some(returned)) => guard.0 = returned,
      Ok(None) => {}
      Err((err, returned)) => {
        if let Some(returned) = returned {
          guard.0 = returned;
        }
        return Err(FilePumpErr::Write(err));
      }
    }
    sent += n;
  }
  Ok(())
}
