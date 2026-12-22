//! Cookie field grammar shared by the RPC kernel and the device cookie layer.

use crate::grammar::has_bad_ctl;

/// Browser cookie lifetime ceiling, four hundred days.
pub const MAX_AGE_SEC: u32 = 400 * 24 * 60 * 60;
/// Message of a cookie name that is not an RFC 9110 token.
pub const ERR_NAME: &str = "cookie name is not an RFC 9110 token";
/// Message of a cookie value carrying a control byte or `;`.
pub const ERR_VALUE: &str = "cookie value contains a control byte or `;`";

/// Whether a cookie value is free of control bytes and the `;` separator.
pub fn value_ok(text: &str) -> bool {
  let raw = text.as_bytes();
  !has_bad_ctl(raw) && !raw.contains(&b';')
}
