//! The straightener (plan 20261205_01, decision 5): reads a QR code drawn
//! with half blocks in a terminal and photographed off a screen, where the
//! two halves of each text row come out at uneven heights and the finder
//! patterns are deformed.
//!
//! 1. **Locate** the code's bright area (its white quiet zone) and its
//!    corners ([`locate`]).
//! 2. **The grid**, for each of the four quarter turns the code may lie at
//!    and each version that fits: from the calibration border
//!    ([`border`], decision 6) when there is one, else from QR's own
//!    timing patterns ([`timing`]).
//! 3. **Refit** the homography from the measured dashes and ticks, and
//!    read them again through it.
//! 4. **Sample** each module at the centre of its band, threshold, and hand
//!    the bits to rqrr's decoder, without its finder detection.

mod border;
mod finder;
mod geometry;
mod locate;
#[cfg(test)]
mod sweep;
mod ticks;
mod timing;

use crate::luma::Luma;

/// A code the straightener read.
#[derive(Clone, PartialEq)]
pub(crate) struct Straightened {
    pub bytes: Vec<u8>,
    /// QR version 1..=40.
    pub version: u8,
    /// Modules per side.
    pub modules: u32,
    /// Top-left, top-right, bottom-right and bottom-left of the code's
    /// modules, in frame pixels.
    pub corners: [(f32, f32); 4],
    /// Where the grid came from.
    pub grid: Grid,
}

/// The source of a straightened code's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grid {
    /// The calibration border.
    Border,
    /// QR's timing patterns.
    Timing,
}

/// `quad` turned by `turn` quarter turns: the corner the code's top-left
/// lies at comes first.
fn turned(quad: &[(f32, f32); 4], turn: usize) -> [(f32, f32); 4] {
    [0, 1, 2, 3].map(|i| quad[(i + turn) % 4])
}

/// Decodes sampled modules, accepting only a code whose version is the one
/// its size says.
fn decode(grey: &[u8], n: usize, per_band: bool) -> Option<(Vec<u8>, u8)> {
    let bits = timing::binarise(grey, n, per_band);
    let grid = rqrr::SimpleGrid::from_func(n, |x, y| bits[y * n + x]);
    let mut bytes = Vec::new();
    let meta = rqrr::Grid::new(grid).decode_to(&mut bytes).ok()?;
    (meta.version.0 == (n - 17) / 4).then_some((bytes, meta.version.0 as u8))
}

/// Reads a terminal-drawn code, finding it by its own structure first:
///
/// 1. a calibration border found by its tick rows, its grid from the
///    ticks and rulers;
/// 2. a code found by its finder patterns, its grid from a border around
///    it when there is one, else from QR's timing patterns;
/// 3. the largest bright, roughly square area, read from a border and
///    then from the timing patterns, at each quarter turn and version;
/// 4. as a last resort, the likeliest code of step 2 again, from its
///    timing patterns with the far corner searched for
///    ([`read_timing_far_corner`]), which a view off axis needs: up to 40
///    more reads of the grid.
pub(crate) fn straighten(frame: &Luma<'_>) -> Option<Straightened> {
    let binary = geometry::Binary::of(frame);
    // The bright area, located once, when first needed.
    let located = std::cell::OnceCell::new();
    let bright = || *located.get_or_init(|| locate::locate(frame));
    let from_ticks = || {
        ticks::candidates(&binary)
            .into_iter()
            .find_map(|(quad, n)| {
                (0..4).find_map(|turn| read_border(frame, &turned(&quad, turn), n))
            })
    };
    // A code found by its finder patterns is read from a border around
    // it when there is one, else from its timing patterns.
    let from_finders = || {
        finder::candidates(&binary)
            .into_iter()
            .find_map(|(quad, n)| {
                // A border placed from `q`, or from the bright area's
                // corners where they lie close to it.
                let border = |q: [(f32, f32); 4]| {
                    read_border(frame, &q, n)
                        .or_else(|| read_border(frame, &edge_of(bright(), &q, n)?, n))
                };
                match read_timing_at(frame, &quad, n) {
                    // Read: the code's corners place a border, if any, well.
                    Some(read) => border_around_code(&read.corners, n)
                        .and_then(border)
                        .or(Some(read)),
                    // Not read: a border placed from the finder patterns.
                    None => border_around_finders(frame, &quad, n).and_then(border),
                }
            })
    };
    // Last, the likeliest of the finder patterns' codes again, with the
    // far corner moved.
    let far_corner = || {
        let (quad, n) = finder::candidates(&binary).into_iter().next()?;
        read_timing_far_corner(frame, &quad, n)
    };
    from_ticks()
        .or_else(from_finders)
        .or_else(|| from_bright_area(frame, bright()))
        .or_else(far_corner)
}

/// Where a calibration border would lie around a code whose timing-layout
/// quad (quiet zone of 4 modules) is `quad`: one module in from each side
/// (two of quiet zone and a ruler cell), and the same text rows (a row of
/// quiet zone and a tick row above, the same below).
///
/// The finder patterns place the quad only roughly, so it is first refined
/// from the timing patterns where they measure.
fn border_around_finders(
    frame: &Luma<'_>,
    quad: &[(f32, f32); 4],
    n: usize,
) -> Option<[(f32, f32); 4]> {
    let coarse = timing::coarse(quad, n)?;
    let h = timing::measure(frame, &coarse, n)
        .and_then(|t| timing::refit(quad, &coarse, &t))
        .unwrap_or(coarse);
    border_in(&h, n)
}

/// The border's quad around a code read with these corners (top-left,
/// top-right, bottom-right, bottom-left of its modules).
fn border_around_code(corners: &[(f32, f32); 4], n: usize) -> Option<[(f32, f32); 4]> {
    let (near, far) = (4.0, 4.0 + n as f64);
    let src = [
        (near, near / 2.0),
        (far, near / 2.0),
        (far, far / 2.0),
        (near, far / 2.0),
    ];
    let dst = corners.map(|(x, y)| (x as f64, y as f64));
    border_in(&geometry::Homography::fit(&src, &dst)?, n)
}

/// The bright area's corners, when they lie within two modules of where
/// the code puts its border (`q`), turned to match: the border's own
/// edge, which places it more closely than a code read off axis does.
fn edge_of(
    bright: Option<[(f32, f32); 4]>,
    q: &[(f32, f32); 4],
    n: usize,
) -> Option<[(f32, f32); 4]> {
    let bright = bright?;
    let module = (q[1].0 - q[0].0).hypot(q[1].1 - q[0].1) / (n + 6) as f32;
    (0..4).map(|t| turned(&bright, t)).find(|b| {
        b.iter()
            .zip(q)
            .all(|(p, r)| (p.0 - r.0).hypot(p.1 - r.1) <= 2.0 * module)
    })
}

/// The border's quad through `h`, a timing-layout homography for side `n`.
fn border_in(h: &geometry::Homography, n: usize) -> Option<[(f32, f32); 4]> {
    let (cols, rows) = ((n + 8) as f32, (n + 9) as f32 / 2.0);
    Some(
        [
            (1.0, 0.0),
            (cols - 1.0, 0.0),
            (cols - 1.0, rows),
            (1.0, rows),
        ]
        .map(|(u, v)| h.map(u, v)),
    )
}

/// The last resort: the largest bright area, read from a border at any
/// quarter turn and version, and failing that from its timing patterns.
fn from_bright_area(frame: &Luma<'_>, quad: Option<[(f32, f32); 4]>) -> Option<Straightened> {
    let quad = quad?;
    let turns = || (0..4).map(|turn| turned(&quad, turn));
    turns()
        .find_map(|q| border::candidates(&q).find_map(|n| read_border(frame, &q, n)))
        .or_else(|| {
            turns().find_map(|q| timing::candidates(&q).find_map(|n| read_timing_at(frame, &q, n)))
        })
}

/// Decodes the first of `grids` (homography and the modules sampled
/// through it) that reads, trying one threshold and then one per band.
fn first_decoded(
    grids: impl Iterator<Item = (geometry::Homography, Vec<u8>)>,
    n: usize,
    grid: Grid,
    corners: impl Fn(&geometry::Homography) -> [(f32, f32); 4],
) -> Option<Straightened> {
    for (h, grey) in grids {
        for per_band in [false, true] {
            if let Some((bytes, version)) = decode(&grey, n, per_band) {
                return Some(Straightened {
                    bytes,
                    version,
                    modules: n as u32,
                    corners: corners(&h),
                    grid,
                });
            }
        }
    }
    None
}

/// Reads the code as side `n` inside a border on `q`: the border must pass
/// the checks, and the modules must then decode as that version.
fn read_border(frame: &Luma<'_>, q: &[(f32, f32); 4], n: usize) -> Option<Straightened> {
    let h = border::coarse(q, n)?;
    let b = border::measure(frame, &h, n)?;
    // The refitted grid first, then the coarse one it came from.
    let refitted =
        border::refit(q, &h, &b).and_then(|h2| border::measure(frame, &h2, n).map(|b2| (h2, b2)));
    let grids = refitted.into_iter().chain([(h, b)]).map(|(h, b)| {
        let grey = border::sample_modules(frame, &h, &b);
        (h, grey)
    });
    first_decoded(grids, n, Grid::Border, |h| border::code_corners(h, n))
}

/// Every way the straightener reads the code as side `n` on `q` from its
/// timing patterns: as it is, then with the far corner searched for.
#[cfg(test)]
fn read_timing(frame: &Luma<'_>, q: &[(f32, f32); 4], n: usize) -> Option<Straightened> {
    read_timing_at(frame, q, n).or_else(|| read_timing_far_corner(frame, q, n))
}

/// Reads the code as side `n` on `q`: the timing patterns must pass the
/// checks, and the modules must then decode as that version.
fn read_timing_at(frame: &Luma<'_>, q: &[(f32, f32); 4], n: usize) -> Option<Straightened> {
    let h = timing::coarse(q, n)?;
    let t = timing::measure(frame, &h, n)?;
    read_timing_with(frame, q, n, h, t)
}

/// Reads the code as side `n` with `q`'s bottom-right corner moved, when
/// the timing patterns measure on `q` itself.
///
/// The timing patterns run along the code's top and left only, so they
/// do not pin its bottom-right corner, which a view off axis moves away
/// from where the other three put it. The corner is moved by up to
/// [`FAR_CORNER_SEARCH`] modules each way, nearest first (half-module
/// steps within a module, whole modules beyond: 40 places), and the code
/// read again at each.
fn read_timing_far_corner(frame: &Luma<'_>, q: &[(f32, f32); 4], n: usize) -> Option<Straightened> {
    let h = timing::coarse(q, n)?;
    timing::measure(frame, &h, n)?;
    {
        let module = (q[1].0 - q[0].0).hypot(q[1].1 - q[0].1) / (n as f32 + 8.0);
        // Half-module steps within a module, whole modules beyond.
        let steps = (2.0 * FAR_CORNER_SEARCH) as i32;
        let mut offsets: Vec<(i32, i32)> = (-steps..=steps)
            .flat_map(|dy| (-steps..=steps).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| {
                (dx, dy) != (0, 0)
                    && ((dx.abs() <= 2 && dy.abs() <= 2) || (dx % 2 == 0 && dy % 2 == 0))
            })
            .collect();
        offsets.sort_by_key(|&(dx, dy)| dx * dx + dy * dy);
        offsets.into_iter().find_map(|(dx, dy)| {
            let mut q2 = *q;
            q2[2].0 += dx as f32 * 0.5 * module;
            q2[2].1 += dy as f32 * 0.5 * module;
            let h = timing::coarse(&q2, n)?;
            let t = timing::measure(frame, &h, n)?;
            read_timing_with(frame, &q2, n, h, t)
        })
    }
}

/// How far, in modules, [`read_timing_far_corner`] moves the bottom-right
/// corner.
const FAR_CORNER_SEARCH: f32 = 2.0;

fn read_timing_with(
    frame: &Luma<'_>,
    q: &[(f32, f32); 4],
    n: usize,
    h: geometry::Homography,
    t: timing::Timing,
) -> Option<Straightened> {
    // The refitted grid first, then the coarse one it came from.
    let refitted =
        timing::refit(q, &h, &t).and_then(|h2| timing::measure(frame, &h2, n).map(|t2| (h2, t2)));
    let grids = refitted.into_iter().chain([(h, t)]).map(|(h, t)| {
        let grey = timing::sample_modules(frame, &h, &t);
        (h, grey)
    });
    first_decoded(grids, n, Grid::Timing, |h| timing::code_corners(h, n))
}

/// Every reading of every route, not only the first: the version check's
/// test. The border found by its ticks, at each quarter turn, the finder
/// patterns (counted as turn 0: they give the code's own orientation),
/// and the bright area at each quarter turn and side. Readings that agree
/// in bytes, size and grid are counted once.
#[cfg(test)]
fn every_reading(frame: &Luma<'_>) -> Vec<(usize, Straightened)> {
    let binary = geometry::Binary::of(frame);
    let mut out: Vec<(usize, Straightened)> = Vec::new();
    for (quad, n) in ticks::candidates(&binary) {
        for turn in 0..4 {
            out.extend(read_border(frame, &turned(&quad, turn), n).map(|s| (turn, s)));
        }
    }
    for (quad, n) in finder::candidates(&binary) {
        out.extend(
            border_around_finders(frame, &quad, n)
                .and_then(|q| read_border(frame, &q, n))
                .map(|s| (0, s)),
        );
        out.extend(read_timing(frame, &quad, n).map(|s| (0, s)));
    }
    if let Some(quad) = locate::locate(frame) {
        for turn in 0..4 {
            let q = turned(&quad, turn);
            for n in border::candidates(&q) {
                out.extend(read_border(frame, &q, n).map(|s| (turn, s)));
            }
            for n in timing::candidates(&q) {
                out.extend(read_timing(frame, &q, n).map(|s| (turn, s)));
            }
        }
    }
    let mut unique: Vec<(usize, Straightened)> = Vec::new();
    for (turn, s) in out {
        let same = |(_, u): &(usize, Straightened)| {
            u.bytes == s.bytes && u.modules == s.modules && u.grid == s.grid
        };
        if !unique.iter().any(same) {
            unique.push((turn, s));
        }
    }
    unique
}

/// Every quarter turn and side whose timing patterns pass the checks, for
/// the tests of the version check.
#[cfg(test)]
fn timing_matches(frame: &Luma<'_>) -> Vec<(usize, usize)> {
    let Some(quad) = locate::locate(frame) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for turn in 0..4 {
        let q = turned(&quad, turn);
        for n in timing::candidates(&q) {
            if let Some(h) = timing::coarse(&q, n)
                && timing::measure(frame, &h, n).is_some()
            {
                out.push((turn, n));
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A frame `w × h` of terminal background (`bg`) with `payload` drawn
    /// as a terminal draws it with half blocks: a 4-module white quiet
    /// zone, `module` pixels per module across, text rows `2 × module`
    /// tall, each row's top band `top` of its height. Its top-left at
    /// `at`. Returns the frame and the code's modules per side.
    pub(crate) fn terminal_code(
        payload: &str,
        module: usize,
        top: f32,
        (w, h): (usize, usize),
        at: (usize, usize),
        bg: u8,
    ) -> (Vec<u8>, usize) {
        let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
        let n = code.width();
        let colors = code.to_colors();
        let s = n + 8;
        let rows = s.div_ceil(2);
        let pitch = 2 * module;
        let mut data = vec![bg; w * h];
        for y in 0..rows * pitch {
            let row = y / pitch;
            let band = ((y % pitch) as f32 >= top * pitch as f32) as usize;
            let my = 2 * row + band;
            for x in 0..s * module {
                let mx = x / module;
                let dark = my >= 4
                    && my < 4 + n
                    && (4..4 + n).contains(&mx)
                    && colors[(my - 4) * n + (mx - 4)] == qrcode::Color::Dark;
                // The last half row of an odd side is the terminal's own.
                let inside = my < s;
                let (fx, fy) = (at.0 + x, at.1 + y);
                if fx < w && fy < h && inside {
                    data[fy * w + fx] = if dark { 15 } else { 235 };
                }
            }
        }
        (data, n)
    }

    #[test]
    fn reads_synthetic_terminal_codes_of_several_versions() {
        let payloads = [
            "hi",
            "flankr://host.example:443/pair#abc",
            "flankr://pair.example.invalid:443/pair#flankr1fv5qJixMbtxzPRpG2WhuL4WYiMwhhAoSznsZvnkLSEEwB5mJ9RkiPa1X2ohFCeJ",
            &"x".repeat(300),
        ];
        for payload in payloads {
            for (module, top) in [(3, 0.42), (4, 0.5), (5, 0.38)] {
                let (w, h) = (640, 640);
                let (data, n) = terminal_code(payload, module, top, (w, h), (31, 17), 25);
                let frame = Luma::new(w, h, w, &data).unwrap();
                let got = straighten(&frame)
                    .unwrap_or_else(|| panic!("{} chars, {module} px, top {top}", payload.len()));
                assert_eq!(got.bytes, payload.as_bytes());
                assert_eq!(got.modules as usize, n);
                assert_eq!(timing_matches(&frame), [(0, n)], "{} chars", payload.len());
                let readings = every_reading(&frame);
                assert_eq!(
                    readings.len(),
                    1,
                    "{} chars, {module} px, top {top}",
                    payload.len()
                );
                assert_eq!((readings[0].0, readings[0].1.modules as usize), (0, n));
            }
        }
    }

    /// A frame `w × h` of terminal background (`bg`) with `payload` drawn
    /// inside the calibration border of decision 6, with its first rulers
    /// (`▀` in every row): a 2-module white quiet zone, `module` pixels
    /// per cell across, text rows `2 × module` tall, each row's top band
    /// `top` of its height. Its top-left at `at`. Returns the frame and
    /// the code's modules per side.
    pub(crate) fn bordered_code(
        payload: &str,
        module: usize,
        top: f32,
        size: (usize, usize),
        at: (usize, usize),
        bg: u8,
    ) -> (Vec<u8>, usize) {
        bordered_code_with(payload, module, (0.0, top), false, true, size, at, bg)
    }

    /// As [`bordered_code`], with the half block's glyph drawn over
    /// `glyph` (from, to) of each row, as a terminal may place it, the
    /// rest of the row in the cell's background (the bottom module), and,
    /// when `new_rulers`, rulers alternating `█` and `▀` from `█`: the `█`
    /// over the whole row when `block_fills_row`, else over its glyph box
    /// only (the `▀`'s glyph and as much again below it), as Terminal.app
    /// draws it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bordered_code_with(
        payload: &str,
        module: usize,
        glyph: (f32, f32),
        new_rulers: bool,
        block_fills_row: bool,
        (w, h): (usize, usize),
        at: (usize, usize),
        bg: u8,
    ) -> (Vec<u8>, usize) {
        let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
        let n = code.width();
        let colors = code.to_colors();
        let side = n + 4;
        let code_rows = side.div_ceil(2);
        let (cols, rows) = (side + 2, code_rows + 2);
        let pitch = 2 * module;
        let mut data = vec![bg; w * h];
        for y in 0..rows * pitch {
            let row = y / pitch;
            let f = (y % pitch) as f32 / pitch as f32;
            let in_glyph = f >= glyph.0 && f < glyph.1;
            for x in 0..cols * module {
                let cell = x / module;
                // The cell's two modules, top and bottom.
                let (top_dark, bottom_dark) = if row == 0 || row == rows - 1 {
                    let tick = cell % 2 == 1 && cell <= side;
                    (tick, tick)
                } else if cell == 0 || cell == cols - 1 {
                    let full = new_rulers && (row - 1).is_multiple_of(2);
                    if full && !block_fills_row {
                        // `█` drawn in its glyph box only: the box's top
                        // half is the `▀`'s glyph.
                        let end = (glyph.0 + 2.0 * (glyph.1 - glyph.0)).min(1.0);
                        let dark = f >= glyph.0 && f < end;
                        (dark, dark)
                    } else {
                        (true, full)
                    }
                } else {
                    let (mx, my) = (cell - 1, 2 * (row - 1));
                    let dark = |my: usize| {
                        (2..2 + n).contains(&mx)
                            && (2..2 + n).contains(&my)
                            && colors[(my - 2) * n + (mx - 2)] == qrcode::Color::Dark
                    };
                    (dark(my), dark(my + 1))
                };
                let dark = if in_glyph { top_dark } else { bottom_dark };
                let (fx, fy) = (at.0 + x, at.1 + y);
                if fx < w && fy < h {
                    data[fy * w + fx] = if dark { 15 } else { 235 };
                }
            }
        }
        (data, n)
    }

    #[test]
    fn reads_the_new_rulers_wherever_the_glyph_sits() {
        let payloads = [
            "flankr://pair.example.invalid:443/pair#rulers",
            "flankr://pair.example.invalid:443/pair#flankr1fv5qJixMbtxzPRpG2WhuL4WYiMwhhAoSznsZvnkLSEEwB5mJ9RkiPa1X2ohFCeJ",
        ];
        for payload in payloads {
            for module in [3, 4, 6] {
                for glyph in [(0.0, 0.42), (0.33, 0.67), (0.1, 0.5), (0.0, 0.5)] {
                    for (bg, fills) in [(25, true), (235, true), (25, false), (235, false)] {
                        let (w, h) = (700, 700);
                        let (data, n) = bordered_code_with(
                            payload,
                            module,
                            glyph,
                            true,
                            fills,
                            (w, h),
                            (31, 17),
                            bg,
                        );
                        let frame = Luma::new(w, h, w, &data).unwrap();
                        let how = format!(
                            "{} chars, {module} px, glyph {glyph:?}, bg {bg}, █ fills its row: {fills}",
                            payload.len()
                        );
                        let got = straighten(&frame).unwrap_or_else(|| panic!("{how}"));
                        assert_eq!(got.bytes, payload.as_bytes(), "{how}");
                        assert_eq!((got.modules as usize, got.grid), (n, Grid::Border), "{how}");
                    }
                }
            }
        }
    }

    /// `data` (`w × h`) turned a quarter turn clockwise.
    fn quarter_turn(data: &[u8], w: usize, h: usize) -> Vec<u8> {
        let mut next = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                next[x * h + (h - 1 - y)] = data[y * w + x];
            }
        }
        next
    }

    #[test]
    fn reads_synthetic_bordered_codes_of_several_versions() {
        let payloads = [
            "hi",
            "flankr://host.example:443/pair#abc",
            "flankr://pair.example.invalid:443/pair#flankr1fv5qJixMbtxzPRpG2WhuL4WYiMwhhAoSznsZvnkLSEEwB5mJ9RkiPa1X2ohFCeJ",
            &"x".repeat(300),
        ];
        for payload in payloads {
            for (module, top) in [(3, 0.42), (4, 0.5), (5, 0.38)] {
                let (w, h) = (640, 640);
                let (data, n) = bordered_code(payload, module, top, (w, h), (31, 17), 25);
                let frame = Luma::new(w, h, w, &data).unwrap();
                let got = straighten(&frame)
                    .unwrap_or_else(|| panic!("{} chars, {module} px, top {top}", payload.len()));
                assert_eq!(got.bytes, payload.as_bytes());
                assert_eq!((got.modules as usize, got.grid), (n, Grid::Border));
                // The timing patterns may read a small code inside its
                // border too, but nothing reads wrong.
                let readings = every_reading(&frame);
                assert!(readings.iter().any(|(_, s)| s.grid == Grid::Border));
                for (turn, s) in readings {
                    assert_eq!(
                        (turn, s.modules as usize),
                        (0, n),
                        "{} chars",
                        payload.len()
                    );
                    assert_eq!(s.bytes, payload.as_bytes());
                }
            }
        }
    }

    #[test]
    fn reads_a_bordered_code_at_each_quarter_turn() {
        let payload = "flankr://host.example:443/pair#quarter-turns";
        let (w, h) = (420, 420);
        let (mut frame, n) = bordered_code(payload, 4, 0.42, (w, h), (20, 30), 25);
        let (mut fw, mut fh) = (w, h);
        for turn in 0..4 {
            let luma = Luma::new(fw, fh, fw, &frame).unwrap();
            let got = straighten(&luma).unwrap_or_else(|| panic!("turn {turn}"));
            assert_eq!(got.bytes, payload.as_bytes(), "turn {turn}");
            assert_eq!((got.modules as usize, got.grid), (n, Grid::Border));
            frame = quarter_turn(&frame, fw, fh);
            (fw, fh) = (fh, fw);
        }
    }

    #[test]
    fn reads_a_code_at_each_quarter_turn() {
        let payload = "flankr://host.example:443/pair#quarter-turns";
        let (w, h) = (420, 420);
        let (data, n) = terminal_code(payload, 4, 0.42, (w, h), (20, 30), 25);
        let mut frame = data;
        let (mut fw, mut fh) = (w, h);
        for turn in 0..4 {
            let luma = Luma::new(fw, fh, fw, &frame).unwrap();
            let got = straighten(&luma).unwrap_or_else(|| panic!("turn {turn}"));
            assert_eq!(got.bytes, payload.as_bytes(), "turn {turn}");
            assert_eq!((got.modules as usize, got.grid), (n, Grid::Timing));
            frame = quarter_turn(&frame, fw, fh);
            (fw, fh) = (fh, fw);
        }
    }

    #[test]
    fn nothing_from_a_plain_white_square() {
        let (w, h) = (300, 300);
        let mut data = vec![25u8; w * h];
        for y in 40..260 {
            for x in 40..260 {
                data[y * w + x] = 235;
            }
        }
        let frame = Luma::new(w, h, w, &data).unwrap();
        assert!(straighten(&frame).is_none());
        assert!(timing_matches(&frame).is_empty());
    }

    /// A fixture, by its path under `tests/fixtures/` without `.png`: width,
    /// height, pixels.
    pub(super) fn fixture(name: &str) -> (usize, usize, Vec<u8>) {
        let path = format!("{}/tests/fixtures/{name}.png", env!("CARGO_MANIFEST_DIR"));
        let image = image::open(path).unwrap().to_luma8();
        (
            image.width() as usize,
            image.height() as usize,
            image.into_raw(),
        )
    }

    /// The fixture centred in a 960 × 720 frame of its own background,
    /// turned `degrees` about the frame's centre.
    fn placed(name: &str, degrees: f32) -> (usize, usize, Vec<u8>) {
        let (w, h, data) = fixture(name);
        placed_data(w, h, &data, degrees)
    }

    /// `data` (`w × h`) centred in a 960 × 720 frame of its top-left
    /// pixel's grey, turned `degrees` about the frame's centre.
    fn placed_data(w: usize, h: usize, data: &[u8], degrees: f32) -> (usize, usize, Vec<u8>) {
        let (fw, fh) = (960, 720);
        let bg = data[0];
        let mut flat = vec![bg; fw * fh];
        let (x0, y0) = ((fw - w) / 2, (fh - h) / 2);
        for y in 0..h {
            flat[(y0 + y) * fw + x0..(y0 + y) * fw + x0 + w]
                .copy_from_slice(&data[y * w..(y + 1) * w]);
        }
        let src = Luma::new(fw, fh, fw, &flat).unwrap();
        let (s, c) = degrees.to_radians().sin_cos();
        let (cx, cy) = (fw as f32 / 2.0, fh as f32 / 2.0);
        let mut out = vec![bg; fw * fh];
        for y in 0..fh {
            for x in 0..fw {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let v = geometry::sample(&src, cx + c * dx + s * dy, cy - s * dx + c * dy);
                if v > 0.0 {
                    out[y * fw + x] = v.round() as u8;
                }
            }
        }
        (fw, fh, out)
    }

    #[test]
    fn no_wrong_version_or_grid_is_accepted_in_the_screenshots() {
        let names = [
            "screenshots/border1",
            "screenshots/border2",
            "screenshots/border3",
            "screenshots/border4",
            "screenshots/border5",
            "screenshots/border6",
            "synthetic/terminal1",
            "synthetic/terminal2",
            "synthetic/terminal3",
            "synthetic/terminal4",
            "synthetic/terminal5",
            "synthetic/terminal6",
            "synthetic/terminal7",
            "synthetic/terminal8",
            "synthetic/terminal9",
            "synthetic/terminal10",
        ];
        for name in names {
            let grid = if name.starts_with("screenshots/border") {
                Grid::Border
            } else {
                Grid::Timing
            };
            let mut frames = vec![("stored".to_string(), fixture(name))];
            for degrees in [0.0f32, 10.0, -10.0, 20.0, -20.0] {
                frames.push((format!("960 × 720 at {degrees}°"), placed(name, degrees)));
            }
            for (how, (w, h, data)) in frames {
                let frame = Luma::new(w, h, w, &data).unwrap();
                let readings = every_reading(&frame);
                // Whatever reads, reads as version 9 the right way up, once
                // per grid: from the border when there is one (every
                // bordered image reads, step 5), and perhaps from its
                // timing patterns too, which the finder route finds inside
                // a border as well; a borderless image from its timing
                // patterns only.
                let grids: Vec<Grid> = readings.iter().map(|(_, s)| s.grid).collect();
                if grid == Grid::Border {
                    assert!(
                        grids.contains(&Grid::Border)
                            && grids.len() <= 2
                            && grids.iter().filter(|&&g| g == Grid::Border).count() == 1,
                        "{name} {how}: {grids:?}"
                    );
                } else {
                    assert!(readings.len() <= 1, "{name} {how}: {grids:?}");
                }
                for (turn, s) in readings {
                    assert_eq!((turn, s.version, s.modules), (0, 9, 53), "{name} {how}");
                }
            }
        }
    }

    /// What reads `frame`: the scanner's pass with every pass on, and the
    /// pass it would read on with the border reader taken out (the
    /// earlier passes, then the timing patterns alone).
    fn with_and_without_border(
        w: usize,
        h: usize,
        data: &[u8],
        payload: &[u8],
    ) -> (String, String) {
        let luma = Luma::new(w, h, w, data).unwrap();
        let show = |c: Option<(&[u8], crate::Pass)>| match c {
            None => "-".to_string(),
            Some((bytes, pass)) => {
                assert_eq!(bytes, payload);
                format!("{pass:?}")
            }
        };
        let all = crate::Scanner::new(crate::ScanOptions::default()).scan(luma);
        let with = show(all.codes.first().map(|c| (&c.bytes[..], c.pass)));
        let earlier = crate::Scanner::new(crate::ScanOptions {
            straighten: false,
            ..crate::ScanOptions::default()
        })
        .scan(luma);
        let without = if let Some(c) = earlier.codes.first() {
            show(Some((&c.bytes[..], c.pass)))
        } else {
            let timing = every_reading(&luma)
                .into_iter()
                .find(|(_, s)| s.grid == Grid::Timing);
            show(
                timing
                    .as_ref()
                    .map(|(_, s)| (&s.bytes[..], crate::Pass::Timing)),
            )
        };
        (with, without)
    }

    /// The owner's question (2026-12-06): does the border add reads the
    /// timing patterns miss? Prints a table; asserts nothing.
    #[test]
    #[ignore = "an experiment: run with --ignored --nocapture"]
    fn border_experiment() {
        let payload = "flankr scanner test: half-height with calibration border, ".to_string()
            + &"x".repeat(112);
        println!("== bordered screenshots: case, with border, without border reader");
        for k in 1..=6 {
            let name = &format!("screenshots/border{k}");
            let (w, h, data) = fixture(name);
            let (a, b) = with_and_without_border(w, h, &data, payload.as_bytes());
            println!("{name} stored | {a} | {b}");
            for degrees in [0.0f32, 10.0, -10.0, 20.0, -20.0] {
                let (w, h, data) = placed(name, degrees);
                let (a, b) = with_and_without_border(w, h, &data, payload.as_bytes());
                println!("{name} 960x720 {degrees} | {a} | {b}");
            }
        }
        println!("== synthetic, the same code drawn with the border and without, 960x720");
        println!(
            "== case | bordered, scanner | bordered, scanner without border reader | borderless, scanner | straightener alone: bordered by border, bordered by timing, borderless by timing"
        );
        let payloads = [
            "flankr://host.example:443/pair#abc",
            "flankr://pair.example.invalid:443/pair#flankr1fv5qJixMbtxzPRpG2WhuL4WYiMwhhAoSznsZvnkLSEEwB5mJ9RkiPa1X2ohFCeJ",
            payload.as_str(),
        ];
        let blurred = |data: &[u8], size: usize| -> Vec<u8> {
            // A 3 × 3 box blur, as a slightly soft camera.
            let mut out = data.to_vec();
            for y in 1..size - 1 {
                for x in 1..size - 1 {
                    let mut sum = 0u32;
                    for dy in 0..3 {
                        for dx in 0..3 {
                            sum += data[(y + dy - 1) * size + x + dx - 1] as u32;
                        }
                    }
                    out[y * size + x] = (sum / 9) as u8;
                }
            }
            out
        };
        let grids = |w: usize, h: usize, data: &[u8], p: &str| -> (bool, bool) {
            let luma = Luma::new(w, h, w, data).unwrap();
            let r = every_reading(&luma);
            let by = |g: Grid| {
                r.iter()
                    .any(|(_, s)| s.grid == g && s.bytes == p.as_bytes())
            };
            (by(Grid::Border), by(Grid::Timing))
        };
        let yn = |b: bool| if b { "yes" } else { "no" };
        for p in payloads {
            let n = qrcode::QrCode::new(p.as_bytes()).unwrap().width();
            for (module, top) in [(3, 0.42), (4, 0.42), (5, 0.42), (3, 0.36), (4, 0.5)] {
                let size = (n + 10) * module + 48;
                let (bd, _) = bordered_code(p, module, top, (size, size), (24, 24), 25);
                let (td, _) = terminal_code(p, module, top, (size, size), (24, 24), 25);
                for blur in [false, true] {
                    let (bd, td) = if blur {
                        (blurred(&bd, size), blurred(&td, size))
                    } else {
                        (bd.clone(), td.clone())
                    };
                    for degrees in [0.0f32, 10.0, -10.0, 20.0, -20.0] {
                        let (w, h, b) = placed_data(size, size, &bd, degrees);
                        let (a, x) = with_and_without_border(w, h, &b, p.as_bytes());
                        let (bb, bt) = grids(w, h, &b, p);
                        let (w, h, t) = placed_data(size, size, &td, degrees);
                        let (plain, _) = with_and_without_border(w, h, &t, p.as_bytes());
                        let (_, tt) = grids(w, h, &t, p);
                        println!(
                            "n{n} {module}px top{top} blur {} {degrees} | {a} | {x} | {plain} | {} {} {}",
                            yn(blur),
                            yn(bb),
                            yn(bt),
                            yn(tt)
                        );
                    }
                }
            }
        }
    }
}

/// Terminal.app's rows as the timing patterns measure them, on each
/// borderless case of a TermCapture run: an experiment, run with
/// `TERMCAPTURE_RUN=<run> cargo test row_geometry -- --ignored --nocapture`.
#[cfg(test)]
#[test]
#[ignore = "an experiment over a local TermCapture run"]
fn row_geometry_of_termcapture_cases() {
    let Some(run) = std::env::var_os("TERMCAPTURE_RUN") else {
        return;
    };
    let run = std::path::PathBuf::from(run);
    let mut names: Vec<_> = std::fs::read_dir(&run)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .filter(|p| p.to_str().unwrap().contains("-plain-"))
        .collect();
    names.sort();
    println!("case | pitch px | glyph in row (from its top) | glyph share");
    for path in names {
        let image = image::open(&path).unwrap().to_luma8();
        let (w, h) = (image.width() as usize, image.height() as usize);
        let frame = Luma::new(w, h, w, image.as_raw()).unwrap();
        let binary = geometry::Binary::of(&frame);
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let found = finder::candidates(&binary)
            .into_iter()
            .find_map(|(quad, n)| {
                let hh = timing::coarse(&quad, n)?;
                let t = timing::measure(&frame, &hh, n)?;
                let h2 = timing::refit(&quad, &hh, &t)?;
                let t2 = timing::measure(&frame, &h2, n)?;
                Some((t2.pitch_px(&h2), t2.glyph_in_row()))
            });
        match found {
            Some((pitch, Some((a, b)))) => {
                println!("{name} | {pitch:.2} | {a:.2} to {b:.2} | {:.2}", b - a)
            }
            Some((pitch, None)) => println!("{name} | {pitch:.2} | - | -"),
            None => println!("{name} | not measured"),
        }
    }
}

/// Why the straightener did not read a code whose corners in `frame` are
/// `truth` (top-left first) and whose side is `n`: the furthest any
/// candidate got.
///
/// - `"locate"`: no candidate of any route lies on the code;
/// - `"size"`: one lies on it, but only with the wrong side;
/// - `"grid"`: one lies on it with the right side, but its border or
///   timing patterns fail their checks;
/// - `"sampling"`: the grid was measured, but the modules sampled on it do
///   not decode;
/// - `"read"`: a candidate reads (another route or pass read wrongly
///   first).
#[cfg(test)]
pub(crate) fn diagnose(frame: &Luma<'_>, truth: &[(f32, f32); 4], n: usize) -> &'static str {
    let binary = geometry::Binary::of(frame);
    let side = (truth[1].0 - truth[0].0)
        .hypot(truth[1].1 - truth[0].1)
        .max(1.0);
    let on_code = |c: &[(f32, f32); 4]| {
        (0..4).any(|t| {
            (0..4).all(|i| {
                let (p, q) = (c[(i + t) % 4], truth[i]);
                (p.0 - q.0).hypot(p.1 - q.1) <= 0.1 * side
            })
        })
    };
    // (quad, side, whether a border's)
    type Candidate = ([(f32, f32); 4], usize, bool);
    let mut candidates: Vec<Candidate> = Vec::new();
    for (q, m) in ticks::candidates(&binary) {
        for t in 0..4 {
            candidates.push((turned(&q, t), m, true));
        }
    }
    for (q, m) in finder::candidates(&binary) {
        if let Some(b) = border_around_finders(frame, &q, m) {
            candidates.push((b, m, true));
        }
        candidates.push((q, m, false));
    }
    if let Some(q) = locate::locate(frame) {
        for t in 0..4 {
            let q = turned(&q, t);
            candidates.extend(border::candidates(&q).map(|m| (q, m, true)));
            candidates.extend(timing::candidates(&q).map(|m| (q, m, false)));
        }
    }
    let rank = ["locate", "size", "grid", "sampling", "read"];
    let mut best = 0;
    for (q, m, is_border) in candidates {
        let reached = if is_border {
            let Some(h) = border::coarse(&q, m) else {
                continue;
            };
            if !on_code(&border::code_corners(&h, m)) {
                0
            } else if m != n {
                1
            } else if border::measure(frame, &h, m).is_none() {
                2
            } else if read_border(frame, &q, m).is_none() {
                3
            } else {
                4
            }
        } else {
            let Some(h) = timing::coarse(&q, m) else {
                continue;
            };
            if !on_code(&timing::code_corners(&h, m)) {
                0
            } else if m != n {
                1
            } else if timing::measure(frame, &h, m).is_none() {
                2
            } else if read_timing(frame, &q, m).is_none() {
                3
            } else {
                4
            }
        };
        best = best.max(reached);
    }
    rank[best]
}
