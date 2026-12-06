//! The test images in `tests/fixtures/` (plan 20261205_01, decision 8 and
//! its amendment): that they carry no metadata, that the manifest lists
//! them, and what the scanner reads in them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use libtextcode::{GapRepair, Luma, Pass, ScanOptions, Scanner};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// One `[[image]]` of `manifest.toml`.
#[derive(Debug, Default)]
struct Entry {
    file: String,
    kind: String,
    border: bool,
    modules: usize,
    payload: String,
    source: String,
}

/// The manifest, read by hand: `[[image]]` tables of `key = value` lines,
/// values being basic strings without escapes, `true`, `false` or numbers.
/// Anything else fails the test, so the format stays this small.
fn manifest() -> Vec<Entry> {
    let text = std::fs::read_to_string(fixtures().join("manifest.toml")).unwrap();
    let mut entries: Vec<Entry> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[image]]" {
            entries.push(Entry::default());
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .unwrap_or_else(|| panic!("manifest line {}: {line}", n + 1));
        let entry = entries
            .last_mut()
            .unwrap_or_else(|| panic!("manifest line {}: outside [[image]]", n + 1));
        let string = || {
            let s = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or_else(|| panic!("manifest line {}: not a string", n + 1));
            assert!(!s.contains(['"', '\\']), "manifest line {}: escapes", n + 1);
            s.to_string()
        };
        match key {
            "file" => entry.file = string(),
            "kind" => entry.kind = string(),
            "payload" => entry.payload = string(),
            "source" => entry.source = string(),
            "border" => entry.border = value.parse().unwrap(),
            "modules" => entry.modules = value.parse().unwrap(),
            _ => panic!("manifest line {}: unknown key {key}", n + 1),
        }
    }
    for e in &entries {
        assert!(
            !e.file.is_empty() && !e.payload.is_empty() && !e.source.is_empty(),
            "{e:?}"
        );
        assert!(
            ["screenshot", "photo", "synthetic", "capture"].contains(&e.kind.as_str()),
            "{e:?}"
        );
        assert!(e.modules >= 21 && (e.modules - 17) % 4 == 0, "{e:?}");
    }
    entries
}

/// Every file under `tests/fixtures/`, relative to it, but for `draw/`:
/// the drawing's reference text (tests/draw.rs), not test images.
fn files(dir: &Path, base: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path == base.join("draw") {
            continue;
        }
        if path.is_dir() {
            files(&path, base, out);
        } else {
            let rel = path.strip_prefix(base).unwrap().to_str().unwrap();
            out.insert(rel.replace('\\', "/"));
        }
    }
}

/// The chunk types of a PNG, checking that it is 8-bit greyscale.
fn png_chunks(name: &str, data: &[u8]) -> Vec<[u8; 4]> {
    assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n", "{name}: not a PNG");
    let mut chunks = Vec::new();
    let mut i = 8;
    while i < data.len() {
        let len = u32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[i + 4..i + 8].try_into().unwrap();
        if &kind == b"IHDR" {
            let (depth, colour) = (data[i + 16], data[i + 17]);
            assert_eq!((depth, colour), (8, 0), "{name}: not 8-bit greyscale");
        }
        chunks.push(kind);
        i += 12 + len;
    }
    assert_eq!(i, data.len(), "{name}: trailing bytes");
    chunks
}

/// Whether a JPEG holds no `APPn` segment but a bare JFIF `APP0`.
fn jpeg_is_bare(name: &str, data: &[u8]) {
    assert_eq!(&data[..2], b"\xff\xd8", "{name}: not a JPEG");
    let mut i = 2;
    loop {
        assert_eq!(data[i], 0xff, "{name}: segment at {i}");
        let marker = data[i + 1];
        if marker == 0xda {
            // Start of scan: the image data follows, no more headers.
            break;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        let body = &data[i + 4..i + 2 + len];
        match marker {
            0xe0 => {
                assert!(body.starts_with(b"JFIF\0"), "{name}: APP0 not JFIF");
                // Version, units, densities, and a 0 × 0 thumbnail.
                assert_eq!(body.len(), 14, "{name}: JFIF with a thumbnail");
            }
            0xe1..=0xef => panic!("{name}: APP{} segment", marker - 0xe0),
            0xfe => panic!("{name}: comment segment"),
            _ => {}
        }
        i += 2 + len;
    }
}

#[test]
fn fixtures_carry_no_metadata() {
    let base = fixtures();
    let mut all = BTreeSet::new();
    files(&base, &base, &mut all);
    let images: Vec<&String> = all.iter().filter(|f| *f != "manifest.toml").collect();
    assert!(!images.is_empty());
    for name in images {
        let data = std::fs::read(base.join(name)).unwrap();
        if name.ends_with(".png") {
            let chunks = png_chunks(name, &data);
            assert!(
                chunks
                    .iter()
                    .all(|c| [b"IHDR", b"IDAT", b"IEND"].contains(&c)),
                "{name}: chunks {:?}",
                chunks
                    .iter()
                    .map(|c| String::from_utf8_lossy(c).into_owned())
                    .collect::<Vec<_>>()
            );
            assert_eq!(chunks.first(), Some(b"IHDR"));
            assert_eq!(chunks.last(), Some(b"IEND"));
        } else if name.ends_with(".jpg") {
            jpeg_is_bare(name, &data);
        } else {
            panic!("{name}: neither PNG nor JPEG");
        }
    }
}

#[test]
fn the_manifest_lists_every_fixture_once() {
    let base = fixtures();
    let mut all = BTreeSet::new();
    files(&base, &base, &mut all);
    all.remove("manifest.toml");
    let listed: Vec<String> = manifest().into_iter().map(|e| e.file).collect();
    let unique: BTreeSet<String> = listed.iter().cloned().collect();
    assert_eq!(unique.len(), listed.len(), "listed twice");
    assert_eq!(unique, all);
}

/// A fixture's pixels, as stored.
fn luma(file: &str) -> (usize, usize, Vec<u8>) {
    let image = image::open(fixtures().join(file)).unwrap().to_luma8();
    let (w, h) = (image.width() as usize, image.height() as usize);
    (w, h, image.into_raw())
}

/// What the scanner reads in the test images without the straightener,
/// per gap repair: each image read and the pass it was read on. Plan step
/// 3's baseline, recorded so that any change shows.
///
/// The plan expected nothing (0 of 6 bordered, 0 of 10 without), from rqrr
/// alone on the full screenshots. At the fixtures' 4 px per module, the
/// standard gap repair reads border1, and plain rqrr two of the synthetic
/// borderless images; the terminal repair reads the same two.
const READ_WITHOUT_STRAIGHTENER: [(GapRepair, &[(&str, Pass)]); 2] = [
    (
        GapRepair::Standard,
        &[
            ("screenshots/border1", Pass::GapRepaired),
            ("synthetic/terminal8", Pass::Plain),
            ("synthetic/terminal10", Pass::Plain),
        ],
    ),
    (
        GapRepair::Terminal,
        &[
            ("synthetic/terminal8", Pass::Plain),
            ("synthetic/terminal10", Pass::Plain),
        ],
    ),
];

/// The bordered screenshots, the synthetic borderless images and the
/// Terminal.app captures: every test image of a terminal code.
fn terminal_images() -> Vec<Entry> {
    manifest()
        .into_iter()
        .filter(|e| ["screenshot", "synthetic", "capture"].contains(&e.kind.as_str()))
        .collect()
}

#[test]
fn test_images_without_the_straightener() {
    let entries = terminal_images();
    // 6 bordered screenshots and 1 bordered capture; 10 synthetic and 2
    // captured without a border.
    assert_eq!(entries.iter().filter(|e| e.border).count(), 7);
    assert_eq!(entries.iter().filter(|e| !e.border).count(), 12);
    for (gap_repair, expected) in READ_WITHOUT_STRAIGHTENER {
        let mut scanner = Scanner::new(ScanOptions {
            gap_repair,
            straighten: false,
            ..ScanOptions::default()
        });
        let mut read = Vec::new();
        for e in &entries {
            let (w, h, data) = luma(&e.file);
            let scan = scanner.scan(Luma::new(w, h, w, &data).unwrap());
            assert!(scan.codes.len() <= 1, "{}", e.file);
            if let Some(code) = scan.codes.first() {
                // Whatever is read must be right.
                assert_eq!(code.bytes, e.payload.as_bytes(), "{}", e.file);
                read.push((e.file.clone(), code.pass));
            }
        }
        let expected: Vec<(String, Pass)> = expected
            .iter()
            .map(|&(n, pass)| (format!("{n}.png"), pass))
            .collect();
        assert_eq!(read, expected, "{gap_repair:?}");
    }
}

/// A frame as the tests use it.
struct Frame {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Frame {
    fn of(file: &str) -> Self {
        let (width, height, data) = luma(file);
        Self {
            width,
            height,
            data,
        }
    }

    /// The fixture's flat margin: the terminal's background.
    fn background(&self) -> u8 {
        self.data[0]
    }

    /// This image at its stored scale, centred in a `w × h` frame of its
    /// own background: the app's analysis size.
    fn placed(&self, w: usize, h: usize) -> Self {
        let mut data = vec![self.background(); w * h];
        let (x0, y0) = ((w - self.width) / 2, (h - self.height) / 2);
        for y in 0..self.height {
            data[(y0 + y) * w + x0..(y0 + y) * w + x0 + self.width]
                .copy_from_slice(&self.data[y * self.width..(y + 1) * self.width]);
        }
        Self {
            width: w,
            height: h,
            data,
        }
    }

    /// Turned `degrees` clockwise about its centre, bilinear, with the
    /// background filling what comes in from outside.
    fn rotated(&self, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        let (cx, cy) = (self.width as f32 / 2.0, self.height as f32 / 2.0);
        let bg = self.background() as f32;
        let at = |x: f32, y: f32| -> f32 {
            let (x, y) = (x - 0.5, y - 0.5);
            if x < 0.0 || y < 0.0 {
                return bg;
            }
            let (xi, yi) = (x as usize, y as usize);
            if xi + 1 >= self.width || yi + 1 >= self.height {
                return bg;
            }
            let (fx, fy) = (x - xi as f32, y - yi as f32);
            let p = |dx: usize, dy: usize| self.data[(yi + dy) * self.width + xi + dx] as f32;
            (p(0, 0) * (1.0 - fx) + p(1, 0) * fx) * (1.0 - fy)
                + (p(0, 1) * (1.0 - fx) + p(1, 1) * fx) * fy
        };
        let mut data = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                // The source of a clockwise turn is the counter-clockwise one.
                let (sx, sy) = (cx + c * dx + s * dy, cy - s * dx + c * dy);
                data.push(at(sx, sy).round() as u8);
            }
        }
        Self {
            width: self.width,
            height: self.height,
            data,
        }
    }

    fn scan(&self, options: ScanOptions) -> libtextcode::Scan {
        Scanner::new(options)
            .scan(Luma::new(self.width, self.height, self.width, &self.data).unwrap())
    }
}

/// The straightener alone: the gap repair and the inverted pass off. Plain
/// rqrr reads none of the bordered screenshots as they are stored or
/// placed, and two of the synthetic borderless images at their stored size
/// (terminal8 and 10); turned, it reads one bordered screenshot itself.
const STRAIGHTENER: ScanOptions = ScanOptions {
    gap_repair: GapRepair::Off,
    invert: false,
    retry_halved_px: 8.0,
    straighten: true,
};

/// The images of `entries` whose code `scan` reads, checking that each
/// one read is right and was read on an expected pass.
fn read_by(
    entries: &[Entry],
    passes: &[Pass],
    scan: impl Fn(&Frame) -> libtextcode::Scan,
) -> Vec<String> {
    let mut read = Vec::new();
    for e in entries {
        let s = scan(&Frame::of(&e.file));
        assert!(s.codes.len() <= 1, "{}", e.file);
        if let Some(code) = s.codes.first() {
            assert_eq!(code.bytes, e.payload.as_bytes(), "{}", e.file);
            assert!(passes.contains(&code.pass), "{}: {:?}", e.file, code.pass);
            assert_eq!(code.version as usize, (e.modules - 17) / 4, "{}", e.file);
            read.push(e.file.clone());
        }
    }
    read
}

/// The borderless images: synthetic, standing for the 2026-12-05
/// screenshots, which encode a private address and stay local (see
/// `real_borderless_screenshots`).
fn borderless() -> Vec<Entry> {
    terminal_images()
        .into_iter()
        .filter(|e| !e.border && e.kind != "capture")
        .collect()
}

/// The Terminal.app captures, whole windows' text areas, read at their
/// stored size: larger than the 960 × 720 analysis frame, they are not
/// placed in it.
#[test]
fn terminal_captures_straightened() {
    let entries: Vec<Entry> = manifest()
        .into_iter()
        .filter(|e| e.kind == "capture")
        .collect();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    assert_eq!(all.len(), 3);
    let read = read_by(&entries, &[Pass::Border, Pass::Timing], |f| {
        f.scan(ScanOptions::default())
    });
    assert_eq!(read, all);
}

#[test]
fn borderless_images_straightened_at_stored_size() {
    let entries = borderless();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    assert_eq!(all.len(), 10);
    // Plain rqrr reads two of them at this size (terminal8 and 10).
    let read = read_by(&entries, &[Pass::Plain, Pass::Timing], |f| {
        f.scan(STRAIGHTENER)
    });
    assert_eq!(read, all);
    // With every pass on, each is read, by an earlier pass or this one.
    let read = read_by(&entries, &[Pass::Plain, Pass::Timing], |f| {
        f.scan(ScanOptions::default())
    });
    assert_eq!(read, all);
}

#[test]
fn borderless_images_straightened_at_the_analysis_size() {
    let entries = borderless();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    let read = read_by(&entries, &[Pass::Timing], |f| {
        f.placed(960, 720).scan(STRAIGHTENER)
    });
    assert_eq!(read, all);
    let read = read_by(&entries, &[Pass::Timing], |f| {
        f.placed(960, 720).scan(ScanOptions::default())
    });
    assert_eq!(read, all);
}

#[test]
fn borderless_images_straightened_turned_ten_degrees() {
    let entries = borderless();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    for degrees in [10.0, -10.0] {
        let read = read_by(&entries, &[Pass::Timing], |f| {
            f.placed(960, 720).rotated(degrees).scan(STRAIGHTENER)
        });
        // The plan asks for 9 of 10; all 10 read.
        assert_eq!(read, all, "{degrees}°");
    }
}

fn bordered() -> Vec<Entry> {
    manifest()
        .into_iter()
        .filter(|e| e.kind == "screenshot" && e.border)
        .collect()
}

#[test]
fn bordered_screenshots_straightened_at_stored_size() {
    let entries = bordered();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    assert_eq!(all.len(), 6);
    let read = read_by(&entries, &[Pass::Border], |f| f.scan(STRAIGHTENER));
    assert_eq!(read, all);
    // With every pass on, each is read, by an earlier pass or the border.
    let read = read_by(&entries, &[Pass::GapRepaired, Pass::Border], |f| {
        f.scan(ScanOptions::default())
    });
    assert_eq!(read, all);
}

#[test]
fn bordered_screenshots_straightened_at_the_analysis_size() {
    let entries = bordered();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    let read = read_by(&entries, &[Pass::Border], |f| {
        f.placed(960, 720).scan(STRAIGHTENER)
    });
    assert_eq!(read, all);
    let read = read_by(&entries, &[Pass::GapRepaired, Pass::Border], |f| {
        f.placed(960, 720).scan(ScanOptions::default())
    });
    assert_eq!(read, all);
}

#[test]
fn bordered_screenshots_straightened_turned_ten_and_twenty_degrees() {
    let entries = bordered();
    let all: Vec<String> = entries.iter().map(|e| e.file.clone()).collect();
    for degrees in [10.0, -10.0, 20.0, -20.0] {
        // Turned, rqrr's own finder detection reads some of them first
        // (border1 at 10°); the straightener's own test reads every one
        // from the border at each of these turns.
        let read = read_by(&entries, &[Pass::Plain, Pass::Border], |f| {
            f.placed(960, 720).rotated(degrees).scan(STRAIGHTENER)
        });
        assert_eq!(read, all, "{degrees}°");
    }
}

/// What a synthetic code stands for.
#[derive(Clone, Copy, Debug)]
enum Synthetic {
    /// An ordinary printed code, dark on a light page: the plain pass.
    Printed,
    /// A code light on a dark page: the inverted pass.
    LightOnDark,
    /// A code on a screen seen close up, as libmobile's 2 × 2 retry was
    /// made for (its plan 20261028_01, 6.1): at 8 pixels per module and
    /// more, the gaps between the display's pixels show as a dark dot at
    /// every odd pixel of the light area, a moiré the decoder cannot read
    /// through. The halved pass.
    ScreenCloseUp,
}

/// A synthetic code, `px` pixels per module, centred in a `size × size`
/// page.
fn synthetic(payload: &str, px: usize, size: usize, kind: Synthetic) -> Frame {
    let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
    let n = code.width();
    let colors = code.to_colors();
    let (ink, paper) = match kind {
        Synthetic::LightOnDark => (230, 20),
        Synthetic::Printed | Synthetic::ScreenCloseUp => (20, 230),
    };
    let mut data = vec![paper; size * size];
    // On an even pixel, so a screen's pixel grid lines up with the modules.
    let at = ((size - n * px) / 2) & !1;
    for y in 0..n * px {
        for x in 0..n * px {
            if colors[(y / px) * n + x / px] == qrcode::Color::Dark {
                data[(at + y) * size + at + x] = ink;
            }
        }
    }
    if let Synthetic::ScreenCloseUp = kind {
        for y in (1..size).step_by(2) {
            for x in (1..size).step_by(2) {
                if data[y * size + x] > 128 {
                    data[y * size + x] = 0;
                }
            }
        }
    }
    Frame {
        width: size,
        height: size,
        data,
    }
}

/// The passes in the order [`Scanner::scan`] tries them. The straightener
/// tries the border before the timing patterns.
const PASS_ORDER: [Pass; 6] = [
    Pass::GapRepaired,
    Pass::Plain,
    Pass::Inverted,
    Pass::Halved,
    Pass::Border,
    Pass::Timing,
];

/// The plan's 2026-12-06 11:57 EST amendment, item 3: every image runs
/// through the passes in order (`Scanner::scan` stops at the first that
/// reads), and each pass's reads are the ones no earlier pass made. Each
/// terminal image (the bordered screenshots and the synthetic borderless
/// ones) is read at its stored size and in a 960 × 720 frame, as it is
/// and turned 10° each way; the synthetic codes stand for an ordinary
/// printed code (the plain pass), a light-on-dark one (the inverted pass)
/// and a screen seen close up (the halved pass).
#[test]
fn every_pass_adds_reads() {
    let mut images: Vec<(String, Frame, &[u8])> = Vec::new();
    let entries = terminal_images();
    for e in &entries {
        let stored = Frame::of(&e.file);
        if e.kind == "capture" {
            images.push((format!("{} stored", e.file), stored, e.payload.as_bytes()));
            continue;
        }
        let placed = stored.placed(960, 720);
        let (ten, minus_ten) = (placed.rotated(10.0), placed.rotated(-10.0));
        for (how, frame) in [
            ("stored", stored),
            ("960 × 720", placed),
            ("10°", ten),
            ("−10°", minus_ten),
        ] {
            images.push((format!("{} {how}", e.file), frame, e.payload.as_bytes()));
        }
    }
    let printed = [
        "https://example.com/",
        "flankr://host.example:443/pair#printed",
    ];
    for payload in printed {
        for (kind, px, size) in [
            (Synthetic::Printed, 4, 320),
            (Synthetic::LightOnDark, 4, 320),
            (Synthetic::ScreenCloseUp, 10, 600),
        ] {
            images.push((
                format!("synthetic {payload} {kind:?}"),
                synthetic(payload, px, size, kind),
                payload.as_bytes(),
            ));
        }
    }

    let mut added = [0usize; PASS_ORDER.len()];
    for (name, frame, payload) in &images {
        let scan = frame.scan(ScanOptions::default());
        assert!(scan.codes.len() <= 1, "{name}");
        let code = scan
            .codes
            .first()
            .unwrap_or_else(|| panic!("{name}: no read"));
        assert_eq!(code.bytes, *payload, "{name}");
        let k = PASS_ORDER.iter().position(|&p| p == code.pass).unwrap();
        added[k] += 1;
    }
    let table: Vec<(Pass, usize)> = PASS_ORDER.into_iter().zip(added).collect();
    // The table, as recorded in CHANGES.md.
    assert_eq!(
        table,
        [
            (Pass::GapRepaired, 2),
            (Pass::Plain, 4),
            (Pass::Inverted, 2),
            (Pass::Halved, 2),
            (Pass::Border, 23),
            (Pass::Timing, 40),
        ]
    );
    for (pass, reads) in table {
        assert!(reads >= 1, "{pass:?} adds no read");
    }
}

/// A pairing URL's length of test text, with a made-up host: `k` varies
/// its fragment.
fn pairing_like(k: usize) -> String {
    let head = "flankr://pair.example.invalid:443/pair#test";
    let alphabet = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut seed = 0x9e37_79b9u32.wrapping_mul(k as u32 + 1);
    let mut s = head.to_string();
    while s.len() < 167 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        s.push(alphabet[seed as usize % alphabet.len()] as char);
    }
    s
}

/// How one synthetic terminal code is drawn and photographed.
#[derive(Clone, Copy, Debug)]
struct TerminalShot {
    /// The share of each text row the `▀` glyph's top band covers; the
    /// rest of the row, line spacing included, takes the cell's
    /// background, the bottom module's colour.
    top: f32,
    /// Keystone: about how much wider the code's bottom edge is than its
    /// top, as a fraction, as a phone held a little below the screen sees
    /// it.
    keystone: f32,
    /// A slight turn, in degrees.
    degrees: f32,
    /// The camera's blur, a Gaussian's sigma in output pixels.
    blur: f32,
    /// Sensor noise, uniform in ±`noise` grey levels.
    noise: u8,
    seed: u32,
}

/// Renders `payload` as Terminal.app draws `flankr pair`'s code (half
/// blocks, two modules per text row, a 4-module light quiet zone, on the
/// terminal's dark background), seen by a camera as `shot` says, at 4
/// pixels per module, cropped to the code and a 2-module margin.
fn terminal_shot(payload: &str, shot: TerminalShot) -> (usize, usize, Vec<u8>) {
    const PX: f32 = 4.0;
    const LIGHT: f32 = 165.0;
    const DARK: f32 = 12.0;
    const BACKGROUND: f32 = 25.0;
    let code = qrcode::QrCode::new(payload.as_bytes()).unwrap();
    let n = code.width();
    let colors = code.to_colors();
    let s = n + 8;
    let rows = s.div_ceil(2) as f32;
    // Layout (u modules, v text rows) at a point of the model, or `None`
    // outside the code's light area.
    let dark_at = |u: f32, v: f32| -> Option<bool> {
        if u < 0.0 || v < 0.0 || u >= s as f32 || v >= rows {
            return None;
        }
        let (row, f) = (v.floor() as usize, v.fract());
        let my = 2 * row + usize::from(f >= shot.top);
        if my >= s {
            return None;
        }
        let mx = u as usize;
        Some(
            (4..4 + n).contains(&mx)
                && (4..4 + n).contains(&my)
                && colors[(my - 4) * n + (mx - 4)] == qrcode::Color::Dark,
        )
    };
    let (cw, ch) = (s as f32 * PX, rows * 2.0 * PX);
    let (sin, cos) = shot.degrees.to_radians().sin_cos();
    // A 2-module margin beyond what the keystone and the turn reach.
    let mx = 2.0 * PX + cw * shot.keystone / 2.0 + sin.abs() * ch / 2.0;
    let margin = 2.0 * PX + sin.abs() * cw / 2.0;
    let (w, h) = (
        (cw + 2.0 * mx).ceil() as usize,
        (ch + 2.0 * margin).ceil() as usize,
    );
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    // Output pixel to layout: undo the turn about the centre, then the
    // keystone, a perspective in which the code's lower part is nearer
    // (wider, and its rows taller).
    let to_layout = |x: f32, y: f32| {
        let (dx, dy) = (x - cx, y - cy);
        let (x, y) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let d = 1.0 + shot.keystone * y / ch;
        let (xl, yl) = (x / d, y / d);
        ((xl + cw / 2.0) / PX, (yl + ch / 2.0) / (2.0 * PX))
    };
    // 4 × 4 samples per pixel.
    let mut grey = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (u, v) = to_layout(
                        x as f32 + (sx as f32 + 0.5) / 4.0,
                        y as f32 + (sy as f32 + 0.5) / 4.0,
                    );
                    sum += match dark_at(u, v) {
                        None => BACKGROUND,
                        Some(true) => DARK,
                        Some(false) => LIGHT,
                    };
                }
            }
            grey[y * w + x] = sum / 16.0;
        }
    }
    // The camera's blur, separable.
    let radius = (3.0 * shot.blur).ceil() as isize;
    let kernel: Vec<f32> = (-radius..=radius)
        .map(|i| (-(i * i) as f32 / (2.0 * shot.blur * shot.blur)).exp())
        .collect();
    let total: f32 = kernel.iter().sum();
    let blur = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.0;
                for (k, &wk) in kernel.iter().enumerate() {
                    let d = k as isize - radius;
                    let (sx, sy) = if horizontal {
                        ((x as isize + d).clamp(0, w as isize - 1) as usize, y)
                    } else {
                        (x, (y as isize + d).clamp(0, h as isize - 1) as usize)
                    };
                    acc += wk * src[sy * w + sx];
                }
                out[y * w + x] = acc / total;
            }
        }
        out
    };
    let grey = blur(&blur(&grey, true), false);
    let mut seed = shot.seed | 1;
    let data = grey
        .iter()
        .map(|&g| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let jitter = (seed % (2 * shot.noise as u32 + 1)) as f32 - shot.noise as f32;
            (g + jitter).round().clamp(0.0, 255.0) as u8
        })
        .collect();
    (w, h, data)
}

/// The ten synthetic terminal shots: their file names, payloads and how
/// each is drawn.
fn terminal_shots() -> Vec<(String, String, TerminalShot)> {
    let shots = [
        (0.42, 0.02, 0.0, 0.9, 6),
        (0.42, 0.04, 0.8, 1.0, 8),
        (0.40, 0.03, -0.6, 0.9, 6),
        (0.44, 0.05, 0.4, 1.1, 8),
        (0.42, 0.03, -1.0, 1.0, 10),
        (0.41, 0.06, 1.2, 0.9, 6),
        (0.43, 0.02, -0.4, 1.2, 8),
        (0.42, 0.04, 0.6, 1.0, 6),
        (0.40, 0.05, -0.8, 1.1, 10),
        (0.44, 0.03, 0.2, 0.9, 8),
    ];
    shots
        .iter()
        .enumerate()
        .map(|(k, &(top, keystone, degrees, blur, noise))| {
            (
                format!("synthetic/terminal{}.png", k + 1),
                pairing_like(k),
                TerminalShot {
                    top,
                    keystone,
                    degrees,
                    blur,
                    noise,
                    seed: 0x5eed + k as u32,
                },
            )
        })
        .collect()
}

/// Writes the synthetic terminal shots into `tests/fixtures/synthetic/`.
/// Run with `--ignored` after changing the renderer, then update the
/// manifest and the tables.
#[test]
#[ignore = "writes the synthetic fixtures"]
fn make_synthetic_terminal_fixtures() {
    std::fs::create_dir_all(fixtures().join("synthetic")).unwrap();
    for (file, payload, shot) in terminal_shots() {
        let (w, h, data) = terminal_shot(&payload, shot);
        image::GrayImage::from_raw(w as u32, h as u32, data)
            .unwrap()
            .save(fixtures().join(&file))
            .unwrap();
    }
}

/// The local `out/` folder: `LIBTEXTCODE_OUT` when set, else `out/` in the
/// repository root.
fn local_out() -> PathBuf {
    std::env::var_os("LIBTEXTCODE_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("out"))
}

/// The real borderless screenshots of 2026-12-05, a local-only check: they
/// encode a private address, so neither they nor their payloads are in the
/// repository. It reads the crops from
/// `out/fixtures/20261205_01_screenshots/made/` and their payloads from
/// `payloads.tsv` beside them (`name<TAB>payload` lines), and checks each
/// reads right at its stored size, in a 960 × 720 frame and turned 10°
/// each way. The originals are in `out/prototype/20261205_01_straightener/
/// screenshots/`. Run with `cargo test -- --ignored real_borderless`.
#[test]
#[ignore = "local only: needs the private screenshots under out/"]
fn real_borderless_screenshots() {
    let dir = local_out().join("fixtures/20261205_01_screenshots/made");
    let Ok(list) = std::fs::read_to_string(dir.join("payloads.tsv")) else {
        eprintln!("no {}: skipped", dir.join("payloads.tsv").display());
        return;
    };
    let mut count = 0;
    for line in list
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let (name, payload) = line.split_once('\t').unwrap();
        let image = image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .to_luma8();
        let stored = Frame {
            width: image.width() as usize,
            height: image.height() as usize,
            data: image.into_raw(),
        };
        let placed = stored.placed(960, 720);
        let (ten, minus_ten) = (placed.rotated(10.0), placed.rotated(-10.0));
        for (how, frame) in [
            ("stored", &stored),
            ("960 × 720", &placed),
            ("10°", &ten),
            ("−10°", &minus_ten),
        ] {
            let scan = frame.scan(ScanOptions::default());
            let code = scan
                .codes
                .first()
                .unwrap_or_else(|| panic!("{name} {how}: no read"));
            // Names only in messages: the payload is private.
            assert!(
                code.bytes == payload.as_bytes(),
                "{name} {how}: wrong bytes"
            );
            assert!(
                [Pass::GapRepaired, Pass::Timing].contains(&code.pass),
                "{name} {how}: {:?}",
                code.pass
            );
            count += 1;
        }
    }
    assert_eq!(count, 40);
}
