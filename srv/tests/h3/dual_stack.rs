//! Cross-protocol serving on one listener: HTTP/1.1, HTTP/2 and HTTP/3 answer
//! the same port, advertise `Alt-Svc` and release deferred heads for `HEAD`.

use std::{rc::Rc, time::Duration};

use hio_exec::{sleep, spawn_local, timeout};
use hio_h3::{H3ClientConn, H3ConnCfg};
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, ServerCfg};
use hio_quic_dcid::DcidRoute;
use hio_req::{AlpnPolicy, Client};
use hio_signal::ShutdownFlag;
use hio_srv::{H3Cfg, Response, Router, Server, SrvCfg, StreamBody};
use hio_udp::UdpSock;

use super::common::{Runtime, SERVER_NAME, current_net_core, h3_head, tls_pair};

#[test]
fn dual_stack_serves_h1_h2_h3_with_alt_svc() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let flag = ShutdownFlag::new();
    let server = Server::on(current_net_core(), "127.0.0.1:0")
      .expect("bind")
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(5)))
      .with_shutdown_flag(flag.clone());
    let addr = server.local_addr().expect("local address");
    let port = addr.port();
    let server = server.with_alt_svc(port);
    let (client_tls, server_tls) = tls_pair();
    let h3 = H3Cfg::new(
      addr,
      ServerCfg {
        cfg: EndpointCfg::default().with_identity(DcidRoute::new(0, 0)),
        tls: server_tls,
      },
    );
    let server_task = spawn_local(async move {
      server
        .serve_h3(
          Router::new()
            .get("/echo", || async { Response::ok("hello") })
            .get("/upper", || async {
              Response::ok("upper")
                .header("X-Upper", "Yes")
                .header("alt-svc", "custom")
            })
            .get("/deferred", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                tx.set_cookie("sid=token");
                if tx.write_head().await.is_err() {
                  return;
                }
                let _ = tx.send("chunk").await;
              })
              .detach();
              Response::stream_deferred(body)
            })
            .get("/long", || async {
              let (tx, body) = StreamBody::channel(2);
              spawn_local(async move {
                for _ in 0..4 {
                  if tx.send("chunk").await.is_err() {
                    return;
                  }
                  sleep(Duration::from_millis(10)).await;
                }
              })
              .detach();
              Response::stream(body)
            }),
          h3,
        )
        .await
        .expect("dual-stack server");
    });

    // HTTP/1.1 and HTTP/2 over TCP.
    let core = current_net_core();
    let h1 = Client::builder(Rc::clone(core.driver_rc()))
      .with_alpn(AlpnPolicy::Http1Only)
      .build()
      .expect("h1 client");
    let h1_resp = h1
      .get(format!("http://{addr}/echo"))
      .send()
      .await
      .expect("h1 response");
    assert_eq!(h1_resp.status().as_u16(), 200);
    assert_eq!(
      h1_resp.into_buf().await.expect("h1 body").as_slice(),
      b"hello"
    );
    #[cfg(feature = "h2")]
    {
      let h2 = Client::builder(Rc::clone(core.driver_rc()))
        .with_alpn(AlpnPolicy::H2PriorKnowledge)
        .build()
        .expect("h2 client");
      let h2_resp = h2
        .get(format!("http://{addr}/echo"))
        .send()
        .await
        .expect("h2 response");
      assert_eq!(h2_resp.status().as_u16(), 200);
      let h2_alt = h2_resp.header("alt-svc").expect("h2 alt-svc").to_owned();
      assert!(h2_alt.contains(&format!("h3=\":{port}\"")));
      assert_eq!(
        h2_resp.into_buf().await.expect("h2 body").as_slice(),
        b"hello"
      );
    }

    // HTTP/3 over UDP on the same port.
    let client = Rc::new(
      Endpoint::client(
        UdpSock::bind(current_net_core(), "127.0.0.1:0").expect("client socket"),
        ClientCfg {
          cfg: EndpointCfg::default(),
          tls: client_tls,
        },
      )
      .expect("client endpoint"),
    );
    let client_flag = ShutdownFlag::new();
    spawn_local({
      let client = Rc::clone(&client);
      let flag = client_flag.clone();
      async move {
        let _ = client.run(&flag).await;
      }
    })
    .detach();
    let conn = timeout(Duration::from_secs(10), client.connect(addr, SERVER_NAME))
      .await
      .expect("h3 handshake timeout")
      .expect("h3 handshake");
    let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
      .await
      .expect("h3 client");
    let resp = h3
      .request(h3_head("GET", "/echo"), b"")
      .await
      .expect("h3 response");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"hello");
    assert!(
      resp
        .header_li
        .iter()
        .any(|field| field.name.as_slice() == b"alt-svc"
          && field.value.windows(4).any(|win| win == b"h3=\""))
    );

    // A handler field is lower-cased and a handler-owned `alt-svc` is not
    // duplicated by the server-level advertisement.
    let resp = h3
      .request(h3_head("GET", "/upper"), b"")
      .await
      .expect("upper response");
    assert!(
      resp
        .header_li
        .iter()
        .any(|field| field.name.as_slice() == b"x-upper" && field.value.as_slice() == b"Yes")
    );
    let alt_li: Vec<&[u8]> = resp
      .header_li
      .iter()
      .filter(|field| field.name.as_slice() == b"alt-svc")
      .map(|field| field.value.as_slice())
      .collect();
    assert_eq!(alt_li, vec![b"custom".as_slice()]);

    // A deferred head is released for HEAD, so the status and cookie reach the
    // client while the body stays empty.
    let mut reader = h3
      .open_request(h3_head("HEAD", "/deferred"), b"")
      .await
      .expect("deferred head request");
    let (status, header_li) = reader.recv_head().await.expect("deferred head");
    assert_eq!(status, 200);
    assert!(
      header_li.iter().any(
        |field| field.name.as_slice() == b"set-cookie" && field.value.starts_with(b"sid=token")
      )
    );
    assert!(
      reader
        .read_all(1 << 20)
        .await
        .expect("head body")
        .is_empty()
    );

    client_flag.set();
    flag.set();
    let _ = timeout(Duration::from_secs(10), server_task).await;
  });
}
