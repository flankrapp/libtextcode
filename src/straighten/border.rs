//! The grid from the calibration border (decision 6), for a code drawn with
//! half blocks and a quiet zone of two modules.
//!
//! Layout coordinates, in character cells: `u` counts cells from the left
//! ruler's left edge, `v` text rows from the top tick row's top edge, so
//! the bright area runs from (0, 0) to (`cols`, `rows`). Around the code
//! and its quiet zone (`side = n + 4` modules, one per cell across and two
//! per text row down):
//!
//! - the rulers, cells `u = 0` and `u = side + 1`, alternate `█` and `▀`
//!   down the code's text rows, from `█` (the plan's 2026-12-06 12:56 EST
//!   amendment): read as modules they run dark, dark, dark, light. A `█`
//!   row is dark edge to edge, so where each pair of rows begins shows,
//!   and the `▀` row's dark part shows where a terminal draws the top
//!   band within its row. The first drawing, `▀` in every row (a "dash"
//!   per row), is still read;
//! - the tick rows, `v = 0` and `v = code rows + 1`, alternate dark and
//!   light cells, dark at the odd cells `1, 3, …, side` (side is odd), so
//!   there are `(side + 1) / 2` ticks, one on every other module column.
//!
//! The ticks give each module column (on a tick, or between two), the
//! rulers each text row and where its two bands lie, and each module is
//! sampled where its column line meets its row line, at the centre of its
//! own band.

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
/// The shortest run, in rows, taken for a ruler's `█`: its glyph box
/// less a gap of up to 8 px in rows of 16 px or more.
const FULL_BLOCK: f32 = 0.55;
/// How far a pair of rows' pitch may stray from the mean, as a fraction.
const EVEN_ROWS: f32 = 0.25;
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
    /// The left and the right rulers, as read.
    rulers: [Ruler; 2],
}

/// One ruler, read: where to sample each of the code's text rows, and the
/// points the refit fits to.
#[derive(Clone, Debug)]
struct Ruler {
    /// Per text row of the code, top to bottom: the `v` of its top band's
    /// centre and of its bottom band's.
    bands: Vec<(f32, f32)>,
    /// Measured `v` of marks whose ideal `v` is known: `(ideal, measured)`.
    marks: Vec<(f32, f32)>,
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

/// The ruler at `u`, drawn either way: alternating `█` and `▀`, or `▀` in
/// every row.
fn ruler(frame: &Luma<'_>, h: &Homography, s: Sides, u: f32) -> Option<Ruler> {
    let (p, step) = profile(frame, h, true, u, (-0.5, s.rows + 0.5), HALF);
    let runs = dark_runs(&p, -0.5, step);
    alternating(&runs, s).or_else(|| dashes(&runs, s))
}

/// `▀` in every row: one dash per text row, evenly spaced, the first in
/// row 1. Each top band is sampled on its dash and each bottom band one
/// dash height lower (kept within 0.3 to 0.5 of a row).
fn dashes(runs: &[Span], s: Sides) -> Option<Ruler> {
    let runs: Vec<Span> = runs.iter().copied().filter(|&(a, b)| b - a < 0.8).collect();
    let first = runs.first().map(|&(a, b)| (a + b) / 2.0)?;
    if runs.len() != s.code_rows || !even(&runs, 1.0) || (first - 1.5).abs() > SLACK {
        return None;
    }
    let centre = |&(a, b): &Span| (a + b) / 2.0;
    let phase = runs
        .iter()
        .enumerate()
        .map(|(k, r)| centre(r) - (k + 1) as f32)
        .sum::<f32>()
        / runs.len() as f32;
    let off = (runs.iter().map(|&(a, b)| b - a).sum::<f32>() / runs.len() as f32).clamp(0.3, 0.5);
    Some(Ruler {
        bands: runs.iter().map(|r| (centre(r), centre(r) + off)).collect(),
        marks: runs
            .iter()
            .enumerate()
            .map(|(k, r)| ((k + 1) as f32 + phase, centre(r)))
            .collect(),
    })
}

/// Alternating `█` and `▀` from row 1.
///
/// A terminal draws both glyphs in the same glyph box, which need not fill
/// the row: Terminal.app leaves a light gap of 2 to 8 px below its `█`
/// once there is line spacing. So each `█` run's start is the top of its
/// row's glyph box, one per pair of rows; the `▀` run of the next row
/// starts a row's pitch lower and ends where the glyph box's top half
/// does. Where no line spacing parts them, the `█` runs on into the `▀`
/// and fills its row. Each row's top module is sampled at the centre of
/// the `▀`'s dark part and its bottom module between that and the end of
/// the glyph box, the part of the row's background known to be its own.
fn alternating(runs: &[Span], s: Sides) -> Option<Ruler> {
    let pairs = s.code_rows.div_ceil(2);
    // The `█` rows: dark over most of a row, one per pair of rows.
    let full: Vec<usize> = (0..runs.len())
        .filter(|&i| runs[i].1 - runs[i].0 >= FULL_BLOCK)
        .collect();
    if full.len() != pairs {
        return None;
    }
    let starts: Vec<f32> = full.iter().map(|&i| runs[i].0).collect();
    if (starts[0] - 1.0).abs() > SLACK {
        return None;
    }
    let pitch = if pairs > 1 {
        (starts[pairs - 1] - starts[0]) / (2 * (pairs - 1)) as f32
    } else {
        1.0
    };
    if !(0.75..=1.25).contains(&pitch)
        || starts
            .windows(2)
            .any(|w| ((w[1] - w[0]) - 2.0 * pitch).abs() > EVEN_ROWS * pitch)
    {
        return None;
    }
    // Per pair with a `▀` row: the `█`'s length, and the `▀`'s dark part
    // from the top of its glyph box (start, end).
    let mut block = Vec::new();
    let mut half = Vec::new();
    for (j, &i) in full.iter().enumerate() {
        if 2 * j + 2 > s.code_rows {
            break;
        }
        let next_top = starts[j] + pitch;
        let (a, b) = runs[i];
        if b > next_top + 0.1 * pitch {
            // Joined: the `█` fills its row, the `▀` starts on its row's top.
            block.push(next_top - a);
            half.push((0.0, b - next_top));
        } else {
            let &(c, d) = runs.get(i + 1)?;
            if (c - next_top).abs() > 0.5 * pitch || d - c >= FULL_BLOCK {
                return None;
            }
            block.push(b - a);
            half.push((c - next_top, d - next_top));
        }
    }
    if block.is_empty() {
        return None;
    }
    let count = block.len() as f32;
    let g1 = block.iter().sum::<f32>() / count;
    let h0 = half.iter().map(|h| h.0).sum::<f32>() / count;
    let h1 = half.iter().map(|h| h.1).sum::<f32>() / count;
    if !(h1 > h0 && g1 > h1 + 0.05 * pitch && g1 <= 1.1 * pitch) {
        return None;
    }
    let (top_centre, bottom_centre) = ((h0 + h1) / 2.0, (h1 + g1) / 2.0);
    let row_top = |r: usize| starts[r / 2] + if r % 2 == 1 { pitch } else { 0.0 };
    Some(Ruler {
        bands: (0..s.code_rows)
            .map(|r| (row_top(r) + top_centre, row_top(r) + bottom_centre))
            .collect(),
        marks: starts
            .iter()
            .enumerate()
            .map(|(j, &v)| ((2 * j + 1) as f32, v))
            .collect(),
    })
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
    let left = ruler(frame, h, s, 0.5)?;
    let right = ruler(frame, h, s, s.cols - 0.5)?;
    Some(Border {
        n,
        ticks: [top, bottom],
        rulers: [left, right],
    })
}

/// The homography fitted again (decision 5.4) from the bright area's
/// corners and the measured ticks and ruler marks, each against where it
/// should be.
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
    for (ruler, u) in b.rulers.iter().zip([0.5, s.cols - 0.5]) {
        for &(ideal, measured) in &ruler.marks {
            add((u, ideal), h.map(u, measured));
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
/// two tick rows, each band of each text row on the line between where
/// the two rulers place it.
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
    let (right_u, n) = (s.cols - 0.5, b.n);
    let band = |ruler: &Ruler, y: usize| {
        let (top, bottom) = ruler.bands[y / 2];
        if y % 2 == 1 { bottom } else { top }
    };
    let mut grey = Vec::with_capacity(n * n);
    for y in QUIET..QUIET + n {
        let (l, r) = (band(&b.rulers[0], y), band(&b.rulers[1], y));
        let (r0, r1) = (h.map(0.5, l), h.map(right_u, r));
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
