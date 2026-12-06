//! Homographies, lines and bilinear sampling.

use crate::luma::Luma;

/// A plane-to-plane projective map, as a 3 × 3 matrix in row order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Homography([f64; 9]);

impl Homography {
    /// The map taking each `src[i]` to `dst[i]`: exact for four points,
    /// least squares for more. `None` when the points are degenerate.
    ///
    /// The points are normalised first (centred, mean distance √2), so
    /// pixel and layout coordinates of very different sizes stay well
    /// conditioned.
    pub(crate) fn fit(src: &[(f64, f64)], dst: &[(f64, f64)]) -> Option<Self> {
        assert_eq!(src.len(), dst.len());
        if src.len() < 4 {
            return None;
        }
        let (ts, ns) = normalise(src)?;
        let (td, nd) = normalise(dst)?;
        // h33 = 1: two equations per point in the other eight unknowns,
        // solved through the normal equations.
        let mut ata = [[0.0f64; 8]; 8];
        let mut atb = [0.0f64; 8];
        for (&(u, v), &(x, y)) in ns.iter().zip(&nd) {
            let rows = [
                ([u, v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x], x),
                ([0.0, 0.0, 0.0, u, v, 1.0, -u * y, -v * y], y),
            ];
            for (a, b) in rows {
                for i in 0..8 {
                    atb[i] += a[i] * b;
                    for j in 0..8 {
                        ata[i][j] += a[i] * a[j];
                    }
                }
            }
        }
        let h = solve(ata, atb)?;
        let hn = [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0];
        // Undo the normalisation: H = Td⁻¹ · Hn · Ts.
        let full = mul(&mul(&inverse(&td)?, &hn), &ts);
        (full[8].abs() > 1e-12).then(|| Self(full.map(|v| v / full[8])))
    }

    /// The image of layout point `(u, v)`.
    pub(crate) fn map(&self, u: f32, v: f32) -> (f32, f32) {
        let h = &self.0;
        let (u, v) = (u as f64, v as f64);
        let w = h[6] * u + h[7] * v + h[8];
        (
            ((h[0] * u + h[1] * v + h[2]) / w) as f32,
            ((h[3] * u + h[4] * v + h[5]) / w) as f32,
        )
    }
}

/// A similarity, row order, and the points it gives.
type Normalised = ([f64; 9], Vec<(f64, f64)>);

/// The similarity that centres `p` and scales it to a mean distance of √2,
/// and the points it gives.
fn normalise(p: &[(f64, f64)]) -> Option<Normalised> {
    let n = p.len() as f64;
    let (mx, my) = p
        .iter()
        .fold((0.0, 0.0), |(a, b), q| (a + q.0 / n, b + q.1 / n));
    let d = p
        .iter()
        .map(|q| ((q.0 - mx).powi(2) + (q.1 - my).powi(2)).sqrt())
        .sum::<f64>()
        / n;
    if d < 1e-12 {
        return None;
    }
    let s = std::f64::consts::SQRT_2 / d;
    let t = [s, 0.0, -s * mx, 0.0, s, -s * my, 0.0, 0.0, 1.0];
    Some((
        t,
        p.iter().map(|q| ((q.0 - mx) * s, (q.1 - my) * s)).collect(),
    ))
}

fn mul(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut c = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            c[i * 3 + j] = (0..3).map(|k| a[i * 3 + k] * b[k * 3 + j]).sum();
        }
    }
    c
}

fn inverse(m: &[f64; 9]) -> Option<[f64; 9]> {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-15 {
        return None;
    }
    let adj = [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ];
    Some(adj.map(|v| v / det))
}

/// Solves `a · x = b` by Gaussian elimination with partial pivoting.
fn solve(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> Option<[f64; 8]> {
    for c in 0..8 {
        let p = (c..8).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        let pivot = a[c];
        for r in c + 1..8 {
            let f = a[r][c] / pivot[c];
            for (v, &q) in a[r][c..].iter_mut().zip(&pivot[c..]) {
                *v -= f * q;
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = [0.0; 8];
    for c in (0..8).rev() {
        let s: f64 = (c + 1..8).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}

/// The frame's grey level at `(x, y)` in pixels (pixel centres at
/// `i + 0.5`), bilinear; black outside the frame.
pub(crate) fn sample(frame: &Luma<'_>, x: f32, y: f32) -> f32 {
    let (x, y) = (x - 0.5, y - 0.5);
    if !(x >= 0.0 && y >= 0.0) {
        return 0.0;
    }
    let (xi, yi) = (x as usize, y as usize);
    if xi + 1 >= frame.width() || yi + 1 >= frame.height() {
        return 0.0;
    }
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (r0, r1) = (frame.row(yi), frame.row(yi + 1));
    let top = r0[xi] as f32 * (1.0 - fx) + r0[xi + 1] as f32 * fx;
    let bottom = r1[xi] as f32 * (1.0 - fx) + r1[xi + 1] as f32 * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Otsu's threshold over `values`: the level that best splits them in two.
pub(crate) fn otsu(values: impl Iterator<Item = u8>) -> u8 {
    let mut hist = [0u64; 256];
    let mut n = 0u64;
    for v in values {
        hist[v as usize] += 1;
        n += 1;
    }
    let total: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &c)| i as f64 * c as f64)
        .sum();
    let (mut sum_b, mut w_b, mut best, mut threshold) = (0.0, 0u64, 0.0, 128u8);
    for (t, &count) in hist.iter().enumerate() {
        w_b += count;
        if w_b == 0 || w_b == n {
            continue;
        }
        sum_b += t as f64 * count as f64;
        let w_f = (n - w_b) as f64;
        let (m_b, m_f) = (sum_b / w_b as f64, (total - sum_b) / w_f);
        let between = w_b as f64 * w_f * (m_b - m_f).powi(2);
        if between > best {
            best = between;
            threshold = t as u8;
        }
    }
    threshold
}

/// A frame thresholded once: dark where at or below its Otsu threshold.
pub(crate) struct Binary {
    pub w: usize,
    pub h: usize,
    pub dark: Vec<bool>,
}

impl Binary {
    pub(crate) fn of(frame: &Luma<'_>) -> Self {
        let (w, h) = (frame.width(), frame.height());
        let t = otsu((0..h).flat_map(|y| frame.row(y)[..w].iter().copied()));
        let dark = (0..h)
            .flat_map(|y| frame.row(y)[..w].iter().map(move |&v| v <= t))
            .collect();
        Self { w, h, dark }
    }

    /// Rows become columns: pixel `(x, y)` is this one's `(y, x)`.
    pub(crate) fn transposed(&self) -> Self {
        let (w, h) = (self.h, self.w);
        let dark = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| self.dark[x * self.w + y])
            .collect();
        Self { w, h, dark }
    }

    pub(crate) fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.w + x]
    }
}

/// A least-squares line `y = a + b·x` through `p`.
pub(crate) fn fit_line(p: &[(f32, f32)]) -> (f32, f32) {
    let n = p.len() as f32;
    let (mx, my) = p
        .iter()
        .fold((0.0, 0.0), |(a, b), q| (a + q.0 / n, b + q.1 / n));
    let (num, den) = p.iter().fold((0.0, 0.0), |(a, b), q| {
        (a + (q.0 - mx) * (q.1 - my), b + (q.0 - mx).powi(2))
    });
    let slope = num / den.max(1e-6);
    (my - slope * mx, slope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_homography_maps_its_points() {
        let src = [(0.0, 0.0), (61.0, 0.0), (61.0, 31.0), (0.0, 31.0)];
        let dst = [(120.0, 80.0), (700.0, 95.0), (690.0, 640.0), (110.0, 620.0)];
        let h = Homography::fit(&src, &dst).unwrap();
        for (s, d) in src.iter().zip(&dst) {
            let (x, y) = h.map(s.0 as f32, s.1 as f32);
            assert!((x - d.0 as f32).abs() < 1e-3 && (y - d.1 as f32).abs() < 1e-3);
        }
        // More points on the same map: least squares finds it again.
        let mid = h.map(30.5, 15.5);
        let src5 = [src[0], src[1], src[2], src[3], (30.5, 15.5)];
        let dst5 = [dst[0], dst[1], dst[2], dst[3], (mid.0 as f64, mid.1 as f64)];
        let h5 = Homography::fit(&src5, &dst5).unwrap();
        let (a, b) = (h.map(10.0, 20.0), h5.map(10.0, 20.0));
        assert!((a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2);
        // Three points in a line determine nothing.
        let line = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
        assert_eq!(Homography::fit(&line, &dst), None);
    }

    #[test]
    fn bilinear_samples_between_pixels() {
        let data = [0u8, 100, 200, 100];
        let frame = Luma::new(2, 2, 2, &data).unwrap();
        assert_eq!(sample(&frame, 0.5, 0.5), 0.0);
        assert_eq!(sample(&frame, 1.0, 0.5), 50.0);
        assert_eq!(sample(&frame, 1.0, 1.0), 100.0);
        assert_eq!(sample(&frame, -1.0, 0.5), 0.0);
        assert_eq!(sample(&frame, 1.6, 0.5), 0.0);
    }

    #[test]
    fn otsu_splits_two_levels() {
        let t = otsu([10u8, 12, 11, 200, 210, 205].into_iter());
        assert!((12..200).contains(&t), "{t}");
    }
}
