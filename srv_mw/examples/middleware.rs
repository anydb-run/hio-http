//! Stack the generic HTTP middleware on a plain server application.

use std::rc::Rc;

use hio_exec::Executor;
#[cfg(target_os = "linux")]
use hio_linux::LinuxDriver as PlatDriver;
#[cfg(target_os = "macos")]
use hio_mac::MacDriver as PlatDriver;
use hio_net::NetCore;
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};
use hio_trait::{DriverCfg, IoResult};

fn main() -> IoResult<()> {
  let (driver, _wake) = PlatDriver::new(&DriverCfg::new())?;
  let core = NetCore::new(Rc::clone(&driver));
  Executor::new(driver).block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      .layer(Cors::new().with_origin(CorsOrigin::Echo).allow_header("c"))
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Later layers sit outside, so RealIp resolves the IP before TraceLog runs.
      .layer(RealIp::new().trusted());
    Server::on(core, "127.0.0.1:8080")?.serve(app).await
  })
}
