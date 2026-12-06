//! Time per frame at the app's analysis size, pass by pass, as evidence
//! (plan 20261205_01, decision 7 as its 2026-12-06 11:57 EST amendment
//! replaces it): there is no fixed limit, and each pass must instead add
//! reads (the test `every_pass_adds_reads`). One thread, release build.
//!
//! Run with `cargo run --release --example bench`. Each terminal image in
//! `tests/fixtures/` (the bordered screenshots in `screenshots/`, the
//! synthetic borderless codes in `synthetic/`) is centred at its stored
//! scale in a 960 × 720 frame of its own background. The passes are turned on one at a time, in the scanner's
//! order, and each column is the time the pass adds to the frame; once a
//! pass reads the code, the later ones add nothing.

use std::path::Path;
use std::time::Instant;

use libtextcode::{GapRepair, Luma, Pass, ScanOptions, Scanner};

const W: usize = 960;
const H: usize = 720;
/// Runs per measurement; the median is reported.
const RUNS: usize = 15;

/// The median time of `RUNS` scans of `frame`, in milliseconds, and the
/// pass of the code read, if any.
fn time(frame: &[u8], options: ScanOptions) -> (f64, Option<Pass>) {
    let mut scanner = Scanner::new(options);
    let luma = Luma::new(W, H, W, frame).unwrap();
    let mut pass = None;
    let mut times: Vec<f64> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            let scan = scanner.scan(luma);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            pass = scan.codes.first().map(|c| c.pass);
            ms
        })
        .collect();
    times.sort_by(f64::total_cmp);
    (times[RUNS / 2], pass)
}

fn placed(path: &Path) -> Vec<u8> {
    let image = image::open(path).unwrap().to_luma8();
    let (w, h) = (image.width() as usize, image.height() as usize);
    let data = image.into_raw();
    let mut frame = vec![data[0]; W * H];
    let (x0, y0) = ((W - w) / 2, (H - h) / 2);
    for y in 0..h {
        frame[(y0 + y) * W + x0..(y0 + y) * W + x0 + w].copy_from_slice(&data[y * w..(y + 1) * w]);
    }
    frame
}

/// The scanner's options with its passes turned on one at a time, in
/// order: the plain pass alone, then the gap repair, the inverted pass,
/// the halved retry and the straightener.
fn steps() -> [(&'static str, ScanOptions); 5] {
    let plain = ScanOptions {
        gap_repair: GapRepair::Off,
        invert: false,
        retry_halved_px: f32::INFINITY,
        straighten: false,
    };
    let repaired = ScanOptions {
        gap_repair: GapRepair::Standard,
        ..plain
    };
    let inverted = ScanOptions {
        invert: true,
        ..repaired
    };
    let halved = ScanOptions {
        retry_halved_px: ScanOptions::default().retry_halved_px,
        ..inverted
    };
    let straightener = ScanOptions {
        straighten: true,
        ..halved
    };
    assert_eq!(straightener, ScanOptions::default());
    [
        ("plain", plain),
        ("gap repair", repaired),
        ("inverted", inverted),
        ("halved", halved),
        ("straightener", straightener),
    ]
}

/// One frame's row: the time each pass adds, the total, and the pass that
/// read it with every pass on.
fn row(name: &str, frame: &[u8]) -> Option<Pass> {
    let mut previous = 0.0;
    let mut cells = String::new();
    let mut pass = None;
    for (_, options) in steps() {
        let (ms, read) = time(frame, options);
        cells.push_str(&format!(" {:>12.2}", (ms - previous).max(0.0)));
        previous = ms;
        pass = read;
    }
    println!(
        "{name:<14}{cells} {previous:>8.2} {:>12}",
        pass.map_or("nothing".into(), |p| format!("{p:?}"))
    );
    pass
}

fn main() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut paths: Vec<std::path::PathBuf> = ["screenshots", "synthetic"]
        .iter()
        .flat_map(|d| std::fs::read_dir(fixtures.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    paths.sort();

    println!("{W} × {H}, median of {RUNS} runs, ms each pass adds");
    let mut header = format!("{:<14}", "frame");
    for (name, _) in steps() {
        header.push_str(&format!(" {name:>12}"));
    }
    println!("{header} {:>8} {:>12}", "total", "read on");
    for path in &paths {
        let name = path.file_stem().unwrap().to_str().unwrap();
        row(name, &placed(path));
    }

    // Frames with no code, where every pass runs: the terminal's
    // background alone, and with a bright window and some text-like noise
    // on it.
    let flat = vec![26u8; W * H];
    let mut window = flat.clone();
    let mut seed = 0x2545_f491u32;
    for y in 100..600 {
        for x in 200..760 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            window[y * W + x] = if y % 24 < 14 && seed.is_multiple_of(7) {
                40
            } else {
                230
            };
        }
    }
    for (name, frame) in [("no code, flat", &flat), ("no code, window", &window)] {
        assert!(row(name, frame).is_none(), "{name}: read a code");
    }
}
