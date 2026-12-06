//! The images of a TermCapture run (`tools/termcapture`): Terminal.app
//! windows showing a QR code as `flankr pair` prints it, captured with
//! exact, recorded settings. Each must decode to its case's `expected`.
//!
//! The images stay under the gitignored `out/termcapture/`, so the test
//! reads a run directory named by `TERMCAPTURE_RUN`, for example
//! `TERMCAPTURE_RUN=out/termcapture/20261206_01_suite cargo test --test
//! termcapture`, and skips with a message when it is unset.

use std::path::PathBuf;

use libtextcode::{GapRepair, Luma, ScanOptions, Scanner};

/// One `[[case]]` of the run's `manifest.toml`; only what the test needs.
#[derive(Debug, Default)]
struct Case {
    name: String,
    file: String,
    expected: String,
}

/// The manifest, read by hand: `[[case]]` tables of `key = value` lines,
/// values being basic strings without escapes, `true`, `false` or numbers.
fn manifest(text: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[case]]" {
            cases.push(Case::default());
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .unwrap_or_else(|| panic!("manifest line {}: {line}", n + 1));
        let case = cases
            .last_mut()
            .unwrap_or_else(|| panic!("manifest line {}: outside [[case]]", n + 1));
        let string = || {
            let s = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or_else(|| panic!("manifest line {}: not a string", n + 1));
            assert!(!s.contains(['"', '\\']), "manifest line {}: escapes", n + 1);
            s.to_string()
        };
        match key {
            "name" => case.name = string(),
            "file" => case.file = string(),
            "expected" => case.expected = string(),
            _ => {}
        }
    }
    cases
}

#[test]
fn every_capture_decodes_to_its_payload() {
    let Some(run) = std::env::var_os("TERMCAPTURE_RUN") else {
        eprintln!("skipped: set TERMCAPTURE_RUN to a TermCapture run directory");
        return;
    };
    let mut run = PathBuf::from(run);
    if run.is_relative() {
        run = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(run);
    }
    let text = std::fs::read_to_string(run.join("manifest.toml"))
        .unwrap_or_else(|e| panic!("{}: {e}", run.join("manifest.toml").display()));
    let cases = manifest(&text);
    assert!(!cases.is_empty(), "no cases in the manifest");

    let mut failed = Vec::new();
    for case in &cases {
        let image = image::open(run.join(&case.file))
            .unwrap_or_else(|e| panic!("{}: {e}", case.file))
            .to_luma8();
        let (w, h) = (image.width() as usize, image.height() as usize);
        let frame = || Luma::new(w, h, w, image.as_raw()).unwrap();
        // The default scan first, then the terminal's gap repair.
        let read = [GapRepair::Standard, GapRepair::Terminal]
            .into_iter()
            .find_map(|gap_repair| {
                let options = ScanOptions {
                    gap_repair,
                    ..ScanOptions::default()
                };
                let scan = Scanner::new(options).scan(frame());
                scan.codes.into_iter().next().map(|c| (gap_repair, c))
            });
        match read {
            Some((gap_repair, code)) if code.bytes == case.expected.as_bytes() => {
                eprintln!("{}: read, {gap_repair:?}, {:?}", case.name, code.pass);
            }
            Some(_) => failed.push(format!("{}: read a different payload", case.name)),
            None => failed.push(format!("{}: nothing read", case.name)),
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} captures failed:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}
