//! A phone camera pointed at a screen, simulated for the tests: mostly
//! geometry. A capture of a terminal window is placed on a plane, turned
//! and skewed in front of a pinhole camera, and resampled into the
//! camera's frame, with just enough else to stay honest: the resampling's
//! own blur (each camera pixel integrates `supersample²` points of the
//! screen), a slight Gaussian blur, light sensor noise and one fixed JPEG
//! quality.
//!
//! Deterministic: the only randomness is the noise, from a fixed-seed
//! PRNG, so a capture, a camera and a seed give the same frame on every
//! run.
//!
//! The geometry, in the order it is applied to a point of the capture
//! (capture pixels, about the code's centre):
//!
//! 1. **Skew:** `x += tan(skew_x) · y`, `y += tan(skew_y) · x`, as a
//!    window or a screen sheared in its own plane.
//! 2. **Pose:** the plane turned by `yaw` (about the vertical), `pitch`
//!    (about the horizontal) and `roll` (about the view axis), degrees,
//!    signs as given, then placed at the distance that makes the code
//!    `coverage` of the frame's width when seen head-on.
//! 3. **Projection:** a pinhole camera of focal length 0.8 × the frame's
//!    width (a phone's main camera, about 64° across), the code's centre
//!    at `off_centre` (fractions of the frame) from the frame's centre.
//! 4. **Keystone:** a projective term in the image, `x' = x / (1 +
//!    keystone · y)` and the same for `y` (with `y` from −1 at the top to
//!    1 at the bottom), as a lens shift or a crop of a tilted view.

#![allow(dead_code)]

use image::{ImageEncoder, codecs::jpeg::JpegEncoder};

/// A small, fixed-seed PRNG (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Standard normal (Box-Muller).
    pub fn normal(&mut self) -> f32 {
        let u1 = self.unit().max(1e-7);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
    }
}

/// Where the camera is and what it does. [`Camera::default`] looks
/// head-on at the code, 35 % of a 1280 × 720 frame wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The camera frame, in pixels.
    pub frame: (usize, usize),
    /// Turned about the vertical axis, degrees.
    pub yaw: f32,
    /// Tipped about the horizontal axis, degrees.
    pub pitch: f32,
    /// Rolled about the view axis, degrees.
    pub roll: f32,
    /// Shear along x, degrees.
    pub skew_x: f32,
    /// Shear along y, degrees.
    pub skew_y: f32,
    /// The image-space projective term (see the module's notes).
    pub keystone: f32,
    /// The code's width as a fraction of the frame's width, head-on.
    pub coverage: f32,
    /// The code's centre off the frame's centre, fractions of the frame.
    pub off_centre: (f32, f32),
    /// Points integrated per camera pixel along each axis.
    pub supersample: usize,
    /// A Gaussian blur's sigma after the resampling, camera pixels.
    pub blur: f32,
    /// Sensor noise's standard deviation, in grey levels (0 to 255).
    pub noise: f32,
    /// JPEG quality, 1 to 100; 0 for none.
    pub jpeg: u8,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            frame: (1280, 720),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            skew_x: 0.0,
            skew_y: 0.0,
            keystone: 0.0,
            coverage: 0.35,
            off_centre: (0.0, 0.0),
            supersample: 3,
            blur: 0.5,
            noise: 2.0,
            jpeg: 85,
        }
    }
}

/// A capture to photograph: grey levels and where its code lies.
pub struct Screen<'a> {
    pub width: usize,
    pub height: usize,
    pub grey: &'a [u8],
    /// The code's corners in capture pixels (top-left, top-right,
    /// bottom-right, bottom-left), from reading the clean capture.
    pub code: [(f32, f32); 4],
}

impl Screen<'_> {
    /// The window's edge colour: the median of its border pixels.
    fn edge(&self) -> u8 {
        let (w, h) = (self.width, self.height);
        let mut v: Vec<u8> = (0..w)
            .flat_map(|x| [self.grey[x], self.grey[(h - 1) * w + x]])
            .chain((0..h).flat_map(|y| [self.grey[y * w], self.grey[y * w + w - 1]]))
            .collect();
        v.sort_unstable();
        v[v.len() / 2]
    }
}

/// A 3 × 3 matrix, row-major.
type M3 = [[f64; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

fn inverse(m: &M3) -> M3 {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    let s = 1.0 / det;
    [
        [
            (e * i - f * h) * s,
            (c * h - b * i) * s,
            (b * f - c * e) * s,
        ],
        [
            (f * g - d * i) * s,
            (a * i - c * g) * s,
            (c * d - a * f) * s,
        ],
        [
            (d * h - e * g) * s,
            (b * g - a * h) * s,
            (a * e - b * d) * s,
        ],
    ]
}

fn rot_x(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn rot_y(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn rot_z(deg: f64) -> M3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn apply(m: &M3, x: f64, y: f64) -> (f64, f64) {
    let z = m[2][0] * x + m[2][1] * y + m[2][2];
    (
        (m[0][0] * x + m[0][1] * y + m[0][2]) / z,
        (m[1][0] * x + m[1][1] * y + m[1][2]) / z,
    )
}

/// What the camera shows: the frame's grey levels, row by row, and the
/// code's corners in it.
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub grey: Vec<u8>,
    pub code: [(f32, f32); 4],
}

/// The homography from capture pixels to camera pixels.
fn homography(screen: &Screen<'_>, camera: &Camera) -> M3 {
    let (wf, hf) = (camera.frame.0 as f64, camera.frame.1 as f64);
    let c = &screen.code;
    let centre = (
        c.iter().map(|p| p.0 as f64).sum::<f64>() / 4.0,
        c.iter().map(|p| p.1 as f64).sum::<f64>() / 4.0,
    );
    let code_w = (((c[1].0 - c[0].0).hypot(c[1].1 - c[0].1)
        + (c[2].0 - c[3].0).hypot(c[2].1 - c[3].1))
        / 2.0) as f64;
    let focal = 0.8 * wf;
    let distance = focal * code_w / (camera.coverage as f64 * wf);
    let to_centre: M3 = [
        [1.0, 0.0, -centre.0],
        [0.0, 1.0, -centre.1],
        [0.0, 0.0, 1.0],
    ];
    let skew: M3 = [
        [1.0, (camera.skew_x as f64).to_radians().tan(), 0.0],
        [(camera.skew_y as f64).to_radians().tan(), 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let r = mul(
        &rot_z(camera.roll as f64),
        &mul(&rot_x(camera.pitch as f64), &rot_y(camera.yaw as f64)),
    );
    // A plane point (X, Y, 0) to the camera's (x, y, z).
    let pose: M3 = [
        [r[0][0], r[0][1], 0.0],
        [r[1][0], r[1][1], 0.0],
        [r[2][0], r[2][1], distance],
    ];
    let (ox, oy) = camera.off_centre;
    let k: M3 = [
        [focal, 0.0, wf / 2.0 + ox as f64 * wf],
        [0.0, focal, hf / 2.0 + oy as f64 * hf],
        [0.0, 0.0, 1.0],
    ];
    // Keystone about the frame's centre, y normalised to ±1.
    let ks = camera.keystone as f64 / (hf / 2.0);
    let to_frame_centre: M3 = [
        [1.0, 0.0, -wf / 2.0],
        [0.0, 1.0, -hf / 2.0],
        [0.0, 0.0, 1.0],
    ];
    let from_frame_centre: M3 = [[1.0, 0.0, wf / 2.0], [0.0, 1.0, hf / 2.0], [0.0, 0.0, 1.0]];
    let keystone: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, ks, 1.0]];
    let keystone = mul(&from_frame_centre, &mul(&keystone, &to_frame_centre));
    mul(&keystone, &mul(&k, &mul(&pose, &mul(&skew, &to_centre))))
}

/// Photographs `screen` with `camera`; `seed` drives the noise.
pub fn photograph(screen: &Screen<'_>, camera: &Camera, seed: u64) -> Photo {
    let (w, h) = camera.frame;
    let forward = homography(screen, camera);
    let back = inverse(&forward);
    let code = screen.code.map(|(x, y)| {
        let (u, v) = apply(&forward, x as f64, y as f64);
        (u as f32, v as f32)
    });

    // Around the capture, the window's edge colour for a while (the rest
    // of the screen), then a dark bezel and a mid-grey desk beyond.
    let edge = screen.edge() as f32;
    let (sw, sh) = (screen.width as f64, screen.height as f64);
    let margin = 0.25 * sw.max(sh);
    let bezel = 0.05 * sw.max(sh);
    let screen_at = |x: f64, y: f64| -> f32 {
        if x >= 0.0 && y >= 0.0 && x < sw && y < sh {
            screen.grey[y as usize * screen.width + x as usize] as f32
        } else if x > -margin && y > -margin && x < sw + margin && y < sh + margin {
            edge
        } else if x > -margin - bezel
            && y > -margin - bezel
            && x < sw + margin + bezel
            && y < sh + margin + bezel
        {
            12.0
        } else {
            110.0
        }
    };

    let ss = camera.supersample.max(1);
    let mut frame = vec![0f32; w * h];
    for (y, row) in frame.chunks_mut(w).enumerate() {
        for (x, out) in row.iter_mut().enumerate() {
            let mut sum = 0f32;
            for j in 0..ss {
                for i in 0..ss {
                    let u = x as f64 + (i as f64 + 0.5) / ss as f64;
                    let v = y as f64 + (j as f64 + 0.5) / ss as f64;
                    let (px, py) = apply(&back, u, v);
                    sum += screen_at(px, py);
                }
            }
            *out = sum / (ss * ss) as f32;
        }
    }
    if camera.blur > 0.0 {
        frame = gaussian(&frame, w, h, camera.blur);
    }
    let mut rng = Rng::new(seed);
    let mut grey: Vec<u8> = frame
        .iter()
        .map(|&v| (v + camera.noise * rng.normal()).round().clamp(0.0, 255.0) as u8)
        .collect();
    if camera.jpeg > 0 {
        grey = jpeg_round_trip(&grey, w, h, camera.jpeg);
    }
    Photo {
        width: w,
        height: h,
        grey,
        code,
    }
}

/// A separable Gaussian blur, clamped at the edges.
fn gaussian(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let r = (3.0 * sigma).ceil() as isize;
    let kernel: Vec<f32> = (-r..=r)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / total).collect();
    let pass = |src: &[f32], horizontal: bool| {
        let mut out = vec![0f32; w * h];
        for y in 0..h as isize {
            for x in 0..w as isize {
                let mut sum = 0f32;
                for (k, &kv) in kernel.iter().enumerate() {
                    let d = k as isize - r;
                    let (xx, yy) = if horizontal {
                        ((x + d).clamp(0, w as isize - 1), y)
                    } else {
                        (x, (y + d).clamp(0, h as isize - 1))
                    };
                    sum += kv * src[yy as usize * w + xx as usize];
                }
                out[y as usize * w + x as usize] = sum;
            }
        }
        out
    };
    pass(&pass(src, true), false)
}

/// `grey` compressed as a JPEG at `quality` and decoded again.
fn jpeg_round_trip(grey: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .write_image(grey, w as u32, h as u32, image::ExtendedColorType::L8)
        .expect("JPEG encodes");
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .expect("JPEG decodes")
        .to_luma8()
        .into_raw()
}

/// The moderate views the regular test reads under, chosen from the
/// sweep's reliable range (`out/camera_sim/`): up to 10° of yaw or pitch,
/// 20° of roll, 15° of skew, the code 20 % to 35 % of the frame and a
/// little off centre.
pub fn moderate_views() -> Vec<(&'static str, Camera)> {
    let base = Camera::default();
    vec![
        ("yaw 10", Camera { yaw: 10.0, ..base }),
        (
            "pitch -10",
            Camera {
                pitch: -10.0,
                ..base
            },
        ),
        (
            "roll 20, off centre",
            Camera {
                roll: 20.0,
                off_centre: (0.1, 0.05),
                ..base
            },
        ),
        (
            "skew 15 along x, -10 along y",
            Camera {
                skew_x: 15.0,
                skew_y: -10.0,
                ..base
            },
        ),
        (
            "roll -10, code 20 %, 960 × 720",
            Camera {
                frame: (960, 720),
                roll: -10.0,
                coverage: 0.2,
                ..base
            },
        ),
    ]
}
