//! libtextcode reads machine-readable codes from raw greyscale pixels:
//! today QR codes, including QR codes drawn as text in a terminal and
//! photographed off a screen.
//!
//! It is sans-IO: a caller hands it a frame of 8-bit luma ([`Luma`]) and
//! gets back what it found ([`Scanner::scan`]). It opens no camera, file or
//! socket, starts no thread, reads no clock, sleeps and logs nothing, and
//! no output of it carries a payload except the decoded bytes it returns.

#[cfg(feature = "draw")]
pub mod draw;
mod frame;
mod luma;
mod scan;
mod straighten;

pub use luma::{FrameError, Luma, MAX_SIDE};
pub use scan::{
    Code, Decoder, Detection, GapRepair, LumaStats, Measure, Pass, Scan, ScanOptions, Scanner,
    Target,
};
