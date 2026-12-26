//! Hot-restart generation handover: the old generation drains its accepted
//! streams with GOAWAY while the routing program sends new packets to the
//! active generation.

use std::{rc::Rc, time::Duration};

use hio_exec::{sleep, spawn_local, timeout};
use hio_h3::{H3ClientConn, H3ConnCfg};
use hio_quic::{ClientCfg, Endpoint, EndpointCfg, ServerCfg};
use hio_quic_dcid::{CORE_SLOT_CNT, DcidRoute, GEN_CNT};
use hio_restart::{BpfProg, SimCtx};
use hio_signal::ShutdownFlag;
use hio_srv::{H3Cfg, Response, Router, Server, SrvCfg, StreamBody};
use hio_udp::UdpSock;

use super::common::{Runtime, SERVER_NAME, current_net_core, h3_head, tls_pair, wait_until};

#[test]
fn restart_generation_routes_old_streams_and_sends_goaway() {
  let runtime = Runtime::new().expect("runtime");
  runtime.block_on(async {
    let flag = ShutdownFlag::new();
    let server = Server::on(current_net_core(), "127.0.0.1:0")
      .expect("bind")
      .cfg(SrvCfg::new().with_drain_timeout(Duration::from_secs(5)))
      .with_shutdown_flag(flag.clone());
    let addr = server.local_addr().expect("local address");
    let (client_tls, server_tls) = tls_pair();
    let h3 = H3Cfg::new(
      addr,
      ServerCfg {
        cfg: EndpointCfg::default()
          .with_identity(DcidRoute::new(0, 0))
          .with_drain_ms(5_000),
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
        .expect("server");
    });
    let client = Endpoint::client(
      UdpSock::bind(current_net_core(), "127.0.0.1:0").expect("client socket"),
      ClientCfg {
        cfg: EndpointCfg::default(),
        tls: client_tls,
      },
    )
    .expect("client endpoint");
    let client = Rc::new(client);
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
      .expect("handshake timeout")
      .expect("handshake");
    let h3 = H3ClientConn::connect(conn, H3ConnCfg::default())
      .await
      .expect("h3 client");
    let mut reader = h3
      .open_request(h3_head("GET", "/long"), b"")
      .await
      .expect("long request");
    let (status, _) = reader.recv_head().await.expect("long head");
    assert_eq!(status, 200);
    let first = reader
      .next_chunk(4096)
      .await
      .expect("first chunk")
      .expect("chunk present");
    assert_eq!(first, b"chunk");

    // The old generation drains: GOAWAY stops new streams while accepted bytes
    // keep flowing until the stream ends.
    flag.set();
    let body = reader.read_all(1 << 20).await.expect("remaining body");
    assert_eq!(body, b"chunkchunkchunk");
    wait_until(|| h3.goaway_id().is_some()).await;
    assert!(h3.goaway_id().is_some(), "client did not observe GOAWAY");
    let _ = timeout(Duration::from_secs(10), server_task).await;
    client_flag.set();

    // The kernel routing program sends short-header packets of the old
    // generation back to the old core and new long-header packets to the active
    // generation.
    assert_generation_routing();
  });
}

/// Checks the eBPF routing decision for one restart generation switch.
fn assert_generation_routing() {
  let dcid = DcidRoute::new(0, 3);
  let mut payload = vec![0_u8; 8];
  payload.extend_from_slice(&[0x40]);
  payload.extend_from_slice(&dcid.encode_prefix());
  let prog = BpfProg::reuseport_route(3, 4);
  let ctx = SimCtx {
    ip_protocol: 17,
    payload: &payload,
    hash: 3,
    active_gen: 1,
    core_cnt: 4,
  };
  assert_eq!(prog.simulate(&ctx), Some(3), "old short header must stay");

  let mut initial = vec![0_u8; 8];
  initial.extend_from_slice(&[0xc0]);
  initial.extend_from_slice(&dcid.encode_prefix());
  let ctx = SimCtx {
    ip_protocol: 17,
    payload: &initial,
    hash: 3,
    active_gen: 1,
    core_cnt: 4,
  };
  let chosen = prog.simulate(&ctx).expect("new initial routed");
  assert!(
    chosen >= u32::from(GEN_CNT - 1) * CORE_SLOT_CNT,
    "new Initial must reach the active generation"
  );
}
