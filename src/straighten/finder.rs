//! Finding a terminal-drawn code by its own finder patterns, so that the
//! straightener needs no bright area around it: on a light terminal the
//! code's quiet zone runs into the window.
//!
//! In a frame thresholded once (Otsu), each pixel row is cut into runs,
//! and every five runs dark, light, dark, light, dark in the proportions
//! 1:1:3:1:1 are a finder's cross-section. A terminal draws its rows with
//! seams (the line spacing, a glyph narrower than its cell), so runs much
//! thinner than the pattern's modules are first merged into their
//! neighbours; each pattern is then checked down its centre column the
//! same way, with a looser tolerance for the uneven half-row bands. Close
//! hits are clustered into finders, and the three that make a right angle
//! give the code's corners and an estimate of its size.
//!
//! What this finds only seeds the grid: the timing patterns then place
//! every module ([`super::timing`]).

use super::geometry::{Binary, Homography};

/// Seams of up to this many pixels are merged, each trial one wider.
const MAX_SEAM_PX: usize = 3;
/// A merged seam is at most this fraction of the pattern's module.
const SEAM_OF_MODULE: f32 = 0.34;
/// The fewest pixels per module a finder is looked for at.
const MIN_MODULE_PX: f32 = 2.0;
/// The most finders considered, the most often hit first.
const MAX_FINDERS: usize = 12;
/// The quiet zone of the timing layout the corners are given in.
const QUIET: f32 = 4.0;

/// A run of one colour along a line: its start and length in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    start: usize,
    len: usize,
    dark: bool,
}

/// The runs of `line`, after merging every run of at most `seam` pixels
/// that lies between two runs of the other colour into them.
fn runs(line: impl Iterator<Item = bool>, seam: usize) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, dark) in line.enumerate() {
        match out.last_mut() {
            Some(r) if r.dark == dark => r.len += 1,
            _ => out.push(Run {
                start: i,
                len: 1,
                dark,
            }),
        }
    }
    if seam == 0 {
        return out;
    }
    let mut merged: Vec<Run> = Vec::with_capacity(out.len());
    let mut i = 0;
    while i < out.len() {
        let r = out[i];
        let between = !merged.is_empty() && i + 1 < out.len();
        if between && r.len <= seam {
            // Fold this run and the next into the previous one.
            let last = merged.last_mut().unwrap();
            last.len += r.len + out[i + 1].len;
            i += 2;
        } else {
            merged.push(r);
            i += 1;
        }
    }
    merged
}

/// Whether five run lengths go 1:1:3:1:1 within `tolerance` of a module
/// for the ones (and three times it for the three); the module if so.
fn finder_ratio(lens: [usize; 5], tolerance: f32) -> Option<f32> {
    let total: usize = lens.iter().sum();
    let m = total as f32 / 7.0;
    let near = |len: usize, want: f32| (len as f32 - want * m).abs() <= tolerance * m * want.sqrt();
    (near(lens[0], 1.0)
        && near(lens[1], 1.0)
        && near(lens[2], 3.0)
        && near(lens[3], 1.0)
        && near(lens[4], 1.0))
    .then_some(m)
}

/// A finder pattern's centre and its module, across and down.
#[derive(Clone, Copy, Debug)]
struct Hit {
    x: f32,
    y: f32,
    across: f32,
    down: f32,
}

/// The finder cross-sections of one dark/light picture.
fn hits(binary: &Binary) -> Vec<Hit> {
    let (w, h) = (binary.w, binary.h);
    let at = |x: usize, y: usize| binary.at(x, y);
    let mut out = Vec::new();
    for seam in 0..=MAX_SEAM_PX {
        for y in 0..h {
            let row = runs((0..w).map(|x| at(x, y)), seam);
            for i in 0..row.len().saturating_sub(4) {
                let five = &row[i..i + 5];
                if !five[0].dark {
                    continue;
                }
                let lens = [0, 1, 2, 3, 4].map(|k| five[k].len);
                let Some(across) = finder_ratio(lens, 0.5) else {
                    continue;
                };
                if across < MIN_MODULE_PX || (seam > 0 && (seam as f32) > SEAM_OF_MODULE * across) {
                    continue;
                }
                let core = five[2];
                let x = core.start as f32 + core.len as f32 / 2.0;
                if let Some((y, down)) = down_check(&at, h, x as usize, y, seam, across) {
                    out.push(Hit { x, y, across, down });
                }
            }
        }
    }
    out
}

/// The same pattern down column `x` through row `y`, looser, for the
/// uneven half-row bands: its centre row and its module down.
fn down_check(
    at: &impl Fn(usize, usize) -> bool,
    h: usize,
    x: usize,
    y: usize,
    seam: usize,
    across: f32,
) -> Option<(f32, f32)> {
    let column = runs((0..h).map(|yy| at(x, yy)), seam);
    let k = column
        .iter()
        .position(|r| r.start <= y && y < r.start + r.len)?;
    if k < 2 || k + 2 >= column.len() || !column[k].dark {
        return None;
    }
    let lens = [k - 2, k - 1, k, k + 1, k + 2].map(|j| column[j].len);
    let down = finder_ratio(lens, 0.7)?;
    if !(0.5..=2.5).contains(&(down / across)) {
        return None;
    }
    let core = column[k];
    Some((core.start as f32 + core.len as f32 / 2.0, down))
}

/// A finder: the mean of the hits clustered into it.
#[derive(Clone, Copy, Debug)]
struct Finder {
    x: f32,
    y: f32,
    across: f32,
    down: f32,
    count: usize,
}

/// Hits within a module of each other, clustered.
fn cluster(hits: &[Hit]) -> Vec<Finder> {
    let mut finders: Vec<Finder> = Vec::new();
    for hit in hits {
        let near = finders.iter_mut().find(|f| {
            (f.x - hit.x).abs() <= f.across.max(hit.across)
                && (f.y - hit.y).abs() <= f.down.max(hit.down)
        });
        match near {
            Some(f) => {
                let n = f.count as f32;
                let mix = |a: f32, b: f32| (a * n + b) / (n + 1.0);
                (f.x, f.y) = (mix(f.x, hit.x), mix(f.y, hit.y));
                (f.across, f.down) = (mix(f.across, hit.across), mix(f.down, hit.down));
                f.count += 1;
            }
            None => finders.push(Finder {
                x: hit.x,
                y: hit.y,
                across: hit.across,
                down: hit.down,
                count: 1,
            }),
        }
    }
    finders.retain(|f| f.count >= 2);
    finders.sort_by(|a, b| b.count.cmp(&a.count));
    finders.truncate(MAX_FINDERS);
    finders
}

/// Three finders as the code's top-left, top-right and bottom-left, the
/// best right angles first.
fn corners(finders: &[Finder]) -> Vec<[Finder; 3]> {
    let mut found: Vec<(f32, [Finder; 3])> = Vec::new();
    let n = finders.len();
    for c in 0..n {
        for a in 0..n {
            for b in a + 1..n {
                if a == c || b == c {
                    continue;
                }
                let (fc, fa, fb) = (finders[c], finders[a], finders[b]);
                let similar = |p: f32, q: f32| (0.6..=1.67).contains(&(p / q));
                if !similar(fa.across, fc.across)
                    || !similar(fb.across, fc.across)
                    || !similar(fa.down, fc.down)
                    || !similar(fb.down, fc.down)
                {
                    continue;
                }
                let v1 = (fa.x - fc.x, fa.y - fc.y);
                let v2 = (fb.x - fc.x, fb.y - fc.y);
                let (l1, l2) = (v1.0.hypot(v1.1), v2.0.hypot(v2.1));
                if l1 < 8.0 * fc.across || l2 < 8.0 * fc.across || !similar(l1, l2) {
                    continue;
                }
                let cos = (v1.0 * v2.0 + v1.1 * v2.1) / (l1 * l2);
                if cos.abs() > 0.35 {
                    continue;
                }
                // With y down, the top-right is the one the bottom-left
                // lies clockwise of.
                let cross = v1.0 * v2.1 - v1.1 * v2.0;
                let (tr, bl) = if cross > 0.0 { (fa, fb) } else { (fb, fa) };
                // Square, alike, and seen on many rows.
                let unlike = |p: f32, q: f32| (p / q).ln().abs();
                let score = cos.abs()
                    + unlike(l1, l2)
                    + unlike(fa.down, fc.down)
                    + unlike(fb.down, fc.down)
                    + unlike(fa.across, fc.across)
                    + unlike(fb.across, fc.across)
                    - 0.1 * (fa.count.min(fb.count).min(fc.count) as f32).ln();
                found.push((score, [fc, tr, bl]));
            }
        }
    }
    found.sort_by(|p, q| p.0.total_cmp(&q.0));
    found.into_iter().map(|(_, t)| t).collect()
}

/// The quiet-zone quads (top-left, top-right, bottom-right, bottom-left,
/// in the timing layout's 4-module quiet zone) and the module sides the
/// code's finder patterns suggest, the likeliest first.
pub(crate) fn candidates(binary: &Binary) -> Vec<([(f32, f32); 4], usize)> {
    let finders = cluster(&hits(binary));
    let mut out = Vec::new();
    for [tl, tr, bl] in corners(&finders) {
        let module = (tl.across + tr.across + bl.across) / 3.0;
        let across = (tr.x - tl.x).hypot(tr.y - tl.y);
        let estimate = across / module + 7.0;
        let mut sides: Vec<usize> = (1..=40)
            .map(|v| 17 + 4 * v)
            .filter(|&n| (n as f32 - estimate).abs() <= 0.15 * estimate + 4.0)
            .collect();
        sides.sort_by(|&p, &q| {
            (p as f32 - estimate)
                .abs()
                .total_cmp(&(q as f32 - estimate).abs())
        });
        for n in sides {
            if let Some(quad) = quad(&tl, &tr, &bl, n) {
                out.push((quad, n));
            }
        }
    }
    out
}

/// The quiet zone's corners for side `n`, from the three finders' centres
/// and a fourth that completes their parallelogram, its sides scaled by
/// the finders' module ratios.
fn quad(tl: &Finder, tr: &Finder, bl: &Finder, n: usize) -> Option<[(f32, f32); 4]> {
    let s = n as f64 + 2.0 * QUIET as f64;
    let rows = (s + 1.0) / 2.0;
    // Finder centres, 3.5 modules in, in the layout's units: modules
    // across, text rows down.
    let (near, far) = (QUIET as f64 + 3.5, QUIET as f64 + n as f64 - 3.5);
    let src = [
        (near, near / 2.0),
        (far, near / 2.0),
        (far, far / 2.0),
        (near, far / 2.0),
    ];
    // The fourth centre: off axis, the far side is shorter or longer than
    // the near one by as much as the finders' modules are, so the
    // parallelogram's sides are scaled by those ratios.
    let (down, across) = (tr.down / tl.down, bl.across / tl.across);
    let from_tr = (tr.x + (bl.x - tl.x) * down, tr.y + (bl.y - tl.y) * down);
    let from_bl = (bl.x + (tr.x - tl.x) * across, bl.y + (tr.y - tl.y) * across);
    let br = ((from_tr.0 + from_bl.0) / 2.0, (from_tr.1 + from_bl.1) / 2.0);
    let dst = [(tl.x, tl.y), (tr.x, tr.y), br, (bl.x, bl.y)].map(|(x, y)| (x as f64, y as f64));
    let h = Homography::fit(&src, &dst)?;
    let corners = [(0.0, 0.0), (s, 0.0), (s, rows), (0.0, rows)];
    Some(corners.map(|(u, v)| h.map(u as f32, v as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seams_are_merged() {
        // 3 dark, a 1-pixel light seam, 3 dark, 4 light.
        let line = [1, 1, 1, 0, 1, 1, 1, 0, 0, 0, 0].map(|v| v == 1);
        let raw = runs(line.iter().copied(), 0);
        assert_eq!(raw.len(), 4);
        let merged = runs(line.iter().copied(), 1);
        assert_eq!(merged.iter().map(|r| r.len).collect::<Vec<_>>(), [7, 4]);
    }

    #[test]
    fn the_finder_ratio() {
        assert_eq!(finder_ratio([4, 4, 12, 4, 4], 0.5), Some(4.0));
        assert!(finder_ratio([4, 4, 4, 4, 4], 0.5).is_none());
        assert!(finder_ratio([3, 5, 12, 4, 4], 0.5).is_some());
    }
}
