//! Coverage gate of the QPACK static name dispatch.
//!
//! The dispatch is a hand-written index list, so it must be checked against the
//! one table it points into: a wrong, missing or duplicated index fails here.

use super::{STATIC_TABLE, candidate_li, static_lookup, static_name};

/// Linear-scan first index of `name`, used as the oracle.
fn first_idx(name: &[u8]) -> Option<usize> {
  STATIC_TABLE
    .iter()
    .position(|(entry_name, _)| *entry_name == name)
}

#[test]
fn lookup_matches_the_linear_scan() {
  for (idx, (name, value)) in STATIC_TABLE.iter().enumerate() {
    let (exact, name_idx) = static_lookup(name, value);
    assert_eq!(exact, Some(idx), "exact lookup of {name:?} at {idx}");
    let first = first_idx(name).expect("every table name is dispatched");
    assert_eq!(name_idx, Some(first), "name lookup of {name:?}");
    assert_eq!(static_name(name), Some(first));
  }
}

#[test]
fn candidates_cover_the_table_exactly() {
  let mut total = 0usize;
  let mut seen = Vec::new();
  for (name, _) in STATIC_TABLE {
    if !seen.contains(&name) {
      seen.push(name);
    }
  }
  for name in seen {
    let li = candidate_li(name).expect("every table name is dispatched");
    assert!(
      li.windows(2).all(|pair| pair[0] < pair[1]),
      "{name:?} is ascending"
    );
    for &idx in li {
      assert_eq!(STATIC_TABLE[idx as usize].0, name);
    }
    total += li.len();
  }
  assert_eq!(total, STATIC_TABLE.len(), "candidates must not drift");
}

#[test]
fn absent_name_and_value_report_none() {
  assert_eq!(candidate_li(b"x-not-in-table"), None);
  assert_eq!(static_name(b"x-not-in-table"), None);
  assert_eq!(static_lookup(b"x-not-in-table", b"v"), (None, None));
  assert_eq!(
    static_lookup(b"content-type", b"x-not-in-table"),
    (None, Some(44))
  );
}
