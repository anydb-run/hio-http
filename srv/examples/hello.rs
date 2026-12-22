//! Minimal HTTP/1.1 server.
//!
//! Run it and request `http://127.0.0.1:8080/health` from another shell.

use std::rc::Rc;

use hio_exec::Executor;
#[cfg(target_os = "linux")]
use hio_linux::LinuxDriver as PlatDriver;
#[cfg(target_os = "macos")]
use hio_mac::MacDriver as PlatDriver;
use hio_net::NetCore;
use hio_signal::ShutdownFlag;
use hio_srv::{Response, Router, Server};
use hio_trait::{DriverCfg, IoResult};

fn main() -> IoResult<()> {
  let (driver, _wake) = PlatDriver::new(&DriverCfg::new())?;
  let core = NetCore::new(Rc::clone(&driver));
  Executor::new(driver).block_on(async {
    let app = Router::new()
      .get("/", || async { Response::ok("hello") })
      .get("/health", || async { Response::ok("ok") });
    Server::on(core, "127.0.0.1:8080")?
      .with_shutdown_flag(ShutdownFlag::new())
      .serve(app)
      .await
  })
}
