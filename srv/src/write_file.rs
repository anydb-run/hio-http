//! File-backed response transfer: kernel `send_file_exact` on plaintext TCP
//! and bounded `64 KiB` positional reads for TLS, HTTP/2, HTTP/3, and mocks.

#[cfg(unix)]
use core::any::Any;
use core::{future::Future, pin::Pin};
#[cfg(unix)]
use core::{mem, mem::ManuallyDrop};
#[cfg(not(unix))]
use std::io::{Read, Seek, SeekFrom};
#[cfg(unix)]
use std::os::{
  fd::{AsFd, AsRawFd, RawFd},
  unix::fs::FileExt,
};
use std::{fs::File, io::ErrorKind as StdErrorKind, rc::Rc};

use hio_buf::LocalBuf;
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
pub(crate) const FILE_CHUNK_SIZE: usize = 64 * 1024;

/// Boxed single-request zero-copy future returned by a configured [`SendFileHook`].
pub(crate) type SendFileFut<'a> = Pin<Box<dyn Future<Output = Result<bool>> + 'a>>;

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

impl<D: TcpDriver> FileWriteIo for TcpStream<D> {
  #[inline]
  async fn try_send_file(&mut self, _file: &File, _offset: u64, _len: u64) -> Result<bool> {
    Ok(false)
  }
}

#[cfg(feature = "h2")]
impl<I: FileWriteIo> FileWriteIo for PrefixedIo<I> {
  #[inline]
  async fn try_send_file(&mut self, _file: &File, _offset: u64, _len: u64) -> Result<bool> {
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
  let mut slot = Some(fd);
  let any_ref: &mut dyn Any = &mut slot;
  any_ref.downcast_mut::<Option<H>>().and_then(Option::take)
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
  match send_file_exact(&adopted, tcp, offset, len).await {
    Ok(()) => Ok(true),
    Err(err) if err.kind() == ErrorKind::Unsupported => Ok(false),
    Err(err) => Err(SrvError::Io(err)),
  }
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

/// Reads up to `want` bytes from `file` at positional `offset` without moving
/// the descriptor cursor.
pub(crate) fn read_file_chunk(file: &File, offset: u64, want: usize) -> Result<LocalBuf> {
  if want == 0 {
    return Ok(LocalBuf::new());
  }
  let mut buf = vec![0u8; want];
  loop {
    #[cfg(unix)]
    let res = file.read_at(&mut buf, offset);
    #[cfg(not(unix))]
    let res = {
      let mut handle = file;
      handle
        .seek(SeekFrom::Start(offset))
        .and_then(|_| handle.read(&mut buf))
    };
    match res {
      Ok(0) => return Err(SrvError::Io(IoError::new(ErrorKind::UnexpectedEof))),
      Ok(n) => {
        buf.truncate(n);
        return Ok(LocalBuf::from_vec(buf));
      }
      Err(err) if err.kind() == StdErrorKind::Interrupted => continue,
      Err(err) => return Err(SrvError::Io(IoError::from(err))),
    }
  }
}
