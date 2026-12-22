//! Reader task and writer view that drive one connection.

use core::cell::RefCell;
use std::rc::Rc;

use hio_h2::{
  gate::Gate,
  mux::{conn::Fail, pump::Writer, send::Env},
};
use hio_trait::{AsyncReadRent, ErrorKind};

use super::{
  CODE_FRAME_SIZE, CODE_INTERNAL, CODE_NO_ERROR, FrameReader, TXT_FRAME_SIZE, TXT_LINK_EOF,
  TXT_TRANSPORT, read_frame, state::Shared,
};

/// Reader task that turns frames into per-stream wakeups.
pub(super) async fn read_pump<R: AsyncReadRent + 'static>(mut rx: R, shared: Rc<Shared>) {
  let mut fr = FrameReader::new();
  loop {
    if shared.state.borrow().closed {
      return;
    }
    match read_frame(&mut rx, &mut fr).await {
      Ok(Some(frame)) => {
        shared.rx_seq.set(shared.rx_seq.get().wrapping_add(1));
        if !shared.handle_frame(frame) {
          return;
        }
      }
      Ok(None) => {
        shared.fail_link(Fail {
          code: CODE_NO_ERROR,
          detail: TXT_LINK_EOF,
          link_eof: true,
        });
        return;
      }
      Err(err) => {
        // A frame above the advertised size leaves a readable transport, so
        // the peer gets a `GOAWAY`; every other failure means the link is gone
        // and no frame can reach the peer anymore.
        if err.kind() == ErrorKind::InvalidData {
          shared.fail_conn(CODE_FRAME_SIZE, TXT_FRAME_SIZE);
        } else {
          shared.fail_link(Fail {
            code: CODE_INTERNAL,
            detail: TXT_TRANSPORT,
            link_eof: true,
          });
        }
        return;
      }
    }
  }
}

impl Env<super::state::RecvSide> for Shared {
  type X = ();

  fn state(&self) -> &RefCell<super::state::State> {
    &self.state
  }

  fn send_gate(&self) -> &Gate {
    &self.send_gate
  }

  fn write_gate(&self) -> &Gate {
    &self.write_gate
  }

  fn stream_fail(&self, extra: &super::state::RecvSide) -> Option<Fail> {
    extra.recv.borrow().fail
  }
}

impl Writer<super::state::RecvSide> for Shared {
  fn stop(&self) -> bool {
    self.state.borrow().closed
  }

  fn fail_write(&self) {
    self.fail_link(Fail {
      code: CODE_INTERNAL,
      detail: TXT_TRANSPORT,
      link_eof: true,
    });
  }
}
