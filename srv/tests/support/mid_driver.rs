//! Directed mock driver that writes one non-zero `send_file_raw` chunk and
//! returns `ErrorKind::Unsupported` on the second step.

use core::{cell::Cell, future::Future, net::SocketAddr, time::Duration};
use std::{
  fs::File,
  os::{
    fd::{FromRawFd, RawFd},
    unix::fs::FileExt,
  },
  rc::Rc,
};

use hio_buf::LocalBuf;
use hio_mock::MockDriver;
use hio_trait::{
  Advise, BufResult, Cap, Clock, DirEntry, Domain, DriverCfg, ErrorKind, FileStat, FsDriver,
  FsExtDriver, IoBuf, IoBufMut, IoDriver, IoError, IoResult, IoVecBuf, IoVecBufMut, NetDriver,
  OpenOpt, PathOwned, PathView, SendFileDriver, Shutdown, SignalDriver, SignalKind, SignalSet,
  SockCfg, SockType, SyncMode, TcpDriver,
};

/// Mock-backed driver whose `send_file_raw` transfers one chunk and then reports
/// `ErrorKind::Unsupported` so `UR5_03` mid-stream fallback safety is exercised.
pub struct MidUnsupportedDriver {
  inner: Rc<MockDriver>,
  send_calls: Cell<usize>,
}

/// Driver handle and wake pair returned by [`MidUnsupportedDriver::new`].
pub type MidDriverPair = IoResult<(Rc<MidUnsupportedDriver>, <MockDriver as IoDriver>::Wake)>;

impl MidUnsupportedDriver {
  /// Creates a new wrapper driver backed by `MockDriver`.
  pub fn new() -> MidDriverPair {
    let (inner, wake) = MockDriver::new(&DriverCfg::new())?;
    Ok((
      Rc::new(Self {
        inner,
        send_calls: Cell::new(0),
      }),
      wake,
    ))
  }

  /// Injects a signal into the underlying mock driver for clean shutdown.
  pub fn inject_signal(&self, kind: SignalKind) {
    self.inner.inject_signal(kind);
  }

  /// Returns how many times `send_file_raw` was entered.
  pub fn send_calls(&self) -> usize {
    self.send_calls.get()
  }
}

impl IoDriver for MidUnsupportedDriver {
  type Wake = <MockDriver as IoDriver>::Wake;

  const CAP: Cap = MockDriver::CAP;

  fn cap(&self) -> Cap {
    self.inner.cap()
  }

  fn flush_submit(&self) -> IoResult<usize> {
    self.inner.flush_submit()
  }

  fn submit_wait(&self, timeout: Option<Duration>) -> IoResult<usize> {
    self.inner.submit_wait(timeout)
  }

  fn reclaim_idle(&self) {
    self.inner.reclaim_idle();
  }

  fn has_dirty_reclaim(&self) -> bool {
    self.inner.has_dirty_reclaim()
  }

  fn raw_poll_handle(&self) -> Option<usize> {
    self.inner.raw_poll_handle()
  }

  fn local_wake(&self) -> Self::Wake {
    self.inner.local_wake()
  }
}

impl Clock for MidUnsupportedDriver {
  fn now_ns(&self) -> u64 {
    Clock::now_ns(&*self.inner)
  }
}

impl NetDriver for MidUnsupportedDriver {
  type UnboundSock = <MockDriver as NetDriver>::UnboundSock;
  type Sock = <MockDriver as NetDriver>::Sock;
  type BufPool = <MockDriver as NetDriver>::BufPool;
  type ManagedBuf = <MockDriver as NetDriver>::ManagedBuf;

  fn sock_open(&self, domain: Domain, ty: SockType, cfg: &SockCfg) -> IoResult<Self::UnboundSock> {
    self.inner.sock_open(domain, ty, cfg)
  }

  fn sock_adopt(&self, unbound: Self::UnboundSock) -> IoResult<Self::Sock> {
    self.inner.sock_adopt(unbound)
  }

  fn buf_pool_new(&self, buf_cap: u16, buf_len: u32) -> IoResult<Self::BufPool> {
    self.inner.buf_pool_new(buf_cap, buf_len)
  }

  fn buf_acquire(&self, pool: &Self::BufPool) -> IoResult<Self::ManagedBuf> {
    self.inner.buf_acquire(pool)
  }

  fn sock_close<'a>(&'a self, sock: Self::Sock) -> impl Future<Output = IoResult<()>> + use<'a> {
    self.inner.sock_close(sock)
  }

  fn sock_drop(&self, sock: Self::Sock) {
    self.inner.sock_drop(sock);
  }
}

impl TcpDriver for MidUnsupportedDriver {
  fn tcp_bind(&self, sock: &Self::Sock, addr: SocketAddr) -> IoResult<()> {
    self.inner.tcp_bind(sock, addr)
  }

  fn tcp_listen(&self, sock: &Self::Sock, backlog: i32) -> IoResult<()> {
    self.inner.tcp_listen(sock, backlog)
  }

  fn tcp_local_addr(&self, sock: &Self::Sock) -> IoResult<SocketAddr> {
    self.inner.tcp_local_addr(sock)
  }

  fn tcp_peer_addr(&self, sock: &Self::Sock) -> IoResult<SocketAddr> {
    self.inner.tcp_peer_addr(sock)
  }

  fn tcp_set_nodelay(&self, sock: &Self::Sock, nodelay: bool) -> IoResult<()> {
    self.inner.tcp_set_nodelay(sock, nodelay)
  }

  fn tcp_accept_unbound<'a>(
    &'a self,
    listener: &'a Self::Sock,
  ) -> impl Future<Output = IoResult<(Self::UnboundSock, SocketAddr)>> + use<'a> {
    self.inner.tcp_accept_unbound(listener)
  }

  fn tcp_connect<'a>(
    &'a self,
    sock: &'a Self::Sock,
    addr: SocketAddr,
  ) -> impl Future<Output = IoResult<()>> + use<'a> {
    self.inner.tcp_connect(sock, addr)
  }

  fn tcp_connect_with<'a, B: IoBuf>(
    &'a self,
    sock: &'a Self::Sock,
    addr: SocketAddr,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_connect_with(sock, addr, buf)
  }

  fn tcp_recv<'a, B: IoBufMut>(
    &'a self,
    sock: &'a Self::Sock,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_recv(sock, buf)
  }

  fn tcp_recv_managed<'a>(
    &'a self,
    sock: &'a Self::Sock,
    pool: &'a Self::BufPool,
  ) -> impl Future<Output = IoResult<Self::ManagedBuf>> + use<'a> {
    self.inner.tcp_recv_managed(sock, pool)
  }

  fn tcp_recv_vec<'a, B: IoVecBufMut>(
    &'a self,
    sock: &'a Self::Sock,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_recv_vec(sock, buf)
  }

  fn tcp_send<'a, B: IoBuf>(
    &'a self,
    sock: &'a Self::Sock,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_send(sock, buf)
  }

  fn tcp_send_zc<'a, B: IoBuf>(
    &'a self,
    sock: &'a Self::Sock,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_send_zc(sock, buf)
  }

  fn tcp_send_vec<'a, B: IoVecBuf>(
    &'a self,
    sock: &'a Self::Sock,
    buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    self.inner.tcp_send_vec(sock, buf)
  }

  fn tcp_shutdown<'a>(
    &'a self,
    sock: &'a Self::Sock,
    how: Shutdown,
  ) -> impl Future<Output = IoResult<()>> + use<'a> {
    self.inner.tcp_shutdown(sock, how)
  }

  fn tcp_readable<'a>(
    &'a self,
    sock: &'a Self::Sock,
  ) -> impl Future<Output = IoResult<()>> + use<'a> {
    self.inner.tcp_readable(sock)
  }
}

impl SignalDriver for MidUnsupportedDriver {
  type Signal = <MockDriver as SignalDriver>::Signal;

  fn signal_open(&self, set: SignalSet) -> IoResult<Self::Signal> {
    self.inner.signal_open(set)
  }

  fn signal_next<'a>(
    &'a self,
    sig: &'a Self::Signal,
  ) -> impl Future<Output = IoResult<SignalKind>> + use<'a> {
    self.inner.signal_next(sig)
  }

  fn signal_close(&self, sig: Self::Signal) -> IoResult<()> {
    self.inner.signal_close(sig)
  }
}

impl FsDriver for MidUnsupportedDriver {
  type File = File;

  async fn file_open(&self, _path: PathView<'_>, _opt: OpenOpt) -> IoResult<Self::File> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_read_at<B: IoBufMut>(
    &self,
    _file: &Self::File,
    buf: B,
    _off: u64,
  ) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }

  async fn file_write_at<B: IoBuf>(
    &self,
    _file: &Self::File,
    buf: B,
    _off: u64,
  ) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }

  async fn file_sync(&self, _file: &Self::File, _mode: SyncMode) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_set_len(&self, _file: &Self::File, _len: u64) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_alloc(&self, _file: &Self::File, _off: u64, _len: u64) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_advise(
    &self,
    _file: &Self::File,
    _off: u64,
    _len: u64,
    _mode: Advise,
  ) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_stat(&self, _file: &Self::File) -> IoResult<FileStat> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_close(&self, file: Self::File) -> IoResult<()> {
    drop(file);
    Ok(())
  }

  fn file_drop(&self, file: Self::File) {
    drop(file);
  }

  async fn fs_stat(&self, _path: PathView<'_>) -> IoResult<FileStat> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_mkdir(&self, _path: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_mkdir_all(&self, _path: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_unlink(&self, _path: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_rmdir(&self, _path: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_rename(&self, _src: PathView<'_>, _dst: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_sync_dir(&self, _path: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_read_dir(&self, _path: PathView<'_>) -> IoResult<Vec<DirEntry>> {
    Err(IoError::new(ErrorKind::Unsupported))
  }
}

impl FsExtDriver for MidUnsupportedDriver {
  type RawHandle = RawFd;

  unsafe fn file_from_raw(&self, raw: Self::RawHandle) -> IoResult<Self::File> {
    // SAFETY: `write_file::send_file_via_driver` duplicates the descriptor and
    // transfers exclusive ownership of `raw` to `file_from_raw`.
    Ok(unsafe { File::from_raw_fd(raw) })
  }

  async fn file_readv_at<B: IoVecBufMut>(
    &self,
    _file: &Self::File,
    buf: B,
    _off: u64,
  ) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }

  async fn file_writev_at<B: IoVecBuf>(
    &self,
    _file: &Self::File,
    buf: B,
    _off: u64,
  ) -> BufResult<usize, B> {
    (Err(IoError::new(ErrorKind::Unsupported)), buf)
  }

  async fn file_try_lock_range(
    &self,
    _file: &Self::File,
    _off: u64,
    _len: u64,
    _exclusive: bool,
  ) -> IoResult<bool> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn file_unlock_range(&self, _file: &Self::File, _off: u64, _len: u64) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_read_link(&self, _path: PathView<'_>) -> IoResult<PathOwned> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_symlink(&self, _src: PathView<'_>, _dst: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_hard_link(&self, _src: PathView<'_>, _dst: PathView<'_>) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }

  async fn fs_set_time(
    &self,
    _path: PathView<'_>,
    _atime_ns: Option<i64>,
    _mtime_ns: Option<i64>,
  ) -> IoResult<()> {
    Err(IoError::new(ErrorKind::Unsupported))
  }
}

impl SendFileDriver for MidUnsupportedDriver {
  async fn send_file_raw(
    &self,
    file: &Self::File,
    sock: &Self::Sock,
    off: u64,
    len: u64,
  ) -> IoResult<u64> {
    let call = self.send_calls.get();
    self.send_calls.set(call + 1);
    if call > 0 {
      return Err(IoError::new(ErrorKind::Unsupported));
    }
    let want = len.min(65_536) as usize;
    let mut buf = vec![0u8; want];
    let n = file.read_at(&mut buf, off).map_err(IoError::from)?;
    buf.truncate(n);
    let (res, _) = self.inner.tcp_send(sock, LocalBuf::from_vec(buf)).await;
    res.map(|sent| sent as u64)
  }
}
