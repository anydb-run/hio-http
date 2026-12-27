//! Shared mock client construction and transport writes.

use std::{rc::Rc, time::Duration};

use hio_buf::{LocalBuf, WriteRentExt};
use hio_mock::MockDriver;
use hio_req::{AlpnPolicy, Client, ClientBuilder};
use hio_trait::AsyncWriteRent;

/// Builds a mock client whose idle clock tracks the simulated driver timeline.
pub(super) fn build_client(
  driver: &Rc<MockDriver>,
  read_timeout: Option<Duration>,
  alpn: AlpnPolicy,
) -> Client<MockDriver, MockDriver> {
  let mut builder = ClientBuilder::new(Rc::clone(driver))
    .with_clock(Rc::clone(driver))
    .with_alpn(alpn)
    .with_max_redirect(5);
  if let Some(dur) = read_timeout {
    builder = builder.with_read_timeout(dur);
  }
  builder.build().expect("mock client")
}

/// Writes `bytes` in full and flushes `stream`.
pub(super) async fn write_all_flush<S: AsyncWriteRent>(stream: &mut S, raw: &[u8]) -> bool {
  let (res, _) = stream.write_all(LocalBuf::copy_from_slice(raw)).await;
  if res.is_err() {
    return false;
  }
  stream.flush().await.is_ok()
}
