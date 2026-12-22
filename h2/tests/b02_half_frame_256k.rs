//! 10,000-round 256 KiB half-frame read-ahead regression test (`B02`).

#![cfg(not(miri))]

use core::{
  future::{Future, ready},
  ptr::copy_nonoverlapping,
};

use hio_h2::frame::{FRAME_DATA, FrameReader, frame_buf, read_frame};
use hio_test_support::block_on;
use hio_trait::{AsyncReadRent, BufResult, IoBufMut};

struct SplitHalfReader {
  frame: Vec<u8>,
  pos: usize,
  first_len: usize,
}

impl AsyncReadRent for SplitHalfReader {
  fn read<'a, B: IoBufMut>(
    &'a mut self,
    mut buf: B,
  ) -> impl Future<Output = BufResult<usize, B>> + use<'a, B> {
    let limit = if self.pos == 0 {
      self.first_len
    } else {
      self.frame.len() - self.pos
    };
    let want = buf.buf_cap().min(limit).min(self.frame.len() - self.pos);
    // SAFETY: `want <= buf.buf_cap()` and `self.frame` has at least `want` initialized bytes.
    unsafe {
      copy_nonoverlapping(self.frame.as_ptr().add(self.pos), buf.buf_mut_ptr(), want);
      buf.set_len(want);
    }
    self.pos += want;
    ready((Ok(want), buf))
  }
}

#[test]
fn ten_thousand_round_256k_half_frame_no_hang() {
  let payload = vec![0x5A_u8; 512];
  let wire = frame_buf(FRAME_DATA, 0, 1, &payload);
  let mut fr = FrameReader::with_max_frame_size(256 * 1024).expect("256 KiB max frame");
  assert!(fr.read_ahead() <= 64 * 1024);

  for round in 0..10_000_usize {
    let split = 1 + (round % (wire.len() - 1));
    let mut rx = SplitHalfReader {
      frame: wire.to_vec(),
      pos: 0,
      first_len: split,
    };
    let frame = block_on(read_frame(&mut rx, &mut fr))
      .expect("read frame")
      .expect("frame present");
    assert_eq!(frame.payload.len(), payload.len());
    assert_eq!(frame.payload.as_slice(), payload.as_slice());
  }
}
