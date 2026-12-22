//! Stack the generic HTTP middleware on a plain server application.

use hio::rt::{Runtime, current_net_core};
use hio_srv::{Router, Server};
use hio_srv_mw::{BodyLimit, Cors, CorsOrigin, RealIp, TraceLog};

fn main() -> hio::IoResult<()> {
  let rt = Runtime::new()?;
  rt.block_on(async {
    let app = Router::new()
      .get("/", || async { "hello" })
      .layer(Cors::new().with_origin(CorsOrigin::Echo).allow_header("c"))
      .layer(BodyLimit::new(1024 * 1024))
      .layer(TraceLog::new())
      // Later layers sit outside, so RealIp resolves the IP before TraceLog runs.
      .layer(RealIp::new().trusted());
    Server::on(current_net_core(), "127.0.0.1:8080")?
      .serve(app)
      .await
  })
}
