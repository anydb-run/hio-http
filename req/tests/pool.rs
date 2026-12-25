//! Authority normalization and pool behaviour of `hio_req`.
//!
//! The pool tests run on the deterministic mock clock, so idle expiry and the
//! 1 Hz reclaim tick are exercised without a background task, a real socket or
//! a wall-clock wait.

use std::{cell::Cell, rc::Rc, time::Duration};

use hio_exec::{ExecError, Executor};
use hio_mock::MockDriver;
use hio_req::{ConnPool, PoolCfg, ReqError, Scheme, SmolAuth, parse_url};
use hio_trait::DriverCfg;
use ihash::{HashMap, HashMapExt};

/// Executor type of the deterministic backend.
type MockExec = Executor<MockDriver, Rc<MockDriver>>;

/// Connection stand-in moved through the pool by value.
#[derive(Debug, PartialEq, Eq)]
struct TestConn(u32);

/// Connection that counts how often the pool closes it.
struct CountConn {
  /// Shared destructor counter.
  drop_cnt: Rc<Cell<usize>>,
}

impl CountConn {
  /// Builds a connection whose destructor bumps `drop_cnt`.
  fn new(drop_cnt: Rc<Cell<usize>>) -> Self {
    Self { drop_cnt }
  }
}

impl Drop for CountConn {
  fn drop(&mut self) {
    self.drop_cnt.set(self.drop_cnt.get() + 1);
  }
}

/// Creates a mock driver and an executor on its clock.
fn setup() -> (Rc<MockDriver>, MockExec) {
  let (driver, _wake) = MockDriver::new(&DriverCfg::new()).expect("mock driver");
  let exec = Executor::with_driver_clock(Rc::clone(&driver));
  (driver, exec)
}

/// First site used by the pool tests, short enough to stay inline.
fn site() -> SmolAuth {
  SmolAuth::new(Scheme::Http, "api.example.com", None).expect("valid host")
}

/// Second site used by the eviction-order tests.
fn other_site() -> SmolAuth {
  SmolAuth::new(Scheme::Http, "other.example.com", None).expect("valid host")
}

// ---------------------------------------------------------------------------
// Authority normalization
// ---------------------------------------------------------------------------

#[test]
fn short_host_round_trips() {
  for host in [
    "api.example.com",
    "127.0.0.1",
    "[::1]",
    "a",
    "abcdefghijklmnopqrs",
  ] {
    let auth = SmolAuth::new(Scheme::Https, host, None).expect("valid host");
    assert_eq!(auth.host(), host);
  }
}

#[test]
fn long_host_round_trips() {
  let host = "abcdefghijklmnopqrst.example.com";
  let auth = SmolAuth::new(Scheme::Http, host, None).expect("valid host");
  assert_eq!(auth.host(), host);
}

#[test]
fn host_case_and_default_port_normalize() {
  let upper = SmolAuth::new(Scheme::Https, "API.Example.COM", None).expect("valid host");
  let lower = SmolAuth::new(Scheme::Https, "api.example.com", Some(443)).expect("valid host");
  assert_eq!(upper.host(), "api.example.com");
  assert_eq!(upper.port(), 443);
  assert_eq!(upper, lower);
}

#[test]
fn spilled_host_normalizes_too() {
  let upper =
    SmolAuth::new(Scheme::Http, "ABCDEFGHIJKLMNOPQRST.example.com", None).expect("valid host");
  let lower =
    SmolAuth::new(Scheme::Http, "abcdefghijklmnopqrst.example.com", Some(80)).expect("valid host");
  assert_eq!(upper, lower);
}

#[test]
fn authority_hashes_into_ihash_map() {
  let mut map: HashMap<SmolAuth, u32> = HashMap::new();
  let key = SmolAuth::new(Scheme::Http, "API.example.com", None).expect("valid host");
  map.insert(key, 7);
  let probe = SmolAuth::new(Scheme::Http, "api.EXAMPLE.com", Some(80)).expect("valid host");
  assert_eq!(map.get(&probe), Some(&7));
}

#[test]
fn url_splits_into_authority_and_target() {
  let (auth, target) = parse_url("HTTPS://Example.COM/a/b?q=1#frag").expect("valid URL");
  assert_eq!(auth.scheme(), Scheme::Https);
  assert_eq!(auth.host(), "example.com");
  assert_eq!(auth.port(), 443);
  assert_eq!(target, "/a/b?q=1");

  let (auth, target) = parse_url("http://example.com:8080").expect("valid URL");
  assert_eq!(auth.port(), 8080);
  assert_eq!(target, "");

  let (_, target) = parse_url("http://example.com?x=1").expect("valid URL");
  assert_eq!(target, "?x=1");

  let (auth, target) = parse_url("http://[::1]:81/x").expect("valid URL");
  assert_eq!(auth.host(), "[::1]");
  assert_eq!(auth.port(), 81);
  assert_eq!(target, "/x");
}

#[test]
fn invalid_url_reject() {
  for raw in [
    "",
    "example.com",
    "ftp://example.com/",
    "http://",
    "http://:80/",
    "http://a b/",
    "http://a:0/",
    "http://a:65536/",
    "http://a:b/",
    "http://[::1/",
    "http://[::1]x/",
    "http://user@a/",
    "http://a[b]/",
    "http://a%/",
    "http://a%2/",
    "http://a%zz/",
  ] {
    assert!(parse_url(raw).is_err(), "{raw} must be rejected");
  }
}

#[test]
fn percent_escape_accepted() {
  let (auth, _) = parse_url("http://a%2Fb/").expect("valid escape");
  assert_eq!(auth.host(), "a%2fb");
}

// ---------------------------------------------------------------------------
// Idle limits and lease lifecycle
// ---------------------------------------------------------------------------

#[test]
fn per_site_limit_keeps_newest() {
  let pool = ConnPool::with_cfg(
    PoolCfg::new()
      .with_max_idle_per_site(2)
      .with_max_idle_total(8),
  );
  let auth = site();
  pool.put_idle(auth.clone(), TestConn(1), 10);
  pool.put_idle(auth.clone(), TestConn(2), 20);
  pool.put_idle(auth.clone(), TestConn(3), 30);
  assert_eq!(pool.idle_cnt(), 2);
  assert_eq!(pool.site_cnt(), 1);
  let conn = pool.try_acquire(&auth, 30).expect("idle connection");
  assert_eq!(conn.conn(), &TestConn(3), "newest entry first");
  drop(conn);
  assert_eq!(pool.idle_cnt(), 1, "a dirty drop must not recycle");
}

#[test]
fn total_limit_evicts_globally_oldest() {
  let pool = ConnPool::with_cfg(
    PoolCfg::new()
      .with_max_idle_per_site(4)
      .with_max_idle_total(3),
  );
  let a = site();
  let b = other_site();
  pool.put_idle(a.clone(), TestConn(1), 10);
  pool.put_idle(b.clone(), TestConn(2), 20);
  pool.put_idle(a.clone(), TestConn(3), 30);
  assert_eq!(pool.idle_cnt(), 3);
  pool.put_idle(b.clone(), TestConn(4), 40);
  assert_eq!(pool.idle_cnt(), 3);
  assert_eq!(pool.site_cnt(), 2);

  let conn = pool.try_acquire(&a, 40).expect("site a still has one");
  assert_eq!(conn.conn(), &TestConn(3), "the newest of site a");
  drop(conn);
  let conn = pool.try_acquire(&b, 40).expect("site b still has two");
  assert_eq!(conn.conn(), &TestConn(4));
  drop(conn);
  let conn = pool
    .try_acquire(&b, 40)
    .expect("site b keeps the older one");
  assert_eq!(conn.conn(), &TestConn(2), "the global victim was conn 1");
}

#[test]
fn mark_reusable_recycles_newest() {
  let pool = ConnPool::<TestConn>::new();
  let auth = site();
  assert!(pool.try_acquire(&auth, 0).is_none());
  pool.put_idle(auth.clone(), TestConn(1), 100);
  pool.put_idle(auth.clone(), TestConn(2), 200);
  let mut conn = pool.try_acquire(&auth, 200).expect("idle connection");
  assert_eq!(conn.conn(), &TestConn(2), "newest entry first");
  conn.mark_reusable(300);
  drop(conn);
  assert_eq!(pool.idle_cnt(), 2, "the healthy lease returned");
  let conn = pool.try_acquire(&auth, 300).expect("recycled connection");
  assert_eq!(conn.conn(), &TestConn(2), "the returned lease is newest");
}

#[test]
fn into_conn_detaches_from_pool() {
  let pool = ConnPool::<TestConn>::new();
  let auth = site();
  pool.put_idle(auth.clone(), TestConn(9), 0);
  let conn = pool.try_acquire(&auth, 0).expect("idle connection");
  assert_eq!(conn.into_conn(), TestConn(9));
  assert_eq!(pool.idle_cnt(), 0);
}

#[test]
fn out_of_order_park_keeps_expiry_correct() {
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_nanos(100)));
  let auth = site();
  pool.put_idle(auth.clone(), TestConn(1), 50);
  // A lease stamped before the earlier return arrives later; it must not hide
  // behind the newer entry and be handed out after its idle lifetime elapsed.
  pool.put_idle(auth.clone(), TestConn(2), 10);
  let conn = pool.try_acquire(&auth, 120).expect("one fresh lease");
  assert_eq!(conn.conn(), &TestConn(1));
  assert_eq!(pool.idle_cnt(), 0, "the expired lease must be closed");
}

#[test]
fn acquire_drops_expired_idle() {
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_secs(1)));
  let auth = site();
  pool.put_idle(auth.clone(), TestConn(1), 0);
  pool.put_idle(auth.clone(), TestConn(2), 500_000_000);
  assert!(pool.try_acquire(&auth, 1_500_000_000).is_none());
  assert_eq!(pool.idle_cnt(), 0);
  assert_eq!(pool.site_cnt(), 0);
}

#[test]
fn reclaim_at_closes_expired_idle() {
  let drop_cnt = Rc::new(Cell::new(0));
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_millis(100)));
  let auth = site();
  pool.put_idle(auth.clone(), CountConn::new(Rc::clone(&drop_cnt)), 0);
  pool.put_idle(
    auth.clone(),
    CountConn::new(Rc::clone(&drop_cnt)),
    50_000_000,
  );
  assert_eq!(
    pool.reclaim_at(100_000_000),
    1,
    "only the first entry expired"
  );
  assert_eq!(drop_cnt.get(), 1);
  assert_eq!(pool.idle_cnt(), 1);
  assert_eq!(pool.reclaim_at(200_000_000), 1);
  assert_eq!(drop_cnt.get(), 2);
  assert_eq!(pool.site_cnt(), 0);
}

// ---------------------------------------------------------------------------
// 1 Hz reclaim hook
// ---------------------------------------------------------------------------

#[test]
fn reclaim_hook_sweeps_on_tick() {
  let (driver, exec) = setup();
  let _guard = exec.enter();
  let drop_cnt = Rc::new(Cell::new(0));
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_millis(100)));
  pool.put_idle(
    site(),
    CountConn::new(Rc::clone(&drop_cnt)),
    driver.now_ns(),
  );
  let id = pool.register_current().expect("context is entered");
  assert_eq!(
    pool.register_current(),
    Some(id),
    "registration is idempotent"
  );

  driver.advance_clock(Duration::from_secs(2));
  let stat = exec.ctx().advance_time(driver.now_ns());
  assert!(stat.reclaimed >= 1, "the executor ran the pool hook");
  assert_eq!(drop_cnt.get(), 1);
  assert_eq!(pool.idle_cnt(), 0);
}

#[test]
fn reclaim_hook_double_register_keeps_the_sweep() {
  let (driver, exec) = setup();
  let _guard = exec.enter();
  let drop_cnt = Rc::new(Cell::new(0));
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_millis(100)));
  pool.put_idle(
    site(),
    CountConn::new(Rc::clone(&drop_cnt)),
    driver.now_ns(),
  );
  let hook = pool.reclaim_hook();
  let id = hook.register_current().expect("context is entered");
  assert_eq!(
    hook.register_current().expect("second registration"),
    id,
    "a second handle must not unregister the live sweep"
  );

  driver.advance_clock(Duration::from_secs(2));
  let stat = exec.ctx().advance_time(driver.now_ns());
  assert!(stat.reclaimed >= 1, "the sweep survived the second handle");
  assert_eq!(drop_cnt.get(), 1);
}

#[test]
fn reclaim_hook_registers_on_executor() {
  let (driver, exec) = setup();
  let pool = ConnPool::with_cfg(PoolCfg::new().with_idle_timeout(Duration::from_millis(100)));
  pool.put_idle(site(), TestConn(1), driver.now_ns());
  let id = pool.register_on(&exec).expect("register reclaim");
  assert_eq!(pool.reclaim_id(), Some(id));
  assert_eq!(
    pool.register_on(&exec).expect("idempotent registration"),
    id,
    "registration is idempotent"
  );
  let hook = pool.reclaim_hook();
  assert_eq!(
    hook
      .register_on(&exec)
      .expect("idempotent direct registration"),
    id,
    "a direct hook registration reuses the live handle"
  );

  driver.advance_clock(Duration::from_secs(2));
  let stat = exec.ctx().advance_time(driver.now_ns());
  assert!(stat.reclaimed >= 1);
  assert_eq!(pool.idle_cnt(), 0);

  // Dropping the last pool state drops its ReclaimSlot, which unregisters the
  // hook from the executor that owned it.
  drop(pool);
  driver.advance_clock(Duration::from_secs(2));
  exec.ctx().advance_time(driver.now_ns());
  assert!(!exec.unregister_reclaim(id), "the hook removed itself");
}

#[test]
fn reclaim_hook_removed_with_pool_drop() {
  let (driver, exec) = setup();
  let _guard = exec.enter();
  let pool = ConnPool::<TestConn>::new();
  let hook = pool.reclaim_hook();
  let id = hook.register_current().expect("context is entered");
  drop(pool);

  driver.advance_clock(Duration::from_secs(2));
  let stat = exec.ctx().advance_time(driver.now_ns());
  assert_eq!(stat.reclaimed, 0, "the registration left with the pool");
  assert!(
    !exec.unregister_reclaim(id),
    "the pool drop removed the hook"
  );
}

#[test]
fn reclaim_without_context_is_rejected() {
  let pool = ConnPool::<TestConn>::new();
  assert!(pool.register_current().is_none());
  let hook = pool.reclaim_hook();
  assert!(matches!(
    hook.register_current(),
    Err(ReqError::Exec(ExecError::NoExecutor))
  ));
}

#[test]
fn front_stamp_promotion_and_slot_reuse() {
  let pool = ConnPool::with_cfg(
    PoolCfg::new()
      .with_max_idle_per_site(4)
      .with_max_idle_total(3)
      .with_idle_timeout(Duration::from_nanos(1_000)),
  );
  let a = site();
  let b = other_site();
  let c = SmolAuth::new(Scheme::Http, "third.example.com", None).expect("valid host");

  // Park a at 300 and b at 200 (b is globally oldest), then park an older a at
  // 50 so a's front is promoted ahead of b(200). Parking c at 400 must evict
  // a(50) rather than b(200).
  pool.put_idle(a.clone(), TestConn(1), 300);
  pool.put_idle(b.clone(), TestConn(2), 200);
  pool.put_idle(a.clone(), TestConn(3), 50);
  assert_eq!(pool.idle_cnt(), 3);
  pool.put_idle(c.clone(), TestConn(4), 400);
  assert_eq!(pool.idle_cnt(), 3);
  assert_eq!(
    pool.try_acquire(&a, 400).expect("site a survived").conn(),
    &TestConn(1)
  );
  assert_eq!(
    pool.try_acquire(&b, 400).expect("site b survived").conn(),
    &TestConn(2)
  );
  assert_eq!(
    pool.try_acquire(&c, 400).expect("site c survived").conn(),
    &TestConn(4)
  );

  // Expire all entries and park new sites cleanly across warm/reclaimed slots.
  assert_eq!(pool.reclaim_at(2_000), 0);
  for step in 1_u32..16 {
    pool.put_idle(a.clone(), TestConn(step), u64::from(step) * 10);
    assert_eq!(
      pool
        .try_acquire(&a, u64::from(step) * 10)
        .expect("fresh conn")
        .into_conn(),
      TestConn(step)
    );
  }
  assert_eq!(pool.idle_cnt(), 0);
}
