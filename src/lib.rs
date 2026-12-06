//! libtextcode reads machine-readable codes from raw greyscale pixels:
//! today QR codes, including QR codes drawn as text in a terminal and
//! photographed off a screen.
//!
//! It is sans-IO: a caller hands it a frame of 8-bit luma ([`Luma`]) and
//! gets back what it found. It opens no camera, file or socket, starts no
//! thread, reads no clock, sleeps and logs nothing, and no output of it
//! carries a payload except the decoded bytes it returns.

// The frame operations are used by the scanner, which comes next (plan
// 20261205_01, step 2).
#[allow(dead_code)]
mod frame;
mod luma;

pub use luma::{FrameError, Luma, MAX_SIDE};
