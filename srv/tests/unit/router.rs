//! Router capture allocation behavior.

use crate::test_alloc::alloc_in;

#[test]
fn router_capture_miss_does_not_allocate() {
  let pat = super::PathPattern::new("/:a/:b/end");

  let (miss, cnt) = alloc_in(|| pat.capture("/x/y/nope"));
  assert!(miss.is_none());
  assert_eq!(cnt, 0, "a miss must not allocate a param String");

  let hit = pat.capture("/x/y/end").expect("hit");
  assert_eq!(hit.len(), 2);
  assert_eq!(&*hit[0].0, "a");
  assert_eq!(hit[0].1, "x");
  assert_eq!(&*hit[1].0, "b");
  assert_eq!(hit[1].1, "y");
}
