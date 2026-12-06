//! Finding the code: the largest roughly square bright area of the frame
//! (a code's white quiet zone, or its calibration border), and its four
//! corners where its fitted edges meet.

use super::geometry::{fit_line, otsu};
use crate::luma::Luma;

/// The fewest pixels an area may have to be a code.
const MIN_AREA: usize = 400;
/// The most of its quad a code's bright area fills. About half a code's
/// modules are dark, so with its quiet zone or border a code's bright area
/// fills about 0.6 of it; a window of sparse text fills over 0.9.
const MAX_BRIGHT: f32 = 0.8;
/// An edge point this close to its fitted line, in pixels, is on it.
const EDGE_TOLERANCE_PX: f32 = 1.0;
/// The share of an edge's points that must lie on the line fitted to the
/// edge as it is, for that line to be used rather than the envelope's.
const RAW_INLIERS: f32 = 0.6;
/// The widest and narrowest bounding box, width over height.
const ASPECT: std::ops::Range<f32> = 0.6..1.7;

/// A run of bright pixels in one row: `x0..x1` on row `y`.
#[derive(Clone, Copy)]
struct Run {
    y: usize,
    x0: usize,
    x1: usize,
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The corners of the largest roughly square bright area: top-left,
/// top-right, bottom-right and bottom-left as the frame shows them.
pub(crate) fn locate(frame: &Luma<'_>) -> Option<[(f32, f32); 4]> {
    locate_area(frame)
        .filter(|&(_, fraction)| fraction <= MAX_BRIGHT)
        .map(|(quad, _)| quad)
}

/// The quad of the largest roughly square bright area, and the fraction
/// of it that area fills.
fn locate_area(frame: &Luma<'_>) -> Option<([(f32, f32); 4], f32)> {
    let (w, h) = (frame.width(), frame.height());
    let threshold = otsu((0..h).flat_map(|y| frame.row(y).iter().copied()));
    // Bright runs, row by row, joined with the overlapping runs of the row
    // above (4-connectivity).
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut previous = 0..0;
    for y in 0..h {
        let row = frame.row(y);
        let start = runs.len();
        let mut x = 0;
        while x < w {
            while x < w && row[x] <= threshold {
                x += 1;
            }
            let x0 = x;
            while x < w && row[x] > threshold {
                x += 1;
            }
            if x0 < x {
                runs.push(Run { y, x0, x1: x });
                parent.push(runs.len() - 1);
            }
        }
        let current = start..runs.len();
        let mut p = previous.start;
        for c in current.clone() {
            while p < previous.end && runs[p].x1 <= runs[c].x0 {
                p += 1;
            }
            let mut q = p;
            while q < previous.end && runs[q].x0 < runs[c].x1 {
                let (a, b) = (root(&mut parent, q), root(&mut parent, c));
                if a != b {
                    parent[a.max(b)] = a.min(b);
                }
                q += 1;
            }
        }
        previous = current;
    }
    // Area and bounding box of each component.
    let n = runs.len();
    let mut area = vec![0usize; n];
    let mut bbox = vec![(usize::MAX, usize::MAX, 0usize, 0usize); n];
    for (i, &run) in runs.iter().enumerate() {
        let r = root(&mut parent, i);
        area[r] += run.x1 - run.x0;
        let b = &mut bbox[r];
        *b = (
            b.0.min(run.x0),
            b.1.min(run.y),
            b.2.max(run.x1),
            b.3.max(run.y + 1),
        );
    }
    let best = (0..n)
        .filter(|&r| parent[r] == r && area[r] >= MIN_AREA)
        .filter(|&r| {
            let (x0, y0, x1, y1) = bbox[r];
            ASPECT.contains(&((x1 - x0) as f32 / (y1 - y0) as f32))
        })
        .max_by_key(|&r| area[r])?;
    let members: Vec<Run> = (0..n)
        .filter(|&i| root(&mut parent, i) == best)
        .map(|i| runs[i])
        .collect();
    let quad = corners(&members)?;
    let fraction = bright_fraction(area[best], &quad);
    Some((quad, fraction))
}

/// The fraction of the quad `area` bright pixels fill.
pub(crate) fn bright_fraction(area: usize, quad: &[(f32, f32); 4]) -> f32 {
    let twice: f32 = (0..4)
        .map(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    area as f32 / (twice.abs() / 2.0).max(1.0)
}

/// Trimmed least squares: drop the worst fifth, three times, so
/// protrusions such as touching text do not pull the line.
fn trimmed_fit(mut points: Vec<(f32, f32)>) -> (f32, f32) {
    let mut line = fit_line(&points);
    for _ in 0..3 {
        let resid = |p: &(f32, f32)| (p.1 - line.0 - line.1 * p.0).abs();
        points.sort_by(|p, q| resid(p).total_cmp(&resid(q)));
        points.truncate(points.len() * 8 / 10);
        line = fit_line(&points);
    }
    line
}

/// The area's corners: its extreme pixels toward each corner, then the
/// meeting points of its four fitted edges.
fn corners(members: &[Run]) -> Option<[(f32, f32); 4]> {
    // Extreme pixel centres: the ends of each run are the candidates.
    let pick = |f: fn(f32, f32) -> f32| {
        members
            .iter()
            .flat_map(|r| [(r.x0, r.y), (r.x1 - 1, r.y)])
            .map(|(x, y)| (x as f32 + 0.5, y as f32 + 0.5))
            .max_by(|a, b| f(a.0, a.1).total_cmp(&f(b.0, b.1)))
    };
    let tl = pick(|x, y| -x - y)?;
    let tr = pick(|x, y| x - y)?;
    let br = pick(|x, y| x + y)?;
    let bl = pick(|x, y| y - x)?;

    // The outermost pixel edge per column (top, bottom) and row (left,
    // right), within the box the corners span: text touching an edge and
    // hanging past the code's corners is left out.
    let ix = |p: (f32, f32)| (p.0 as usize, p.1 as usize);
    let (bx0, by0) = (ix(tl).0.min(ix(bl).0), ix(tl).1.min(ix(tr).1));
    let (bx1, by1) = (ix(tr).0.max(ix(br).0) + 1, ix(bl).1.max(ix(br).1) + 1);
    let (bw, bh) = (bx1 - bx0, by1 - by0);
    let mut top = vec![f32::MAX; bw];
    let mut bottom = vec![f32::MIN; bw];
    let mut left = vec![f32::MAX; bh];
    let mut right = vec![f32::MIN; bh];
    for r in members {
        let (x0, x1) = (r.x0.max(bx0), r.x1.min(bx1));
        if r.y < by0 || r.y >= by1 || x0 >= x1 {
            continue;
        }
        let (y, ry) = (r.y as f32, r.y - by0);
        left[ry] = left[ry].min(x0 as f32);
        right[ry] = right[ry].max(x1 as f32);
        for x in x0..x1 {
            top[x - bx0] = top[x - bx0].min(y);
            bottom[x - bx0] = bottom[x - bx0].max(y + 1.0);
        }
    }
    let win = (bw.max(bh) / 40).max(1);
    // Each edge over the scan lines between its two corners (the middle
    // 80 %), as `across = a + b · along`.
    let edge = |v: &[f32], from: f32, to: f32, origin: usize, outer_min: bool| {
        let (a, b) = (from.min(to) as usize, from.max(to) as usize);
        let (a, b) = (
            a.saturating_sub(origin),
            b.saturating_sub(origin).min(v.len()),
        );
        let span = b.saturating_sub(a);
        let (a, b) = (a + span / 10, b - span / 10);
        let points = |value: &dyn Fn(usize) -> f32| -> Vec<(f32, f32)> {
            (a..b)
                .map(|i| ((origin + i) as f32 + 0.5, value(i)))
                .filter(|p| p.1.abs() < 1e6)
                .collect()
        };
        // The edge as it is: a quiet zone's edge is straight, and text
        // touching it shows as sparse spikes outward that trimming drops.
        let raw = points(&|i| v[i]);
        if raw.len() < 8 {
            return None;
        }
        let line = trimmed_fit(raw.clone());
        let near = raw
            .iter()
            .filter(|p| (p.1 - line.0 - line.1 * p.0).abs() <= EDGE_TOLERANCE_PX)
            .count();
        if near as f32 >= RAW_INLIERS * raw.len() as f32 {
            return Some(line);
        }
        // Too dented for that, as a border's ticks dent it: a running
        // extreme, the outer envelope, bridges the dents.
        let env = |i: usize| {
            let s = &v[i.saturating_sub(win)..(i + win + 1).min(v.len())];
            if outer_min {
                s.iter().copied().fold(f32::MAX, f32::min)
            } else {
                s.iter().copied().fold(f32::MIN, f32::max)
            }
        };
        let line = trimmed_fit(points(&env));
        // The running extreme of a sloping straight edge lies `win × |slope|`
        // outside it: take that back, so a turned code's edges stay put.
        let bias = win as f32 * line.1.abs();
        Some((
            if outer_min {
                line.0 + bias
            } else {
                line.0 - bias
            },
            line.1,
        ))
    };
    let t = edge(&top, tl.0, tr.0, bx0, true)?;
    let b = edge(&bottom, bl.0, br.0, bx0, false)?;
    let l = edge(&left, tl.1, bl.1, by0, true)?;
    let r = edge(&right, tr.1, br.1, by0, false)?;
    // Horizontal edge y = a + b·x meets vertical edge x = c + d·y.
    let meet = |(a, bb): (f32, f32), (c, d): (f32, f32)| {
        let y = (a + bb * c) / (1.0 - bb * d);
        (c + d * y, y)
    };
    let quad = [meet(t, l), meet(t, r), meet(b, r), meet(b, l)];
    quad.iter()
        .all(|p| p.0.is_finite() && p.1.is_finite())
        .then_some(quad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_white_square_on_black() {
        let (w, h) = (120, 100);
        let mut data = vec![20u8; w * h];
        for y in 20..80 {
            for x in 30..95 {
                data[y * w + x] = 230;
            }
        }
        // Two marks touching its bottom edge, and a small bright speck.
        for x in [40, 41, 70, 71] {
            data[80 * w + x] = 230;
            data[81 * w + x] = 230;
        }
        data[5 * w + 5] = 255;
        let frame = Luma::new(w, h, w, &data).unwrap();
        let (c, fraction) = locate_area(&frame).unwrap();
        // All bright: no code, whose modules are about half dark.
        assert!(fraction > MAX_BRIGHT, "{fraction}");
        assert_eq!(locate(&frame), None);
        let want = [(30.0, 20.0), (95.0, 20.0), (95.0, 80.0), (30.0, 80.0)];
        for (got, want) in c.iter().zip(want) {
            assert!(
                (got.0 - want.0).abs() < 0.6 && (got.1 - want.1).abs() < 0.6,
                "{c:?}"
            );
        }
    }

    #[test]
    fn nothing_in_a_flat_frame() {
        let data = vec![128u8; 64 * 48];
        assert_eq!(locate(&Luma::new(64, 48, 64, &data).unwrap()), None);
    }
}
