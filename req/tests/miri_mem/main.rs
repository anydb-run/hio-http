//! Cancellation, reset, pool-reclaim and connection-density audit.
//!
//! Mock cancellation and pool tests also run under Miri. Native density tests
//! report the footprint of one thousand plaintext and TLS connections.

mod cancel_and_retry;
mod common;
#[cfg(all(not(miri), any(target_os = "linux", target_os = "macos")))]
mod density;
mod h2_cancel;
