use core::time::Duration;

use super::*;
use crate::auth::Scheme;

/// Builds an empty pool with `timeout_ns` and `per_site` idle limits.
fn inner(timeout_ns: u64, per_site: usize) -> PoolInner<u32> {
  PoolInner::new(
    PoolCfg::new()
      .with_max_idle_per_site(per_site)
      .with_max_idle_total(64)
      .with_idle_timeout(Duration::from_nanos(timeout_ns)),
  )
}

/// Builds an inline site key from `host`.
fn auth(host: &str) -> SmolAuth {
  SmolAuth::new(Scheme::Http, host, None).expect("valid host")
}

/// Asserts the heap, the dense table, the site map and the free list agree.
fn check<T>(inner: &PoolInner<T>) {
  let non_empty_cnt = inner
    .site_li
    .iter()
    .flatten()
    .filter(|slot| !slot.idle_li.is_empty())
    .count();
  assert_eq!(
    inner.lru_heap.len(),
    non_empty_cnt,
    "one heap node per non-empty site"
  );
  let parked_cnt = inner
    .site_li
    .iter()
    .flatten()
    .map(|slot| slot.idle_li.len())
    .sum::<usize>();
  assert_eq!(inner.idle_cnt, parked_cnt, "idle count matches the queues");
  for (pos, node) in inner.lru_heap.iter().enumerate() {
    let slot = inner.site_li[node.site_idx]
      .as_ref()
      .expect("a node names an occupied slot");
    assert_eq!(slot.heap_pos, Some(pos), "the node position is cached");
    assert_eq!(slot.order, node.order, "the node keeps its tie-breaker");
    assert_eq!(
      slot.idle_li.front().map(|entry| entry.last_used_ns),
      Some(node.stamp),
      "the node carries the front stamp"
    );
    if pos > 0 {
      let parent = inner.lru_heap[(pos - 1) >> 1];
      assert!(
        (parent.stamp, parent.order) <= (node.stamp, node.order),
        "the parent orders before its child"
      );
    }
  }
  for (key, &idx) in &inner.site_map {
    let slot = inner.site_li[idx]
      .as_ref()
      .expect("a map index names an occupied slot");
    assert_eq!(&slot.auth, key, "the slot keeps its map key");
  }
  for &idx in &inner.free_li {
    assert!(inner.site_li[idx].is_none(), "a free index names no slot");
  }
}

#[test]
fn heap_keeps_global_front_order() {
  let mut inner = inner(1_000, 4);
  let (a, b, c) = (auth("a.example"), auth("b.example"), auth("c.example"));
  inner.put_idle(a.clone(), 1, 30);
  inner.put_idle(b.clone(), 2, 10);
  inner.put_idle(c.clone(), 3, 20);
  check(&inner);
  assert_eq!(inner.lru_heap[0].stamp, 10, "the oldest front is the root");
  assert_eq!(inner.evict_global_oldest(), Some(2));
  check(&inner);
  assert_eq!(inner.evict_global_oldest(), Some(3));
  check(&inner);
  assert_eq!(inner.evict_global_oldest(), Some(1));
  check(&inner);
  assert!(inner.evict_global_oldest().is_none());
}

#[test]
fn front_stamp_update_sifts_either_way() {
  let mut inner = inner(1_000, 4);
  let (a, b) = (auth("a.example"), auth("b.example"));
  inner.put_idle(a.clone(), 1, 300);
  inner.put_idle(b.clone(), 2, 200);
  check(&inner);
  assert_eq!(inner.lru_heap[0].stamp, 200, "site b is the root");

  // An older lease arrives late and moves the front of site a from 300 to 50,
  // so its node has to climb to the root.
  inner.put_idle(a.clone(), 3, 50);
  check(&inner);
  assert_eq!(inner.lru_heap[0].stamp, 50, "sift_up promoted site a");
  assert_eq!(inner.lru_heap[0].site_idx, inner.site_map[&a]);

  // The stale front expires, so the front of site a moves from 50 to 300 and
  // its node has to sink below the node of site b.
  let taken = inner.take_idle(&a, 2_000);
  assert!(matches!(taken, IdleTake::Stale(3)));
  check(&inner);
  assert_eq!(inner.lru_heap[0].stamp, 200, "sift_down demoted site a");
  assert_eq!(inner.lru_heap[0].site_idx, inner.site_map[&b]);
}

#[test]
fn empty_site_removes_middle_heap_node() {
  let mut inner = inner(1_000, 1);
  let a = auth("a.example");
  let b = auth("b.example");
  let c = auth("c.example");
  let d = auth("d.example");
  inner.put_idle(a.clone(), 1, 10);
  inner.put_idle(b.clone(), 2, 20);
  inner.put_idle(c.clone(), 3, 30);
  inner.put_idle(d.clone(), 4, 40);
  check(&inner);
  let c_idx = inner.site_map[&c];
  assert_eq!(inner.slot(c_idx).heap_pos, Some(2), "site c sits mid-heap");

  assert!(matches!(inner.take_idle(&c, 0), IdleTake::Fresh(3)));
  check(&inner);
  assert_eq!(inner.lru_heap.len(), 3);
  assert!(inner.slot(c_idx).heap_pos.is_none());

  assert_eq!(inner.evict_global_oldest(), Some(1));
  assert_eq!(inner.evict_global_oldest(), Some(2));
  assert_eq!(inner.evict_global_oldest(), Some(4));
  check(&inner);
}

#[test]
fn reclaim_recycles_free_slot() {
  let mut inner = inner(100, 4);
  let a = auth("a.example");
  inner.put_idle(a.clone(), 1, 0);
  let a_idx = inner.site_map[&a];
  assert_eq!(inner.evict_expired(100), vec![1]);
  check(&inner);
  assert!(inner.site_map.is_empty());
  assert!(inner.site_li[a_idx].is_none());
  assert_eq!(inner.free_li, vec![a_idx]);

  let b = auth("b.example");
  let b_idx = inner.open_site(b.clone());
  check(&inner);
  assert_eq!(b_idx, a_idx, "the removed slot index is reused");
  assert_eq!(inner.site_li.len(), 1, "the table never grows");
  assert!(inner.free_li.is_empty());
  assert_eq!(inner.site_map[&b], a_idx);
}

#[test]
fn borrow_return_keeps_heap_warm() {
  let mut inner = inner(1_000, 8);
  let a = auth("a.example");
  // Warm up: the site, its queue and the heap allocate once.
  inner.put_idle(a.clone(), 0, 0);
  assert!(matches!(inner.take_idle(&a, 0), IdleTake::Fresh(0)));
  let heap_cap = inner.lru_heap.capacity();
  let site_cap = inner.site_li.capacity();
  let queue_cap = inner.slot(0).idle_li.capacity();

  for step in 1..128 {
    inner.put_idle(a.clone(), step, u64::from(step));
    check(&inner);
    assert_eq!(inner.lru_heap.len(), 1);
    let taken = inner.take_idle(&a, u64::from(step));
    assert!(matches!(taken, IdleTake::Fresh(conn) if conn == step));
    check(&inner);
    assert_eq!(inner.lru_heap.len(), 0);
    assert_eq!(inner.lru_heap.capacity(), heap_cap, "the heap never grows");
    assert_eq!(inner.site_li.capacity(), site_cap);
  }
  assert_eq!(inner.idle_cnt, 0);
  assert_eq!(inner.slot(0).idle_li.capacity(), queue_cap);
  assert!(inner.free_li.is_empty());
}
