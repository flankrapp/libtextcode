//! The committed Terminal.app captures, photographed by the test camera
//! (`tests/common/camera.rs`) from a few moderate angles: each must still
//! read to its payload. The sweep over a whole TermCapture run, and the
//! limits it finds, are in `src/straighten/sweep.rs`.

mod common;

use common::camera::{Screen, moderate_views, photograph};
use libtextcode::{GapRepair, Luma, ScanOptions, Scanner};

/// The captures under `tests/fixtures/termcapture/` and their payload.
const CAPTURES: [&str; 3] = [
    "menlo-11-lh11-light-plain-pairing",
    "menlo-13-lh10-light-border-pairing",
    "sfmono-13-lh12-dark-plain-pairing",
];
const PAYLOAD: &str = "flankr://pair.example.invalid:443/pair#flankr13jbnd9HZHdJ94w7DgrkgvN5gzkvdpFSwFEX373hzLXyoEkHQLoFKz1rERzH5VKUr77KeB2TdZ5ccoUReG2QbVvTGvbcEjfrcPNfDMzPm7diQrySSs9vd7AucG2wvQ";

/// The default scan, then the terminal's gap repair: the first code read.
fn scan(w: usize, h: usize, grey: &[u8]) -> Option<libtextcode::Code> {
    [GapRepair::Standard, GapRepair::Terminal]
        .into_iter()
        .find_map(|gap_repair| {
            let options = ScanOptions {
                gap_repair,
                ..ScanOptions::default()
            };
            let frame = Luma::new(w, h, w, grey).unwrap();
            Scanner::new(options).scan(frame).codes.into_iter().next()
        })
}

#[test]
fn committed_captures_read_from_moderate_angles() {
    let mut failed = Vec::new();
    for name in CAPTURES {
        let path = format!(
            "{}/tests/fixtures/termcapture/{name}.png",
            env!("CARGO_MANIFEST_DIR")
        );
        let image = image::open(&path).unwrap().to_luma8();
        let (w, h) = (image.width() as usize, image.height() as usize);
        let clean = scan(w, h, image.as_raw()).expect("the capture reads as it is");
        assert_eq!(clean.bytes, PAYLOAD.as_bytes(), "{name}");
        let screen = Screen {
            width: w,
            height: h,
            grey: image.as_raw(),
            code: clean.corners,
        };
        for (view, camera) in moderate_views() {
            for seed in [1, 2] {
                let photo = photograph(&screen, &camera, seed);
                match scan(photo.width, photo.height, &photo.grey) {
                    Some(code) if code.bytes == PAYLOAD.as_bytes() => {}
                    Some(_) => failed.push(format!("{name}, {view}, seed {seed}: wrong payload")),
                    None => failed.push(format!("{name}, {view}, seed {seed}: nothing read")),
                }
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
