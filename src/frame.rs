//! Owned working copies of a frame: gap-repaired, inverted and halved.
//!
//! Moved from libmobile's `src/camera/qr/scan.rs` at 586a1c6 (v0.5.7),
//! where they were methods of `GreyFrame`. They now read any [`Luma`],
//! strided or packed, and return a packed [`Frame`].

use crate::luma::Luma;

/// A screen's terminal renderer can leave a bounded bright inter-line gap
/// between dark blobs. Keep this repair deliberately conservative: it must
/// not turn an ordinary QR's white modules into dark pixels.
const QR_GAP_MIN_CONTRAST: u8 = 24;
const QR_GAP_MAX_ROWS: usize = 2;
const QR_TERMINAL_GAP_MAX_ROWS: usize = 8;
const QR_GAP_MIN_OVERLAP_PX: usize = 3;
const QR_GAP_MIN_OVERLAP_FRACTION: f32 = 0.6;

/// A greyscale image, rows packed, 0 black to 255 white.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frame {
    pub width: usize,
    pub height: usize,
    /// `width × height` bytes.
    pub data: Vec<u8>,
}

impl Frame {
    /// The frame as a [`Luma`] view.
    pub(crate) fn luma(&self) -> Luma<'_> {
        Luma::new(self.width, self.height, self.width, &self.data)
            .expect("a frame made from a valid Luma is a valid Luma")
    }
}

/// Repair short bright rows that split one horizontal dark blob into two.
///
/// The threshold is derived from this frame's luma range, rather than a
/// camera-specific level. Only the intersection of similarly wide blobs is
/// filled, and only when every pixel in the intervening rows is bright in
/// the standard mode. Terminal mode (`terminal`) additionally requires those
/// rows to contain no other dark spans and allows wider gaps. This leaves a
/// flat frame and ordinary QR pixels alone. `None` when nothing changes.
pub(crate) fn gap_repaired(src: &Luma<'_>, terminal: bool) -> Option<Frame> {
    let (width, height) = (src.width(), src.height());
    let (min_luma, max_luma) = (0..height)
        .flat_map(|y| src.row(y).iter().copied())
        .fold((u8::MAX, u8::MIN), |(min, max), value| {
            (min.min(value), max.max(value))
        });
    let contrast = max_luma - min_luma;
    if contrast < QR_GAP_MIN_CONTRAST {
        return None;
    }
    // The midpoint separates the two dominant sides of a screen image,
    // while still adapting to exposure and dark terminal backgrounds.
    let threshold = min_luma.saturating_add(contrast / 2);
    let spans = (0..height)
        .map(|y| {
            let row = src.row(y);
            let mut spans = Vec::new();
            let mut x = 0;
            while x < width {
                while x < width && row[x] > threshold {
                    x += 1;
                }
                let start = x;
                while x < width && row[x] <= threshold {
                    x += 1;
                }
                if start < x {
                    spans.push((start, x));
                }
            }
            spans
        })
        .collect::<Vec<_>>();

    let max_gap_rows = if terminal {
        QR_TERMINAL_GAP_MAX_ROWS
    } else {
        QR_GAP_MAX_ROWS
    };
    let mut repaired = packed(src);
    let mut changed = false;
    for y0 in 0..height {
        let y1_end = y0
            .saturating_add(max_gap_rows + 1)
            .min(height.saturating_sub(1));
        for y1 in y0 + 2..=y1_end {
            for &(a0, a1) in &spans[y0] {
                for &(b0, b1) in &spans[y1] {
                    let x0 = a0.max(b0);
                    let x1 = a1.min(b1);
                    let overlap = x1.saturating_sub(x0);
                    let narrower = (a1 - a0).min(b1 - b0);
                    if overlap < QR_GAP_MIN_OVERLAP_PX
                        || (overlap as f32) < narrower as f32 * QR_GAP_MIN_OVERLAP_FRACTION
                    {
                        continue;
                    }
                    // Checked after the overlap, so x0 < x1 here.
                    let gap_is_valid = if terminal {
                        (y0 + 1..y1).all(|y| spans[y].is_empty())
                    } else {
                        (y0 + 1..y1).all(|y| src.row(y)[x0..x1].iter().all(|&v| v > threshold))
                    };
                    if !gap_is_valid {
                        continue;
                    }
                    for y in y0 + 1..y1 {
                        for v in &mut repaired.data[y * width + x0..y * width + x1] {
                            // Only min_luma is ever written, so a pixel once
                            // changed stays changed.
                            changed |= *v != min_luma;
                            *v = min_luma;
                        }
                    }
                }
            }
        }
    }
    changed.then_some(repaired)
}

/// The frame with its reflectance reversed (255 − each value): a light code
/// on a dark ground, which ISO/IEC 18004 allows and rqrr does not look for,
/// becomes dark on light.
pub(crate) fn inverted(src: &Luma<'_>) -> Frame {
    let mut frame = packed(src);
    for v in &mut frame.data {
        *v = 255 - *v;
    }
    frame
}

/// The frame box-filtered 2 × 2 (half the size, each pixel the mean of
/// four): a screen's pixel grid at the code's scale averages out. `None`
/// when a side would be 0.
pub(crate) fn halved(src: &Luma<'_>) -> Option<Frame> {
    let (w, h) = (src.width() / 2, src.height() / 2);
    if w == 0 || h == 0 {
        return None;
    }
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let (r0, r1) = (src.row(2 * y), src.row(2 * y + 1));
        for x in 0..w {
            let sum =
                r0[2 * x] as u32 + r0[2 * x + 1] as u32 + r1[2 * x] as u32 + r1[2 * x + 1] as u32;
            data.push(((sum + 2) / 4) as u8);
        }
    }
    Some(Frame {
        width: w,
        height: h,
        data,
    })
}

/// A packed copy.
fn packed(src: &Luma<'_>) -> Frame {
    let mut data = Vec::with_capacity(src.width() * src.height());
    for y in 0..src.height() {
        data.extend_from_slice(src.row(y));
    }
    Frame {
        width: src.width(),
        height: src.height(),
        data,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A frame `frame.0 × frame.1` (white) with `payload` rendered as a QR
    /// code of `module` px per module at `(left, top)` (the quiet zone
    /// included in the code's area, 4 modules).
    pub(crate) fn render(
        payload: &str,
        module: usize,
        frame: (usize, usize),
        at: (usize, usize),
    ) -> Frame {
        let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
        let n = code.width();
        let colors = code.to_colors();
        let mut data = vec![255u8; frame.0 * frame.1];
        let quiet = 4;
        for my in 0..n {
            for mx in 0..n {
                if colors[my * n + mx] != qrcode::Color::Dark {
                    continue;
                }
                for dy in 0..module {
                    for dx in 0..module {
                        let x = at.0 + (mx + quiet) * module + dx;
                        let y = at.1 + (my + quiet) * module + dy;
                        if x < frame.0 && y < frame.1 {
                            data[y * frame.0 + x] = 0;
                        }
                    }
                }
            }
        }
        Frame {
            width: frame.0,
            height: frame.1,
            data,
        }
    }

    /// The number of modules per side of `payload`'s code.
    pub(crate) fn modules_of(payload: &str) -> usize {
        qrcode::QrCode::new(payload.as_bytes()).unwrap().width()
    }

    /// `frame`'s pixels in rows of `stride` bytes, the padding 0x5a.
    fn strided(frame: &Frame, stride: usize) -> Vec<u8> {
        let mut data = vec![0x5a; (frame.height - 1) * stride + frame.width];
        for y in 0..frame.height {
            data[y * stride..y * stride + frame.width]
                .copy_from_slice(&frame.data[y * frame.width..(y + 1) * frame.width]);
        }
        data
    }

    fn standard(frame: &Frame) -> Option<Frame> {
        gap_repaired(&frame.luma(), false)
    }

    #[test]
    fn halving_averages_two_by_two() {
        let frame = Frame {
            width: 4,
            height: 2,
            data: vec![0, 255, 10, 10, 255, 0, 10, 10],
        };
        assert_eq!(halved(&frame.luma()).unwrap().data, [128, 10]);
        // An odd last row or column is dropped; a side of 1 halves to none.
        let odd = Frame {
            width: 3,
            height: 3,
            data: vec![4, 8, 99, 4, 8, 99, 99, 99, 99],
        };
        assert_eq!(halved(&odd.luma()).unwrap().data, [6]);
        let thin = Frame {
            width: 1,
            height: 4,
            data: vec![0; 4],
        };
        assert_eq!(halved(&thin.luma()), None);
    }

    #[test]
    fn inverting_twice_is_the_frame() {
        let frame = Frame {
            width: 3,
            height: 1,
            data: vec![0, 100, 255],
        };
        let once = inverted(&frame.luma());
        assert_eq!(once.data, [255, 155, 0]);
        assert_eq!(inverted(&once.luma()), frame);
    }

    #[test]
    fn terminal_gap_normalization_is_adaptive_and_bounded() {
        let flat = Frame {
            width: 24,
            height: 16,
            data: vec![128; 24 * 16],
        };
        assert_eq!(standard(&flat), None);

        let payload = "https://example.com/pair?k=ordinary";
        let side = (modules_of(payload) + 8) * 3;
        let ordinary = render(payload, 3, (side + 12, side + 12), (6, 6));
        assert_eq!(standard(&ordinary), None);

        let mut gaps = Frame {
            width: 24,
            height: 16,
            data: vec![220; 24 * 16],
        };
        for y in [2, 5, 8, 10] {
            for x in 4..20 {
                gaps.data[y * gaps.width + x] = 20;
            }
        }
        let repaired = standard(&gaps).expect("short overlapping gaps");
        assert_eq!((repaired.width, repaired.height), (gaps.width, gaps.height));
        assert_eq!(repaired.data.len(), gaps.data.len());
        for y in [3, 4, 6, 7, 9] {
            assert!(
                repaired.data[y * repaired.width + 4..y * repaired.width + 20]
                    .iter()
                    .all(|&v| v == 20)
            );
        }
        assert_eq!(repaired.data[0], gaps.data[0]);

        let mut non_overlapping = Frame {
            width: 24,
            height: 8,
            data: vec![220; 24 * 8],
        };
        for x in 1..8 {
            non_overlapping.data[24 + x] = 20;
        }
        for x in 12..20 {
            non_overlapping.data[3 * 24 + x] = 20;
        }
        assert_eq!(standard(&non_overlapping), None);

        let mut over_limit = Frame {
            width: 24,
            height: 14,
            data: vec![220; 24 * 14],
        };
        for y in [1, 11] {
            for x in 4..20 {
                over_limit.data[y * 24 + x] = 20;
            }
        }
        assert_eq!(standard(&over_limit), None);
    }

    #[test]
    fn the_terminal_repair_bridges_wider_gaps() {
        // Two dark bars 7 rows apart: too far for the standard repair,
        // within the terminal one's 8.
        let mut frame = Frame {
            width: 24,
            height: 12,
            data: vec![220; 24 * 12],
        };
        for y in [1, 9] {
            for x in 4..20 {
                frame.data[y * 24 + x] = 20;
            }
        }
        assert_eq!(standard(&frame), None);
        let repaired = gap_repaired(&frame.luma(), true).expect("a terminal gap");
        for y in 2..9 {
            assert!(
                repaired.data[y * 24 + 4..y * 24 + 20]
                    .iter()
                    .all(|&v| v == 20)
            );
        }
    }

    #[test]
    fn every_operation_reads_a_strided_frame_as_its_packed_copy() {
        let payload = "https://example.com/pair?k=strided";
        let side = (modules_of(payload) + 8) * 3;
        let mut frame = render(payload, 3, (side + 13, side + 11), (6, 5));
        // Gaps for the repair to bridge, in both modes.
        for y in [1, 4] {
            for x in 4..30 {
                frame.data[y * frame.width + x] = 20;
            }
        }
        let packed_view = frame.luma();
        for stride in [frame.width + 1, frame.width + 64] {
            let data = strided(&frame, stride);
            let view = Luma::new(frame.width, frame.height, stride, &data).unwrap();
            assert_eq!(super::packed(&view), frame);
            assert_eq!(inverted(&view), inverted(&packed_view));
            assert_eq!(halved(&view), halved(&packed_view));
            for terminal in [false, true] {
                let repaired = gap_repaired(&view, terminal);
                assert!(repaired.is_some());
                assert_eq!(repaired, gap_repaired(&packed_view, terminal));
            }
        }
    }
}
