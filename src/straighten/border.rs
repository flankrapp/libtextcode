//! The grid from the calibration border (decision 6), for a code drawn with
//! half blocks and a quiet zone of two modules.
//!
//! Layout coordinates, in character cells: `u` counts cells from the left
//! ruler's left edge, `v` text rows from the top tick row's top edge, so
//! the bright area runs from (0, 0) to (`cols`, `rows`). Around the code
//! and its quiet zone (`side = n + 4` modules, one per cell across and two
//! per text row down):
//!
//! - the rulers, cells `u = 0` and `u = side + 1`, show `▀` in every text
//!   row of the code: a dark top band (the "dash") over a light bottom;
//! - the tick rows, `v = 0` and `v = code rows + 1`, alternate dark and
//!   light cells, dark at the odd cells `1, 3, …, side` (side is odd), so
//!   there are `(side + 1) / 2` ticks, one on every other module column.
//!
//! The ticks give each module column (on a tick, or between two), the
//! dashes each text row, and each module is sampled where its column line
//! meets its row line.

use super::geometry::{Homography, sample};
use super::timing::{MIN_MODULE_PX, Span, dark_runs, even, profile};
use crate::luma::Luma;

/// Modules of quiet zone inside the border.
const QUIET: usize = 2;
/// Half the width, in cells, across which each profile is averaged.
const HALF: f32 = 0.2;
/// How far, in cells, the first tick and dash may lie from where the
/// layout puts them.
const SLACK: f32 = 0.75;
/// How much darker than the cells beside it a corner tick must be, as a
/// fraction of their grey.
const CONTRAST: f32 = 0.15;

/// The border's dimensions for a code of `n` modules per side.
#[derive(Clone, Copy, Debug)]
struct Sides {
    /// Modules per side, quiet zone included.
    side: usize,
    /// Text rows of the code and its quiet zone.
    code_rows: usize,
    /// Cells across the bright area: the side and two rulers.
    cols: f32,
    /// Text rows down the bright area: the code's and two tick rows.
    rows: f32,
}

fn sides(n: usize) -> Sides {
    let side = n + 2 * QUIET;
    let code_rows = side.div_ceil(2);
    Sides {
        side,
        code_rows,
        cols: (side + 2) as f32,
        rows: (code_rows + 2) as f32,
    }
}

/// What the border showed, in the layout of one homography.
#[derive(Clone, Debug)]
pub(crate) struct Border {
    /// Modules per side of the code.
    pub n: usize,
    /// The ticks of the top and the bottom tick rows, left to right.
    ticks: [Vec<Span>; 2],
    /// The dashes of the left and the right rulers, top to bottom.
    dashes: [Vec<Span>; 2],
    /// The dashes' mean centre within their rows (0 the row's top).
    phase: f32,
}

/// The homography of version side `n` onto `quad`, the bright area's
/// top-left, top-right, bottom-right and bottom-left as the code lies.
pub(crate) fn coarse(quad: &[(f32, f32); 4], n: usize) -> Option<Homography> {
    let s = sides(n);
    let (c, r) = (s.cols as f64, s.rows as f64);
    let src = [(0.0, 0.0), (c, 0.0), (c, r), (0.0, r)];
    let dst = quad.map(|(x, y)| (x as f64, y as f64));
    Homography::fit(&src, &dst)
}

/// The module sides worth trying on `quad`: versions 1 to 40 whose modules
/// would be at least `MIN_MODULE_PX` across.
pub(crate) fn candidates(quad: &[(f32, f32); 4]) -> impl Iterator<Item = usize> {
    let d = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let across = (d(quad[0], quad[1]) + d(quad[3], quad[2])) / 2.0;
    (1..=40)
        .map(|v| 17 + 4 * v)
        .filter(move |&n| across / sides(n).cols >= MIN_MODULE_PX)
}

/// The ticks along the tick row at `v`: `None` unless there are exactly
/// `(side + 1) / 2`, evenly spaced two cells apart, the first on cell 1.
fn ticks(frame: &Luma<'_>, h: &Homography, s: Sides, v: f32) -> Option<Vec<Span>> {
    let (p, step) = profile(frame, h, false, v, (-0.5, s.cols + 0.5), HALF);
    let runs: Vec<Span> = dark_runs(&p, -0.5, step)
        .into_iter()
        .filter(|&(a, b)| b - a < 1.6)
        .collect();
    let first = runs.first().map(|&(a, b)| (a + b) / 2.0)?;
    (runs.len() == s.side.div_ceil(2) && even(&runs, 2.0) && (first - 1.5).abs() <= SLACK)
        .then_some(runs)
}

/// The dashes down the ruler at `u`: `None` unless there is exactly one in
/// each of the code's text rows, evenly spaced, the first in row 1.
fn dashes(frame: &Luma<'_>, h: &Homography, s: Sides, u: f32) -> Option<Vec<Span>> {
    let (p, step) = profile(frame, h, true, u, (-0.5, s.rows + 0.5), HALF);
    let runs: Vec<Span> = dark_runs(&p, -0.5, step)
        .into_iter()
        .filter(|&(a, b)| b - a < 0.8)
        .collect();
    let first = runs.first().map(|&(a, b)| (a + b) / 2.0)?;
    (runs.len() == s.code_rows && even(&runs, 1.0) && (first - 1.5).abs() <= SLACK).then_some(runs)
}

/// Whether the first and the last tick of the top row are darker than the
/// cells beside them: a few samples that turn most wrong sides, and every
/// frame without a border (its quiet zone is light there), away before
/// any profile is read.
fn corner_ticks(frame: &Luma<'_>, h: &Homography, s: Sides) -> bool {
    let at = |u: f32| {
        let (x, y) = h.map(u, 0.5);
        sample(frame, x, y)
    };
    let darker = |tick: f32, beside: f32| tick < beside * (1.0 - CONTRAST);
    [1.5, s.cols - 1.5].into_iter().all(|u| {
        let tick = at(u);
        darker(tick, at(u - 1.0)) && darker(tick, at(u + 1.0))
    })
}

/// Reads the border of a code of side `n` through `h`. `None` unless both
/// tick rows and both rulers pass their checks.
pub(crate) fn measure(frame: &Luma<'_>, h: &Homography, n: usize) -> Option<Border> {
    let s = sides(n);
    if !corner_ticks(frame, h, s) {
        return None;
    }
    let top = ticks(frame, h, s, 0.5)?;
    let bottom = ticks(frame, h, s, s.rows - 0.5)?;
    let left = dashes(frame, h, s, 0.5)?;
    let right = dashes(frame, h, s, s.cols - 0.5)?;
    let phase = left
        .iter()
        .chain(&right)
        .zip((0..s.code_rows).chain(0..s.code_rows))
        .map(|(&(a, b), k)| (a + b) / 2.0 - (k + 1) as f32)
        .sum::<f32>()
        / (2 * s.code_rows) as f32;
    Some(Border {
        n,
        ticks: [top, bottom],
        dashes: [left, right],
        phase,
    })
}

/// The homography fitted again (decision 5.4) from the bright area's
/// corners and the measured centres of the ticks and dashes, each against
/// where it should be.
pub(crate) fn refit(quad: &[(f32, f32); 4], h: &Homography, b: &Border) -> Option<Homography> {
    let s = sides(b.n);
    let (c, r) = (s.cols as f64, s.rows as f64);
    let mut src: Vec<(f64, f64)> = vec![(0.0, 0.0), (c, 0.0), (c, r), (0.0, r)];
    let mut dst: Vec<(f64, f64)> = quad.iter().map(|&(x, y)| (x as f64, y as f64)).collect();
    let mut add = |ideal: (f32, f32), measured: (f32, f32)| {
        src.push((ideal.0 as f64, ideal.1 as f64));
        dst.push((measured.0 as f64, measured.1 as f64));
    };
    for (ticks, v) in b.ticks.iter().zip([0.5, s.rows - 0.5]) {
        for (k, &(a, e)) in ticks.iter().enumerate() {
            add(((2 * k + 1) as f32 + 0.5, v), h.map((a + e) / 2.0, v));
        }
    }
    for (dashes, u) in b.dashes.iter().zip([0.5, s.cols - 0.5]) {
        for (k, &(a, e)) in dashes.iter().enumerate() {
            add((u, (k + 1) as f32 + b.phase), h.map(u, (a + e) / 2.0));
        }
    }
    Homography::fit(&src, &dst)
}

/// Where a line through `a0` and `a1` meets one through `b0` and `b1`.
fn intersect(a0: (f32, f32), a1: (f32, f32), b0: (f32, f32), b1: (f32, f32)) -> (f32, f32) {
    let (d1x, d1y) = (a1.0 - a0.0, a1.1 - a0.1);
    let (d2x, d2y) = (b1.0 - b0.0, b1.1 - b0.1);
    let den = d1x * d2y - d1y * d2x;
    if den.abs() < 1e-6 {
        return a0;
    }
    let t = ((b0.0 - a0.0) * d2y - (b0.1 - a0.1) * d2x) / den;
    (a0.0 + t * d1x, a0.1 + t * d1y)
}

/// The `u` of each module column (quiet zone included) along one tick
/// row: a tick's centre, or the middle of the gap between two.
fn column_us(ticks: &[Span], side: usize) -> Vec<f32> {
    (0..side)
        .map(|x| {
            if x % 2 == 0 {
                let (a, b) = ticks[x / 2];
                (a + b) / 2.0
            } else {
                (ticks[x / 2].1 + ticks[x / 2 + 1].0) / 2.0
            }
        })
        .collect()
}

/// The code's modules sampled where the border puts them, row by row,
/// `n × n` grey levels: each column on the line between its places on the
/// two tick rows, each text row's top band on the line between its dashes
/// and its bottom band one dash height lower.
pub(crate) fn sample_modules(frame: &Luma<'_>, h: &Homography, b: &Border) -> Vec<u8> {
    let s = sides(b.n);
    let (top, bottom) = (
        column_us(&b.ticks[0], s.side),
        column_us(&b.ticks[1], s.side),
    );
    let columns: Vec<_> = top
        .iter()
        .zip(&bottom)
        .map(|(&t, &u)| (h.map(t, 0.5), h.map(u, s.rows - 0.5)))
        .collect();
    let centre = |&(a, e): &Span| (a + e) / 2.0;
    let dash_h =
        b.dashes.iter().flatten().map(|&(a, e)| e - a).sum::<f32>() / (2 * s.code_rows) as f32;
    let off = dash_h.clamp(0.3, 0.5);
    let (right_u, n) = (s.cols - 0.5, b.n);
    let mut grey = Vec::with_capacity(n * n);
    for y in QUIET..QUIET + n {
        let (l, r) = (centre(&b.dashes[0][y / 2]), centre(&b.dashes[1][y / 2]));
        let d = if y % 2 == 1 { off } else { 0.0 };
        let (r0, r1) = (h.map(0.5, l + d), h.map(right_u, r + d));
        for &(c0, c1) in &columns[QUIET..QUIET + n] {
            let (px, py) = intersect(c0, c1, r0, r1);
            grey.push(sample(frame, px, py).round() as u8);
        }
    }
    grey
}

/// The code's corners in the frame: top-left, top-right, bottom-right and
/// bottom-left of its modules, quiet zone and border excluded.
pub(crate) fn code_corners(h: &Homography, n: usize) -> [(f32, f32); 4] {
    // Module column x is cell x + 1; module row y is in text row y / 2 + 1.
    let (u0, u1) = ((QUIET + 1) as f32, (QUIET + 1 + n) as f32);
    let (v0, v1) = (1.0 + QUIET as f32 / 2.0, 1.0 + (QUIET + n) as f32 / 2.0);
    [(u0, v0), (u1, v0), (u1, v1), (u0, v1)].map(|(u, v)| h.map(u, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_of_a_version_9_code() {
        let s = sides(53);
        assert_eq!((s.side, s.code_rows), (57, 29));
        assert_eq!((s.cols, s.rows), (59.0, 31.0));
        // Ticks on cells 1, 3, …, 57: one on every even module column.
        assert_eq!(s.side.div_ceil(2), 29);
    }

    #[test]
    fn columns_on_and_between_the_ticks() {
        let ticks: Vec<Span> = (0..3)
            .map(|k| (1.0 + 2.0 * k as f32, 2.0 + 2.0 * k as f32))
            .collect();
        assert_eq!(column_us(&ticks, 5), [1.5, 2.5, 3.5, 4.5, 5.5]);
    }

    #[test]
    fn lines_meet() {
        let p = intersect((0.0, 1.0), (4.0, 1.0), (2.0, -3.0), (2.0, 5.0));
        assert_eq!(p, (2.0, 1.0));
    }
}
