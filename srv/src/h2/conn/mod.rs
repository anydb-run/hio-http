//! Connection state, frame dispatch and the reader, writer and drain tasks.

/// Reset streams whose in-flight `DATA` frames are dropped without a reply.
pub(super) const RESET_WIN_CAP: usize = 64;

mod dispatch;
mod lifecycle;
mod pump;
mod state;

pub(crate) use self::dispatch::Shared;
pub(super) use self::{
  pump::{control, read_pump, wait_closed},
  state::StreamSlot,
};
