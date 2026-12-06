//! The grid from QR's own timing patterns, for a code drawn with half
//! blocks (two modules per text row) and a quiet zone of four modules.
//!
//! Layout coordinates: `u` counts modules from the quiet zone's left edge,
//! `v` text rows from its top. With an even quiet zone, timing column 6
//! shows a dark top band and a light bottom band in every text row between
//! the finders (the "dashes"), and timing row 6 is the top band of text row
//! 5, alternating dark and light modules (the "ticks"). For the right
//! version there are exactly (N − 15) / 2 of each, evenly spaced.

use std::collections::VecDeque;

use super::geometry::{Homography, otsu, sample};
use crate::luma::Luma;

/// Modules of quiet zone the code is drawn with.
const QUIET: usize = 4;
/// The timing column's centre, in modules from the quiet zone's edge.
const TIMING_U: f32 = (QUIET + 6) as f32 + 0.5;
/// The text row holding timing row 6 in its top band.
const TIMING_ROW: f32 = ((QUIET + 6) / 2) as f32;
/// Run spacing may stray this far from its mean, as a fraction of it, and
/// the mean this far from its nominal pitch.
const EVEN: f32 = 0.25;
/// Profile samples per pixel along a line.
const SAMPLES_PER_PX: f32 = 2.0;
/// The fewest pixels per module the grid is looked for at.
pub(super) const MIN_MODULE_PX: f32 = 1.5;

/// A dark run along a profile: start and end, in layout units.
pub(super) type Span = (f32, f32);

/// What the timing patterns showed, in the layout of one homography.
#[derive(Clone, Debug)]
pub(crate) struct Timing {
    /// Modules per side.
    pub n: usize,
    /// The dashes of timing column 6, one per text row from row 6.
    dashes: Vec<Span>,
    /// The ticks of timing row 6, one per even module from module 8.
    ticks: Vec<Span>,
    /// Where the ticks were read: `v` of their line.
    tick_v: f32,
    /// The dashes' mean centre within their rows (0 the row's top).
    phase: f32,
    /// How far below its text row's top each dash's centre lies, in rows:
    /// the rows' tops counted from the top-left finder's top down the
    /// timing column (its text rows 2 to 4 are dark edge to edge) at the
    /// dashes' pitch. `None` when that did not show.
    lead: Option<f32>,
}

/// Modules per side and text rows per side, quiet zone included.
fn sides(n: usize) -> (usize, f32) {
    let s = n + 2 * QUIET;
    (s, (s + 1) as f32 / 2.0)
}

/// The homography of version side `n` onto `quad` (top-left, top-right,
/// bottom-right, bottom-left of the quiet zone, as the code lies).
pub(crate) fn coarse(quad: &[(f32, f32); 4], n: usize) -> Option<Homography> {
    let (s, rows) = sides(n);
    let s = s as f64;
    let rows = rows as f64;
    let src = [(0.0, 0.0), (s, 0.0), (s, rows), (0.0, rows)];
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
        .filter(move |&n| across / sides(n).0 as f32 >= MIN_MODULE_PX)
}

/// Mean grey along a line of layout space, with each sample the mean of
/// five taps spread `±half` across it: along `v` at `u = fixed` when
/// `vertical`, along `u` at `v = fixed` otherwise. Returns the profile and
/// its step in layout units.
pub(super) fn profile(
    frame: &Luma<'_>,
    h: &Homography,
    vertical: bool,
    fixed: f32,
    (t0, t1): (f32, f32),
    half: f32,
) -> (Vec<f32>, f32) {
    let at = |t: f32, f: f32| if vertical { h.map(f, t) } else { h.map(t, f) };
    let (a, b) = (at(t0, fixed), at(t1, fixed));
    let px = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    let n = ((px * SAMPLES_PER_PX).ceil() as usize).clamp(16, 1 << 14);
    let step = (t1 - t0) / n as f32;
    let values = (0..n)
        .map(|i| {
            let t = t0 + i as f32 * step;
            (0..5)
                .map(|k| {
                    let (x, y) = at(t, fixed + (k as f32 - 2.0) * half / 2.0);
                    sample(frame, x, y)
                })
                .sum::<f32>()
                / 5.0
        })
        .collect();
    (values, step)
}

/// The midpoint of the least and greatest value within `±win` of each
/// sample, by monotonic queues.
fn local_midpoints(p: &[f32], win: usize) -> Vec<f32> {
    let n = p.len();
    let mut out = Vec::with_capacity(n);
    let (mut lo, mut hi): (VecDeque<usize>, VecDeque<usize>) = (VecDeque::new(), VecDeque::new());
    let mut next = 0;
    for i in 0..n {
        while next < n && next <= i + win {
            while lo.back().is_some_and(|&j| p[j] >= p[next]) {
                lo.pop_back();
            }
            lo.push_back(next);
            while hi.back().is_some_and(|&j| p[j] <= p[next]) {
                hi.pop_back();
            }
            hi.push_back(next);
            next += 1;
        }
        while lo.front().is_some_and(|&j| j + win < i) {
            lo.pop_front();
        }
        while hi.front().is_some_and(|&j| j + win < i) {
            hi.pop_front();
        }
        out.push((p[lo[0]] + p[hi[0]]) / 2.0);
    }
    out
}

/// The dark runs of a profile against a local threshold (the midpoint of
/// the darkest and lightest within two layout units), with edges
/// interpolated between samples. Runs touching either end are dropped, and
/// so are slivers of a fifth of a unit or less.
pub(super) fn dark_runs(p: &[f32], t0: f32, step: f32) -> Vec<Span> {
    let win = (2.0 / step).ceil() as usize;
    let threshold = local_midpoints(p, win);
    let dark = |i: usize| p[i] < threshold[i];
    let cross = |i: usize| {
        let (a, b) = (p[i - 1] - threshold[i - 1], p[i] - threshold[i]);
        let f = if (a - b).abs() > 1e-6 {
            a / (a - b)
        } else {
            0.5
        };
        t0 + (i as f32 - 1.0 + f) * step
    };
    let mut runs = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..p.len() {
        match (dark(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if s > 0 {
                    runs.push((cross(s), cross(i)));
                }
                start = None;
            }
            _ => {}
        }
    }
    runs.retain(|&(a, b)| b - a > 0.2);
    runs
}

/// Whether run centres are evenly spaced at about `pitch`.
pub(super) fn even(runs: &[Span], pitch: f32) -> bool {
    let centres: Vec<f32> = runs.iter().map(|r| (r.0 + r.1) / 2.0).collect();
    let gaps: Vec<f32> = centres.windows(2).map(|w| w[1] - w[0]).collect();
    if gaps.is_empty() {
        return false;
    }
    let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
    (mean - pitch).abs() <= EVEN * pitch && gaps.iter().all(|g| (g - mean).abs() <= EVEN * mean)
}

/// Reads the timing patterns of a code of side `n` through `h`. `None`
/// unless both show exactly (n − 15) / 2 evenly spaced runs.
pub(crate) fn measure(frame: &Luma<'_>, h: &Homography, n: usize) -> Option<Timing> {
    let (s, rows) = sides(n);
    let want = (n - 15) / 2;
    let (vt, step) = profile(frame, h, true, TIMING_U, (0.25, rows - 0.25), 0.4);
    let column = dark_runs(&vt, 0.25, step);
    // The finder down the timing column: text rows 2 to 4 at least.
    let finder_top = QUIET as f32 / 2.0;
    let finder_start = column
        .iter()
        .find(|&&(a, b)| b - a > 2.5 && (a - finder_top).abs() < 0.75)
        .map(|&(a, _)| a);
    let dashes: Vec<Span> = column
        .into_iter()
        .filter(|&(a, b)| {
            let c = (a + b) / 2.0;
            // From text row 6: row 5's dash belongs to the finder, and
            // shows apart from it only where a light seam cuts it off,
            // with its centre up to 0.85 of the way down its row.
            b - a < 0.8 && c > TIMING_ROW + 0.85 && c < (n as f32 - 3.0) / 2.0
        })
        .collect();
    if dashes.len() != want || !even(&dashes, 1.0) {
        return None;
    }
    let phase = dashes
        .iter()
        .enumerate()
        .map(|(k, &(a, b))| (a + b) / 2.0 - (TIMING_ROW + 1.0 + k as f32))
        .sum::<f32>()
        / want as f32;
    let centre = |&(a, b): &Span| (a + b) / 2.0;
    let pitch = (centre(&dashes[want - 1]) - centre(&dashes[0])) / (want - 1).max(1) as f32;
    let half = dashes.iter().map(|&(a, b)| b - a).sum::<f32>() / (2.0 * want as f32);
    let lead = finder_start
        .map(|top| {
            dashes
                .iter()
                .enumerate()
                .map(|(k, d)| {
                    let row = (TIMING_ROW as usize + 1 + k) as f32 - finder_top;
                    centre(d) - (top + row * pitch)
                })
                .sum::<f32>()
                / want as f32
        })
        .filter(|&lead| lead >= half - 0.15 && lead <= 1.0 - half + 0.15);
    // The top band is thin (about 0.4 of a row): try small offsets.
    let first = (QUIET + 8) as f32;
    let last = (s - QUIET - 7) as f32;
    for d in [0.0f32, -0.06, 0.06, -0.12, 0.12, -0.18, 0.18] {
        let tick_v = TIMING_ROW + phase + d;
        let (ht, step) = profile(frame, h, false, tick_v, (0.25, s as f32 - 0.25), 0.1);
        let ticks: Vec<Span> = dark_runs(&ht, 0.25, step)
            .into_iter()
            .filter(|&(a, b)| {
                let c = (a + b) / 2.0;
                b - a < 1.6 && c > first && c < last
            })
            .collect();
        if ticks.len() == want && even(&ticks, 2.0) {
            return Some(Timing {
                n,
                dashes,
                ticks,
                tick_v,
                phase,
                lead,
            });
        }
    }
    None
}

/// The homography fitted again (decision 5.4) from the quiet zone's corners
/// (all but the bottom-right) and the measured centres of the dashes and
/// ticks, each against where it should be.
pub(crate) fn refit(quad: &[(f32, f32); 4], h: &Homography, t: &Timing) -> Option<Homography> {
    let (s, rows) = sides(t.n);
    // The bottom-right corner is left out: nothing there was measured,
    // and off axis it lies away from where the other three put it.
    let mut src: Vec<(f64, f64)> = vec![(0.0, 0.0), (s as f64, 0.0), (0.0, rows as f64)];
    let mut dst: Vec<(f64, f64)> = [quad[0], quad[1], quad[3]]
        .iter()
        .map(|&(x, y)| (x as f64, y as f64))
        .collect();
    let mut add = |ideal: (f32, f32), measured: (f32, f32)| {
        src.push((ideal.0 as f64, ideal.1 as f64));
        dst.push((measured.0 as f64, measured.1 as f64));
    };
    for (k, &(a, b)) in t.dashes.iter().enumerate() {
        let ideal = (TIMING_U, TIMING_ROW + 1.0 + k as f32 + t.phase);
        add(ideal, h.map(TIMING_U, (a + b) / 2.0));
    }
    for (k, &(a, b)) in t.ticks.iter().enumerate() {
        let ideal = ((QUIET + 8 + 2 * k) as f32 + 0.5, t.tick_v);
        add(ideal, h.map((a + b) / 2.0, t.tick_v));
    }
    Homography::fit(&src, &dst)
}

/// Fills NaN entries from a least-squares line through the others.
fn fill_linear(v: &mut [f32]) {
    let known: Vec<(f32, f32)> = v
        .iter()
        .enumerate()
        .filter(|(_, y)| !y.is_nan())
        .map(|(i, &y)| (i as f32, y))
        .collect();
    let (a, b) = super::geometry::fit_line(&known);
    for (i, y) in v.iter_mut().enumerate() {
        if y.is_nan() {
            *y = a + b * i as f32;
        }
    }
}

/// The code's modules sampled where the timing patterns put them, row by
/// row, `n × n` grey levels: each column on its tick or between two, each
/// text row's top band on its dash and its bottom band in the rest of
/// its row, outside the dash.
pub(crate) fn sample_modules(frame: &Luma<'_>, h: &Homography, t: &Timing) -> Vec<u8> {
    let (s, rows) = sides(t.n);
    let mut cu = vec![f32::NAN; s];
    for (k, &(a, b)) in t.ticks.iter().enumerate() {
        cu[QUIET + 8 + 2 * k] = (a + b) / 2.0;
        if let Some(next) = t.ticks.get(k + 1) {
            cu[QUIET + 9 + 2 * k] = (b + next.0) / 2.0;
        }
    }
    fill_linear(&mut cu);
    let mut rv = vec![f32::NAN; rows as usize];
    for (k, &(a, b)) in t.dashes.iter().enumerate() {
        rv[TIMING_ROW as usize + 1 + k] = (a + b) / 2.0;
    }
    fill_linear(&mut rv);
    // A dash is the top module, drawn as the half block's glyph; the rest
    // of its row is the cell's background, the bottom module. Where the
    // rows begin is known (`lead`), the bottom module is sampled in
    // the middle of the larger part of the row outside the glyph, above
    // or below it; else halfway from a dash's end to the next one's start.
    let half = t.dashes.iter().map(|&(a, b)| b - a).sum::<f32>() / (2.0 * t.dashes.len() as f32);
    let gaps: Vec<f32> = t
        .dashes
        .windows(2)
        .map(|w| (w[0].1 + w[1].0) / 2.0 - (w[0].0 + w[0].1) / 2.0)
        .collect();
    let mean_gap = (gaps.iter().sum::<f32>() / gaps.len().max(1) as f32).clamp(0.25, 0.75);
    let bottom_v = |row: usize, top: f32| -> f32 {
        let Some(lead) = t.lead else {
            return top + mean_gap;
        };
        let next = rv.get(row + 1).copied().unwrap_or(top + 1.0);
        let (start, end) = (top - half, top + half);
        let (above, below) = (top - lead, next - lead);
        if below - end >= start - above {
            (end + below) / 2.0
        } else {
            (above + start) / 2.0
        }
    };
    let n = t.n;
    let mut grey = Vec::with_capacity(n * n);
    for y in 0..n {
        let ya = y + QUIET;
        let top = rv[ya / 2];
        let v = if ya % 2 == 1 {
            bottom_v(ya / 2, top)
        } else {
            top
        };
        for x in 0..n {
            let (px, py) = h.map(cu[x + QUIET], v);
            grey.push(sample(frame, px, py).round() as u8);
        }
    }
    grey
}

/// The bits of sampled modules, dark as `true`: one Otsu threshold over all
/// of them, or one per band (top-band rows and bottom-band rows).
pub(crate) fn binarise(grey: &[u8], n: usize, per_band: bool) -> Vec<bool> {
    if per_band {
        // Module row y is a top band when y + QUIET is even.
        let band = |b: usize| {
            otsu(
                (0..n * n)
                    .filter(move |i| (i / n + QUIET) % 2 == b)
                    .map(|i| grey[i]),
            )
        };
        let t = [band(0), band(1)];
        (0..n * n)
            .map(|i| grey[i] <= t[(i / n + QUIET) % 2])
            .collect()
    } else {
        let t = otsu(grey.iter().copied());
        grey.iter().map(|&v| v <= t).collect()
    }
}

/// The code's corners in the frame: top-left, top-right, bottom-right and
/// bottom-left of its modules, quiet zone excluded.
pub(crate) fn code_corners(h: &Homography, n: usize) -> [(f32, f32); 4] {
    let (q, e) = (QUIET as f32, (QUIET + n) as f32);
    [(q, q / 2.0), (e, q / 2.0), (e, e / 2.0), (q, e / 2.0)].map(|(u, v)| h.map(u, v))
}

#[cfg(test)]
impl Timing {
    /// Where the half block's glyph lies within a text row, from the row's
    /// top, in rows: (start, end); `None` when the row tops did not show.
    pub(crate) fn glyph_in_row(&self) -> Option<(f32, f32)> {
        let half =
            self.dashes.iter().map(|&(a, b)| b - a).sum::<f32>() / (2.0 * self.dashes.len() as f32);
        self.lead.map(|lead| (lead - half, lead + half))
    }

    /// The dashes' pitch through `h`, in pixels.
    pub(crate) fn pitch_px(&self, h: &Homography) -> f32 {
        let (first, last) = (self.dashes[0], self.dashes[self.dashes.len() - 1]);
        let (a, b) = (
            h.map(TIMING_U, (first.0 + first.1) / 2.0),
            h.map(TIMING_U, (last.0 + last.1) / 2.0),
        );
        (a.0 - b.0).hypot(a.1 - b.1) / (self.dashes.len() - 1) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_midpoints_match_a_direct_window() {
        let p: Vec<f32> = (0..200)
            .map(|i| ((i * 37 % 101) as f32).sin() * 50.0)
            .collect();
        for win in [1, 3, 10, 80, 400] {
            let fast = local_midpoints(&p, win);
            for i in 0..p.len() {
                let w = &p[i.saturating_sub(win)..(i + win + 1).min(p.len())];
                let lo = w.iter().copied().fold(f32::MAX, f32::min);
                let hi = w.iter().copied().fold(f32::MIN, f32::max);
                assert_eq!(fast[i], (lo + hi) / 2.0, "win {win} at {i}");
            }
        }
    }

    #[test]
    fn runs_and_their_spacing() {
        // Dark runs of 0.5 every 1.0, sampled every 0.05, from t = 0.
        let p: Vec<f32> = (0..200)
            .map(|i| {
                if (i as f32 * 0.05 + 0.25) % 1.0 < 0.5 {
                    20.0
                } else {
                    220.0
                }
            })
            .collect();
        let runs = dark_runs(&p, 0.0, 0.05);
        assert!(runs.len() >= 8, "{runs:?}");
        assert!(even(&runs, 1.0));
        assert!(!even(&runs, 2.0));
        let mut uneven = runs.clone();
        uneven[3].0 += 0.4;
        uneven[3].1 += 0.4;
        assert!(!even(&uneven, 1.0));
    }
}
