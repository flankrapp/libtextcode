//! Finding the calibration border by its tick rows, on any background.
//!
//! A tick row alternates dark and light cells, one cell each, across the
//! whole code: in a frame thresholded once, a pixel row through it is a
//! long series of dark and light runs of one length. Such series are
//! gathered over the rows they span; a top and a bottom tick row that
//! line up give the border's corners and the code's size (a border of
//! `t` ticks holds a code of `2t − 5` modules). [`super::border`] then
//! places every row and column from the rulers and ticks.
//!
//! Rows are searched as they are and turned (columns), so a code turned a
//! quarter turn is found too; which way up it is, the border's checks and
//! the decode decide.

use super::geometry::Binary;

/// The fewest ticks a tick row is taken for: a version 1 code's border
/// has 13.
const MIN_TICKS: usize = 12;
/// How far a run may stray from the series' mean cell, as a fraction.
const EVEN: f32 = 0.4;
/// The fewest pixels per cell.
const MIN_CELL_PX: f32 = 1.5;

/// A series of alternating runs along one pixel row: from its first dark
/// run's start to its last dark run's end, its dark runs and its cell.
#[derive(Clone, Copy, Debug)]
struct Series {
    y: usize,
    x0: f32,
    x1: f32,
    ticks: usize,
    cell: f32,
}

/// The long alternating series of one pixel row.
fn series(binary: &Binary, y: usize) -> Vec<Series> {
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for x in 0..binary.w {
        let dark = binary.at(x, y);
        match runs.last_mut() {
            Some(r) if r.2 == dark => r.1 += 1,
            _ => runs.push((x, 1, dark)),
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        if !runs[i].2 {
            i += 1;
            continue;
        }
        // Extend from this dark run while the runs keep one length.
        let (mut sum, mut count, mut last_dark, mut j) = (runs[i].1 as f32, 1.0f32, i, i + 1);
        while j < runs.len() {
            let mean = sum / count;
            if (runs[j].1 as f32 - mean).abs() > EVEN * mean {
                break;
            }
            sum += runs[j].1 as f32;
            count += 1.0;
            if runs[j].2 {
                last_dark = j;
            }
            j += 1;
        }
        let ticks = (last_dark - i) / 2 + 1;
        let cell = sum / count;
        if ticks >= MIN_TICKS && cell >= MIN_CELL_PX {
            out.push(Series {
                y,
                x0: runs[i].0 as f32,
                x1: (runs[last_dark].0 + runs[last_dark].1) as f32,
                ticks,
                cell,
            });
        }
        i = last_dark.max(i) + 1;
    }
    out
}

/// A tick row: the series of neighbouring pixel rows that line up.
#[derive(Clone, Copy, Debug)]
struct TickRow {
    top: usize,
    bottom: usize,
    x0: f32,
    x1: f32,
    ticks: usize,
    cell: f32,
}

fn tick_rows(binary: &Binary) -> Vec<TickRow> {
    let mut rows: Vec<TickRow> = Vec::new();
    for y in 0..binary.h {
        for s in series(binary, y) {
            let same = rows.iter_mut().rev().find(|r| {
                r.ticks == s.ticks
                    && r.bottom + 2 >= s.y
                    && (r.x0 - s.x0).abs() <= s.cell
                    && (r.x1 - s.x1).abs() <= s.cell
            });
            match same {
                Some(r) => r.bottom = s.y,
                None => rows.push(TickRow {
                    top: s.y,
                    bottom: s.y,
                    x0: s.x0,
                    x1: s.x1,
                    ticks: s.ticks,
                    cell: s.cell,
                }),
            }
        }
    }
    // A tick row is a text row tall: more than a pixel or two.
    rows.retain(|r| r.bottom - r.top >= 2);
    rows
}

/// The border's quads (top-left, top-right, bottom-right, bottom-left of
/// its outer edge, in `binary`'s pixels) and their codes' sides, from
/// pairs of tick rows that line up, the closest pairs first.
fn quads(binary: &Binary) -> Vec<([(f32, f32); 4], usize)> {
    let rows = tick_rows(binary);
    let mut pairs = Vec::new();
    for top in &rows {
        for bottom in &rows {
            let cell = (top.cell + bottom.cell) / 2.0;
            if bottom.top <= top.bottom
                || bottom.ticks != top.ticks
                || (top.x0 - bottom.x0).abs() > 2.0 * cell
                || (top.x1 - bottom.x1).abs() > 2.0 * cell
            {
                continue;
            }
            let n = 2 * top.ticks as isize - 5;
            if n < 21 || (n - 17) % 4 != 0 {
                continue;
            }
            // The border is about as tall as it is wide: rows of two
            // modules, each about two cells tall.
            let (wide, tall) = (top.x1 - top.x0, (bottom.bottom - top.top) as f32);
            if !(0.5..=2.0).contains(&(tall / wide)) {
                continue;
            }
            let misfit = (top.x0 - bottom.x0).abs() + (top.x1 - bottom.x1).abs();
            let quad = [
                (top.x0 - top.cell, top.top as f32),
                (top.x1 + top.cell, top.top as f32),
                (bottom.x1 + bottom.cell, (bottom.bottom + 1) as f32),
                (bottom.x0 - bottom.cell, (bottom.bottom + 1) as f32),
            ];
            pairs.push((misfit, quad, n as usize));
        }
    }
    pairs.sort_by(|p, q| p.0.total_cmp(&q.0));
    pairs.into_iter().map(|(_, q, n)| (q, n)).collect()
}

/// The border's quads and code sides, found in the frame's rows and in its
/// columns, in frame pixels. A quad from the columns starts at the
/// corner a quarter turn round, so its four turns are worth trying.
pub(crate) fn candidates(binary: &Binary) -> Vec<([(f32, f32); 4], usize)> {
    let mut out = quads(binary);
    // Swapping x and y mirrors the quad: reorder it to run clockwise.
    let swap = |q: [(f32, f32); 4]| [q[0], q[3], q[2], q[1]].map(|(x, y)| (y, x));
    out.extend(
        quads(&binary.transposed())
            .into_iter()
            .map(|(q, n)| (swap(q), n)),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_row_is_a_long_even_series() {
        // Light, then 15 ticks of 3 dark and 3 light pixels, then light.
        let w = 120;
        let mut dark = vec![false; w * 6];
        for y in 1..5 {
            for k in 0..15 {
                for x in 10 + 6 * k..13 + 6 * k {
                    dark[y * w + x] = true;
                }
            }
        }
        let binary = Binary { w, h: 6, dark };
        let s = series(&binary, 2);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].x0, s[0].x1, s[0].ticks), (10.0, 97.0, 15));
        let rows = tick_rows(&binary);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].top, rows[0].bottom), (1, 4));
    }
}
