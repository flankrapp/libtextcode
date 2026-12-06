//! Finding and reading QR codes in a frame: the decoder behind a trait, the
//! measurements a camera's auto zoom needs, the gap repair, the inverted
//! pass, the 2 × 2 retry for moiré, and the luma statistics of an area.
//!
//! Moved from libmobile's `src/camera/qr/scan.rs` at 586a1c6 (v0.5.7),
//! where `Scanner::scan` was `analyse`, `Code` was `Read` and `LumaStats`
//! was `Luma`. The exposure policy (`QR_SAT_*`, `overexposed`) stayed in
//! libmobile; [`LumaStats::of`] takes its saturation level as a parameter.

use std::fmt;

use crate::frame::{self, Frame};
use crate::luma::Luma;
use crate::straighten;

/// One code a decoder saw. Corners are in pixels of the frame the decoder
/// was given: the code's top-left, top-right, bottom-right and bottom-left.
///
/// Its `Debug` output gives a payload's length, never its bytes.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub enum Detection {
    /// Read.
    Decoded {
        /// The payload.
        bytes: Vec<u8>,
        corners: [(f32, f32); 4],
        /// QR version 1..=40.
        version: u8,
        /// Modules per side.
        modules: u32,
    },
    /// Its finder patterns were found, but it did not decode.
    Found {
        corners: [(f32, f32); 4],
        /// Modules per side.
        modules: u32,
    },
}

impl fmt::Debug for Detection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decoded {
                bytes,
                corners,
                version,
                modules,
            } => f
                .debug_struct("Decoded")
                .field("bytes", &Redacted(bytes.len()))
                .field("corners", corners)
                .field("version", version)
                .field("modules", modules)
                .finish(),
            Self::Found { corners, modules } => f
                .debug_struct("Found")
                .field("corners", corners)
                .field("modules", modules)
                .finish(),
        }
    }
}

/// A payload in `Debug` output: its length only.
struct Redacted(usize);

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} bytes>", self.0)
    }
}

impl Detection {
    fn corners(&self) -> [(f32, f32); 4] {
        match self {
            Self::Decoded { corners, .. } | Self::Found { corners, .. } => *corners,
        }
    }

    fn modules(&self) -> u32 {
        match self {
            Self::Decoded { modules, .. } | Self::Found { modules, .. } => *modules,
        }
    }

    fn scaled(self, s: f32) -> Self {
        let scale = |c: [(f32, f32); 4]| c.map(|(x, y)| (x * s, y * s));
        match self {
            Self::Decoded {
                bytes,
                corners,
                version,
                modules,
            } => Self::Decoded {
                bytes,
                corners: scale(corners),
                version,
                modules,
            },
            Self::Found { corners, modules } => Self::Found {
                corners: scale(corners),
                modules,
            },
        }
    }
}

/// A QR decoder: finds codes in a frame and reads them. [`Scanner::new`]
/// uses rqrr's; another (rxing, a platform's) can be plugged in with
/// [`Scanner::with_decoder`].
pub trait Decoder: Send {
    /// Every code found in `frame`, read or not.
    fn detect(&mut self, frame: &Luma<'_>) -> Vec<Detection>;
}

/// rqrr 0.11: quirc's detector and decoder in Rust.
#[derive(Default)]
pub(crate) struct Rqrr;

impl Decoder for Rqrr {
    fn detect(&mut self, frame: &Luma<'_>) -> Vec<Detection> {
        if frame.width() < 21 || frame.height() < 21 {
            return Vec::new();
        }
        let mut prepared =
            rqrr::PreparedImage::prepare_from_greyscale(frame.width(), frame.height(), |x, y| {
                frame.at(x, y)
            });
        prepared
            .detect_grids()
            .into_iter()
            .map(|grid| {
                use rqrr::BitGrid;
                let corners = grid.bounds.map(|p| (p.x as f32, p.y as f32));
                let modules = grid.grid.size() as u32;
                let mut bytes = Vec::new();
                match grid.decode_to(&mut bytes) {
                    Ok(meta) => Detection::Decoded {
                        bytes,
                        corners,
                        version: meta.version.0.clamp(1, 40) as u8,
                        modules,
                    },
                    Err(_) => Detection::Found { corners, modules },
                }
            })
            .collect()
    }
}

/// Where a code sits and how big its modules are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Mean edge length over modules per side, in frame pixels.
    pub module_px: f32,
    /// The code's centre from the frame's centre, per axis, as fractions of
    /// half the frame's width and height (0 centred, 1 at the edge).
    pub offset: (f32, f32),
    /// Half the code's bounding box, per axis, in the same units.
    pub half: (f32, f32),
    /// Its bounding box in frame fractions: left, top, right, bottom.
    pub bbox: (f32, f32, f32, f32),
}

impl Measure {
    /// The measure of a code with these `corners` (in pixels of a `width ×
    /// height` frame) and `modules` per side.
    pub fn of(corners: &[(f32, f32); 4], modules: u32, width: usize, height: usize) -> Self {
        let edge =
            |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let side = (0..4)
            .map(|i| edge(corners[i], corners[(i + 1) % 4]))
            .sum::<f32>()
            / 4.0;
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let xs = corners.map(|c| c.0);
        let ys = corners.map(|c| c.1);
        let min = |v: [f32; 4]| v.into_iter().fold(f32::INFINITY, f32::min);
        let max = |v: [f32; 4]| v.into_iter().fold(f32::NEG_INFINITY, f32::max);
        let (x0, x1, y0, y1) = (min(xs), max(xs), min(ys), max(ys));
        let (hw, hh) = (w / 2.0, h / 2.0);
        Measure {
            module_px: side / modules.max(1) as f32,
            offset: (
                ((x0 + x1) / 2.0 - hw).abs() / hw,
                ((y0 + y1) / 2.0 - hh).abs() / hh,
            ),
            half: ((x1 - x0) / 2.0 / hw, (y1 - y0) / 2.0 / hh),
            bbox: (
                (x0 / w).clamp(0.0, 1.0),
                (y0 / h).clamp(0.0, 1.0),
                (x1 / w).clamp(0.0, 1.0),
                (y1 / h).clamp(0.0, 1.0),
            ),
        }
    }
}

/// The luma of an area of a frame, sampling every second pixel each way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LumaStats {
    /// The mean sample.
    pub mean: f32,
    /// The fraction of samples at or above the saturation level asked for.
    pub p_sat: f32,
}

impl LumaStats {
    /// The statistics of `area` (in frame fractions: left, top, right,
    /// bottom) of `frame`, counting samples at or above `saturated_at` as
    /// saturated. `None` when the area holds no pixel.
    pub fn of(frame: &Luma<'_>, area: (f32, f32, f32, f32), saturated_at: u8) -> Option<Self> {
        let (w, h) = (frame.width() as f32, frame.height() as f32);
        let px = |f: f32, n: f32| ((f * n).round().max(0.0) as usize).min(n as usize);
        let (x0, x1) = (px(area.0, w), px(area.2, w));
        let (y0, y1) = (px(area.1, h), px(area.3, h));
        let (mut sum, mut sat, mut n) = (0u64, 0u64, 0u64);
        for y in (y0..y1).step_by(2) {
            for x in (x0..x1).step_by(2) {
                let v = frame.at(x, y);
                sum += v as u64;
                sat += (v >= saturated_at) as u64;
                n += 1;
            }
        }
        (n > 0).then(|| LumaStats {
            mean: sum as f32 / n as f32,
            p_sat: sat as f32 / n as f32,
        })
    }
}

/// What a camera's controller acts on for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Target {
    /// A code was read (the largest, if several).
    Decoded(Measure),
    /// A code was found but not read (the largest).
    Found(Measure),
    /// No code at all.
    Missed,
}

/// The pass of [`Scanner::scan`] a code was read on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Pass {
    /// The frame as it is.
    Plain,
    /// The frame with its line-spacing gaps repaired ([`GapRepair`]).
    GapRepaired,
    /// The frame inverted, gap-repaired or not.
    Inverted,
    /// The frame (or its inverse) box-filtered 2 × 2.
    Halved,
    /// The straightener, with the grid from the code's timing patterns.
    Timing,
    /// The straightener, with the grid from the calibration border drawn
    /// around the code.
    Border,
}

/// A code that was read.
///
/// Its `Debug` output gives the payload's length, never its bytes.
#[derive(Clone, PartialEq)]
pub struct Code {
    /// The payload bytes as decoded (byte, alphanumeric, numeric and Kanji
    /// segments; ECI is not interpreted).
    pub bytes: Vec<u8>,
    /// The code's top-left, top-right, bottom-right and bottom-left corners
    /// in frame pixels.
    pub corners: [(f32, f32); 4],
    /// QR version 1..=40.
    pub version: u8,
    /// The pass it was read on.
    pub pass: Pass,
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Code")
            .field("bytes", &Redacted(self.bytes.len()))
            .field("corners", &self.corners)
            .field("version", &self.version)
            .field("pass", &self.pass)
            .finish()
    }
}

/// One scanned frame: the codes read, and where the largest code is.
#[derive(Clone, Debug, PartialEq)]
pub struct Scan {
    /// The frame's width, in pixels.
    pub width: usize,
    /// The frame's height, in pixels.
    pub height: usize,
    /// The codes read.
    pub codes: Vec<Code>,
    pub target: Target,
}

/// Which line-spacing repair [`Scanner::scan`] tries first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GapRepair {
    /// None.
    Off,
    /// Bright gaps of up to 2 rows inside a dark blob.
    #[default]
    Standard,
    /// Gaps of up to 8 rows with nothing dark in them, as a terminal's line
    /// spacing leaves in a code it draws as text.
    Terminal,
}

/// How [`Scanner::scan`] scans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScanOptions {
    /// Default [`GapRepair::Standard`].
    pub gap_repair: GapRepair,
    /// Scan the inverted frame when nothing is found, for a light code on a
    /// dark ground. Default `true`.
    pub invert: bool,
    /// A code found but not read, with modules at least this big (pixels),
    /// gets one retry on the frame halved. Default 8.0.
    pub retry_halved_px: f32,
    /// When no other pass reads a code, look for one drawn with half
    /// blocks in a terminal and straighten it. Default `true`.
    pub straighten: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            gap_repair: GapRepair::Standard,
            invert: true,
            retry_halved_px: 8.0,
            straighten: true,
        }
    }
}

/// Reads QR codes in frames, one at a time.
pub struct Scanner {
    decoder: Box<dyn Decoder>,
    options: ScanOptions,
}

impl fmt::Debug for Scanner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Scanner")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

fn decoded(found: &[Detection]) -> bool {
    found.iter().any(|d| matches!(d, Detection::Decoded { .. }))
}

impl Scanner {
    /// A scanner with rqrr's decoder.
    pub fn new(options: ScanOptions) -> Self {
        Self::with_decoder(Box::new(Rqrr), options)
    }

    /// A scanner with another decoder.
    pub fn with_decoder(decoder: Box<dyn Decoder>, options: ScanOptions) -> Self {
        Self { decoder, options }
    }

    /// Scan `frame`, in passes, stopping at the first that reads a code:
    ///
    /// 1. gap-repaired, when the repair is on and changes the frame;
    /// 2. as it is;
    /// 3. when nothing at all is found and `invert` is on, the inverted
    ///    frame, gap-repaired and then as it is; a code found but not read
    ///    is never inverted;
    /// 4. when a code is found with modules of at least `retry_halved_px`
    ///    but nothing is read, the frame it was found in (inverted or not)
    ///    box-filtered 2 × 2, once;
    /// 5. when nothing is read and `straighten` is on, the straightener on
    ///    the frame as it is, for a code drawn with half blocks in a
    ///    terminal: from the calibration border drawn around it when
    ///    there is one ([`Pass::Border`]), else from the code's timing
    ///    patterns ([`Pass::Timing`]).
    ///
    /// Corners and measures are always in `frame`'s pixels.
    pub fn scan(&mut self, frame: Luma<'_>) -> Scan {
        let (width, height) = (frame.width(), frame.height());
        let measure = |d: &Detection| Measure::of(&d.corners(), d.modules(), width, height);
        let (mut found, mut pass) = self.repaired(&frame, Pass::Plain);
        let mut inverted: Option<Frame> = None;
        if found.is_empty() && self.options.invert {
            let frame = frame::inverted(&frame);
            (found, pass) = self.repaired(&frame.luma(), Pass::Inverted);
            inverted = Some(frame);
        }
        if !decoded(&found)
            && found
                .iter()
                .any(|d| measure(d).module_px >= self.options.retry_halved_px)
        {
            let source = inverted.as_ref().map_or(frame, Frame::luma);
            if let Some(half) = frame::halved(&source) {
                let retry: Vec<Detection> = self
                    .decoder
                    .detect(&half.luma())
                    .into_iter()
                    .map(|d| d.scaled(2.0))
                    .collect();
                if decoded(&retry) {
                    found = retry;
                    pass = Pass::Halved;
                }
            }
        }
        if !decoded(&found)
            && self.options.straighten
            && let Some(code) = straighten::straighten(&frame)
        {
            found = vec![Detection::Decoded {
                bytes: code.bytes,
                corners: code.corners,
                version: code.version,
                modules: code.modules,
            }];
            pass = match code.grid {
                straighten::Grid::Border => Pass::Border,
                straighten::Grid::Timing => Pass::Timing,
            };
        }
        let largest = |want_decoded: bool| {
            found
                .iter()
                .filter(|d| matches!(d, Detection::Decoded { .. }) == want_decoded)
                .map(measure)
                .max_by(|a, b| {
                    let area = |m: &Measure| (m.bbox.2 - m.bbox.0) * (m.bbox.3 - m.bbox.1);
                    area(a).total_cmp(&area(b))
                })
        };
        let target = match (largest(true), largest(false)) {
            (Some(m), _) => Target::Decoded(m),
            (None, Some(m)) => Target::Found(m),
            (None, None) => Target::Missed,
        };
        let codes = found
            .into_iter()
            .filter_map(|d| match d {
                Detection::Decoded {
                    bytes,
                    corners,
                    version,
                    ..
                } => Some(Code {
                    bytes,
                    corners,
                    version,
                    pass,
                }),
                Detection::Found { .. } => None,
            })
            .collect();
        Scan {
            width,
            height,
            codes,
            target,
        }
    }

    /// Scan `frame`, first gap-repaired when the repair is on and changes
    /// it, then as it is when that does not decode. The pass is `base`, or
    /// `GapRepaired` for a plain frame read after its repair.
    fn repaired(&mut self, frame: &Luma<'_>, base: Pass) -> (Vec<Detection>, Pass) {
        let terminal = match self.options.gap_repair {
            GapRepair::Off => None,
            GapRepair::Standard => Some(false),
            GapRepair::Terminal => Some(true),
        };
        if let Some(terminal) = terminal
            && let Some(repaired) = frame::gap_repaired(frame, terminal)
        {
            let found = self.decoder.detect(&repaired.luma());
            if decoded(&found) {
                let pass = match base {
                    Pass::Plain => Pass::GapRepaired,
                    other => other,
                };
                return (found, pass);
            }
        }
        (self.decoder.detect(frame), base)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::frame::tests::{modules_of, render};

    /// The saturation level libmobile 0.5.7 uses.
    const SAT: u8 = 245;
    /// The central 50 % of a frame.
    const CENTRE: (f32, f32, f32, f32) = (0.25, 0.25, 0.75, 0.75);

    fn options(gap_repair: GapRepair) -> ScanOptions {
        ScanOptions {
            gap_repair,
            ..ScanOptions::default()
        }
    }

    fn scan(frame: &Frame, gap_repair: GapRepair) -> Scan {
        Scanner::new(options(gap_repair)).scan(frame.luma())
    }

    #[test]
    fn decodes_at_several_module_sizes() {
        let payload = "https://example.com/pair?k=0123456789";
        let n = modules_of(payload);
        for module in [3usize, 4, 6, 10] {
            let side = (n + 8) * module;
            let frame = render(payload, module, (side + 40, side + 20), (20, 10));
            let scan = scan(&frame, GapRepair::Standard);
            assert_eq!(scan.codes.len(), 1, "module {module}");
            assert_eq!(scan.codes[0].bytes, payload.as_bytes());
            assert_eq!(scan.codes[0].pass, Pass::Plain);
            let Target::Decoded(m) = scan.target else {
                panic!("module {module}: {:?}", scan.target);
            };
            assert!(
                (m.module_px - module as f32).abs() < 0.6,
                "module {module}: {}",
                m.module_px
            );
        }
    }

    #[test]
    fn nothing_in_a_blank_frame() {
        let frame = Frame {
            width: 64,
            height: 48,
            data: vec![128; 64 * 48],
        };
        let scan = scan(&frame, GapRepair::Standard);
        assert_eq!(scan.target, Target::Missed);
        assert!(scan.codes.is_empty());
        assert_eq!((scan.width, scan.height), (64, 48));
        let stats = LumaStats::of(&frame.luma(), CENTRE, SAT).unwrap();
        assert_eq!(stats.mean, 128.0);
    }

    #[test]
    fn measure_from_corners() {
        // A 100 px code of 25 modules, centred at (300, 120) in 400 × 200.
        let c = [(250.0, 70.0), (350.0, 70.0), (350.0, 170.0), (250.0, 170.0)];
        let m = Measure::of(&c, 25, 400, 200);
        assert_eq!(m.module_px, 4.0);
        assert_eq!(m.offset, (0.5, 0.2));
        assert_eq!(m.half, (0.25, 0.5));
        assert_eq!(m.bbox, (0.625, 0.35, 0.875, 0.85));
    }

    #[test]
    fn luma_statistics_of_an_area() {
        let mut frame = Frame {
            width: 100,
            height: 100,
            data: vec![100; 100 * 100],
        };
        let all = (0.0, 0.0, 1.0, 1.0);
        let stats = LumaStats::of(&frame.luma(), all, SAT).unwrap();
        assert_eq!((stats.mean, stats.p_sat), (100.0, 0.0));
        // A tenth of the samples saturated.
        for y in 0..10 {
            for x in 0..100 {
                frame.data[y * 100 + x] = 250;
            }
        }
        let stats = LumaStats::of(&frame.luma(), all, SAT).unwrap();
        assert!((stats.p_sat - 0.1).abs() < 1e-6, "{}", stats.p_sat);
        // The level is the caller's: 251 and up, none.
        let stats = LumaStats::of(&frame.luma(), all, 251).unwrap();
        assert_eq!(stats.p_sat, 0.0);
        // An empty area has no statistics.
        let bright = Frame {
            width: 10,
            height: 10,
            data: vec![210; 100],
        };
        assert_eq!(stats_of(&bright, CENTRE).mean, 210.0);
        assert_eq!(
            LumaStats::of(&bright.luma(), (0.5, 0.5, 0.5, 0.5), SAT),
            None
        );
    }

    fn stats_of(frame: &Frame, area: (f32, f32, f32, f32)) -> LumaStats {
        LumaStats::of(&frame.luma(), area, SAT).unwrap()
    }

    /// A screen's pixel grid at a code's scale: a dark dot at every odd
    /// pixel of the light area, as the gaps between a display's pixels look
    /// close up. The finder patterns still show on the even rows, but light
    /// modules sampled at their centres read dark.
    fn with_pixel_grid(mut frame: Frame) -> Frame {
        for y in (1..frame.height).step_by(2) {
            for x in (1..frame.width).step_by(2) {
                let i = y * frame.width + x;
                if frame.data[i] > 128 {
                    frame.data[i] = 0;
                }
            }
        }
        frame
    }

    #[test]
    fn the_two_by_two_retry_reads_through_a_pixel_grid() {
        let payload = "TV-PAIRING-0042";
        let module = 10;
        let side = (modules_of(payload) + 8) * module;
        let clean = render(payload, module, (side + 40, side + 40), (20, 20));
        let frame = with_pixel_grid(clean);
        // Without the retry the grid defeats the decoder.
        let direct = Rqrr.detect(&frame.luma());
        assert!(!decoded(&direct), "{direct:?}");
        // With it, the halved frame reads, and corners are in full pixels.
        let scan = scan(&frame, GapRepair::Standard);
        assert_eq!(scan.codes.len(), 1, "{:?}", scan.target);
        assert_eq!(scan.codes[0].bytes, payload.as_bytes());
        assert_eq!(scan.codes[0].pass, Pass::Halved);
        let Target::Decoded(m) = scan.target else {
            panic!("{:?}", scan.target);
        };
        assert!((m.module_px - module as f32).abs() < 1.0, "{}", m.module_px);
        // A retry threshold above the modules: no retry.
        let mut scanner = Scanner::new(ScanOptions {
            retry_halved_px: 11.0,
            ..ScanOptions::default()
        });
        assert!(scanner.scan(frame.luma()).codes.is_empty());
    }

    #[test]
    fn terminal_gap_repair_keeps_pairing_payload_decodable() {
        let payload = "flankr://pair?token=0123456789abcdef";
        let module = 6;
        let side = (modules_of(payload) + 8) * module;
        let at = (20, 20);
        let clean = render(payload, module, (side + 40, side + 40), at);
        let mut damaged = clean.clone();
        // Blank the inter-line gap inside a dark finder-pattern module. The
        // rows on both sides retain the same horizontal blobs, like the
        // terminal's line spacing in a captured Mac screenshot.
        let y0 = at.1 + (4 + 1) * module + 1;
        for y in y0..y0 + 7 {
            for x in at.0 + 4 * module..at.0 + (modules_of(payload) + 4) * module {
                damaged.data[y * damaged.width + x] = 220;
            }
        }
        assert!(frame::gap_repaired(&damaged.luma(), true).is_some());
        assert!(frame::gap_repaired(&damaged.luma(), false).is_none());

        let clean_scan = scan(&clean, GapRepair::Terminal);
        assert_eq!(clean_scan.codes[0].bytes, payload.as_bytes());
        assert_eq!(clean_scan.codes[0].pass, Pass::Plain);
        let repaired_scan = scan(&damaged, GapRepair::Terminal);
        assert_eq!(repaired_scan.codes[0].bytes, payload.as_bytes());
        assert_eq!(repaired_scan.codes[0].pass, Pass::GapRepaired);
        assert_eq!(
            (repaired_scan.width, repaired_scan.height),
            (damaged.width, damaged.height)
        );
    }

    /// Rqrr, recording each frame it is given where the test can see it.
    #[derive(Clone, Default)]
    struct Recording(Arc<Mutex<Vec<Frame>>>);

    impl Recording {
        fn frames(&self) -> Vec<Frame> {
            self.0.lock().unwrap().clone()
        }
    }

    impl Decoder for Recording {
        fn detect(&mut self, frame: &Luma<'_>) -> Vec<Detection> {
            let copy = Frame {
                width: frame.width(),
                height: frame.height(),
                data: (0..frame.height())
                    .flat_map(|y| frame.row(y).iter().copied())
                    .collect(),
            };
            self.0.lock().unwrap().push(copy);
            Rqrr.detect(frame)
        }
    }

    fn recorded(frame: &Frame, options: ScanOptions) -> (Scan, Vec<Frame>) {
        let decoder = Recording::default();
        let mut scanner = Scanner::with_decoder(Box::new(decoder.clone()), options);
        let scan = scanner.scan(frame.luma());
        (scan, decoder.frames())
    }

    #[test]
    fn an_inverted_code_reads_on_a_second_pass() {
        let payload = "flankr://m4.tail1a2b3c.ts.net:7347/pair#flankr1abcdef";
        let module = 4;
        let side = (modules_of(payload) + 8) * module;
        let normal = render(payload, module, (side + 40, side + 40), (20, 20));
        let inverted = frame::inverted(&normal.luma());
        assert_eq!(frame::inverted(&inverted.luma()), normal);
        // rqrr alone does not find a light code on a dark ground.
        assert!(Rqrr.detect(&inverted.luma()).is_empty());

        for repair in [GapRepair::Standard, GapRepair::Terminal] {
            // The normal code reads on the first pass; nothing is inverted.
            let (scan, frames) = recorded(&normal, options(repair));
            assert_eq!(scan.codes.len(), 1);
            assert_eq!(scan.codes[0].bytes, payload.as_bytes());
            assert_eq!(scan.codes[0].pass, Pass::Plain);
            assert_eq!(frames, std::slice::from_ref(&normal));

            // The inverted one reads on the second, with the same geometry.
            let (scan, frames) = recorded(&inverted, options(repair));
            assert_eq!(scan.codes.len(), 1, "{:?}", scan.target);
            assert_eq!(scan.codes[0].bytes, payload.as_bytes());
            assert_eq!(scan.codes[0].pass, Pass::Inverted);
            assert_eq!(frames, [inverted.clone(), normal.clone()]);
            let Target::Decoded(m) = scan.target else {
                panic!("{:?}", scan.target);
            };
            assert!((m.module_px - module as f32).abs() < 0.6, "{}", m.module_px);
        }

        // With the inverted pass off, it is not read.
        let (scan, frames) = recorded(
            &inverted,
            ScanOptions {
                invert: false,
                ..ScanOptions::default()
            },
        );
        assert_eq!(scan.target, Target::Missed);
        assert_eq!(frames, [inverted]);
    }

    #[test]
    fn a_found_code_is_not_inverted_and_a_blank_frame_is_once() {
        /// Finds a code it cannot read, small enough for no 2 × 2 retry.
        struct FoundOnly(Arc<Mutex<usize>>);
        impl Decoder for FoundOnly {
            fn detect(&mut self, _: &Luma<'_>) -> Vec<Detection> {
                *self.0.lock().unwrap() += 1;
                vec![Detection::Found {
                    corners: [(10.0, 10.0), (35.0, 10.0), (35.0, 35.0), (10.0, 35.0)],
                    modules: 25,
                }]
            }
        }
        let frame = Frame {
            width: 64,
            height: 48,
            data: vec![128; 64 * 48],
        };
        let calls = Arc::new(Mutex::new(0));
        let mut scanner = Scanner::with_decoder(
            Box::new(FoundOnly(calls.clone())),
            options(GapRepair::Standard),
        );
        let scan = scanner.scan(frame.luma());
        assert!(matches!(scan.target, Target::Found(_)), "{:?}", scan.target);
        assert_eq!(*calls.lock().unwrap(), 1);

        // Nothing found: one normal pass and one inverted, no more.
        let (scan, frames) = recorded(&frame, options(GapRepair::Terminal));
        assert_eq!(scan.target, Target::Missed);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].data[0], 127);
    }

    #[test]
    fn gap_repair_off_scans_only_the_frame() {
        let mut frame = Frame {
            width: 40,
            height: 30,
            data: vec![220; 40 * 30],
        };
        // A gap the standard repair would bridge.
        for y in [4, 7] {
            for x in 4..30 {
                frame.data[y * 40 + x] = 20;
            }
        }
        assert!(frame::gap_repaired(&frame.luma(), false).is_some());
        let (_, frames) = recorded(&frame, options(GapRepair::Standard));
        assert_eq!(
            frames.len(),
            3,
            "repaired, plain, inverted (its repair changes nothing)"
        );
        let (_, frames) = recorded(&frame, options(GapRepair::Off));
        assert_eq!(frames.len(), 2, "plain, inverted");
        assert_eq!(frames[0], frame);
    }

    #[test]
    fn a_strided_frame_scans_as_its_packed_copy() {
        let payload = "https://example.com/pair?k=strided";
        let module = 4;
        let side = (modules_of(payload) + 8) * module;
        let packed = render(payload, module, (side + 21, side + 10), (11, 5));
        let stride = packed.width + 37;
        let mut data = vec![0u8; (packed.height - 1) * stride + packed.width];
        for y in 0..packed.height {
            data[y * stride..y * stride + packed.width]
                .copy_from_slice(&packed.data[y * packed.width..(y + 1) * packed.width]);
        }
        let view = Luma::new(packed.width, packed.height, stride, &data).unwrap();
        let strided = Scanner::new(ScanOptions::default()).scan(view);
        assert_eq!(strided, scan(&packed, GapRepair::Standard));
        assert_eq!(strided.codes[0].bytes, payload.as_bytes());
    }

    #[test]
    fn debug_output_carries_no_payload() {
        let secret = "flankr://host/pair#SECRETPAYLOAD";
        let module = 4;
        let side = (modules_of(secret) + 8) * module;
        let frame = render(secret, module, (side, side), (0, 0));
        let scan = scan(&frame, GapRepair::Standard);
        assert_eq!(scan.codes[0].bytes, secret.as_bytes());
        let text = format!("{scan:?} {:?}", Rqrr.detect(&frame.luma()));
        assert!(!text.contains("SECRET"), "{text}");
        // Nor as the bytes' numbers.
        assert!(
            text.contains(&format!("<{} bytes>", secret.len())),
            "{text}"
        );
        assert!(!text.contains("83, 69, 67"), "{text}");
    }
}
