//! The camera sweep: every capture of a TermCapture run, photographed by
//! the test camera (`tests/common/camera.rs`) along each axis of its
//! geometry alone, on an angle × distance grid and in combinations, then
//! scanned. An experiment, ignored by default:
//!
//! ```text
//! TERMCAPTURE_RUN=<run> CAMERA_SIM_OUT=<dir> \
//!     cargo test --release --lib camera_sweep -- --ignored --nocapture
//! ```
//!
//! It prints Markdown tables (and writes them, with sample frames, to
//! `CAMERA_SIM_OUT` when set): reads per level, bordered against plain and
//! light against dark, the passes that read, and for each miss how far
//! the straightener got ([`super::diagnose`]).

#[allow(clippy::duplicate_mod)]
#[path = "../../tests/common/camera.rs"]
mod camera;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use camera::{Camera, Photo, Screen, photograph};

use crate::{GapRepair, Luma, Pass, ScanOptions, Scanner};

/// One `[[case]]` of the run's manifest: what the sweep groups by.
#[derive(Debug, Default, Clone)]
struct Case {
    name: String,
    file: String,
    expected: String,
    pair: String,
    border: bool,
    dark: bool,
    font_size: String,
    line_spacing: String,
}

fn manifest(text: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line == "[[case]]" {
            cases.push(Case::default());
            continue;
        }
        let (Some(case), Some((key, value))) = (cases.last_mut(), line.split_once(" = ")) else {
            continue;
        };
        let s = value.trim_matches('"').to_string();
        match key {
            "name" => case.name = s,
            "file" => case.file = s,
            "expected" => case.expected = s,
            "pair" => case.pair = s,
            "border" => case.border = s == "true",
            "dark" => case.dark = s == "true",
            "font_size" => case.font_size = s,
            "line_spacing" => case.line_spacing = s,
            _ => {}
        }
    }
    cases
}

/// The default scan, then the terminal's gap repair: the first code read.
fn scan(frame: Luma<'_>) -> Option<crate::Code> {
    [GapRepair::Standard, GapRepair::Terminal]
        .into_iter()
        .find_map(|gap_repair| {
            let options = ScanOptions {
                gap_repair,
                ..ScanOptions::default()
            };
            Scanner::new(options).scan(frame).codes.into_iter().next()
        })
}

/// A case, its image, and its code's corners and side read clean.
type Capture = (Case, image::GrayImage, [(f32, f32); 4], usize);

/// What one photograph gave.
#[derive(Clone, Debug)]
enum Outcome {
    Read(Pass, f32),
    Wrong(f32),
    /// Nothing read; how far the straightener got.
    Missed(&'static str, f32),
}

/// One axis's settings: a level's label and the cameras tried at it.
type Axis = (&'static str, Vec<(String, Vec<Camera>)>);

fn axes() -> Vec<Axis> {
    let base = Camera::default();
    let signed = |levels: &[f32], f: &dyn Fn(f32) -> Camera| -> Vec<(String, Vec<Camera>)> {
        levels
            .iter()
            .map(|&a| {
                let cams = if a == 0.0 {
                    vec![f(0.0)]
                } else {
                    vec![f(a), f(-a)]
                };
                (format!("{a}"), cams)
            })
            .collect()
    };
    let angles = [0.0, 10.0, 20.0, 30.0, 35.0, 40.0, 45.0];
    let mut out: Vec<Axis> = vec![
        (
            "yaw (°, ±)",
            signed(&angles, &|a| Camera { yaw: a, ..base }),
        ),
        (
            "pitch (°, ±)",
            signed(&angles, &|a| Camera { pitch: a, ..base }),
        ),
        (
            "roll (°, ±)",
            signed(&[0.0, 10.0, 20.0, 30.0], &|a| Camera { roll: a, ..base }),
        ),
        (
            "yaw and pitch together (°, ±)",
            signed(&angles, &|a| Camera {
                yaw: a,
                pitch: a,
                ..base
            }),
        ),
        (
            "skew along x (°, ±)",
            signed(&[0.0, 5.0, 10.0, 15.0, 20.0, 30.0], &|a| Camera {
                skew_x: a,
                ..base
            }),
        ),
        (
            "skew along y (°, ±)",
            signed(&[0.0, 5.0, 10.0, 15.0, 20.0, 30.0], &|a| Camera {
                skew_y: a,
                ..base
            }),
        ),
        (
            "keystone (±)",
            signed(&[0.0, 0.1, 0.2, 0.3, 0.4], &|k| Camera {
                keystone: k,
                ..base
            }),
        ),
        (
            "code width, fraction of the frame",
            [0.6, 0.5, 0.4, 0.3, 0.25, 0.2, 0.15, 0.12, 0.1]
                .iter()
                .map(|&c| {
                    (
                        format!("{c}"),
                        vec![Camera {
                            coverage: c,
                            ..base
                        }],
                    )
                })
                .collect(),
        ),
        (
            "off centre (fraction of the frame, x and y)",
            [(0.0, 0.0), (0.1, 0.05), (0.2, 0.1), (0.3, 0.1)]
                .iter()
                .map(|&(x, y)| {
                    (
                        format!("{x}, {y}"),
                        vec![
                            Camera {
                                off_centre: (x, y),
                                ..base
                            },
                            Camera {
                                off_centre: (-x, -y),
                                ..base
                            },
                        ],
                    )
                })
                .collect(),
        ),
        (
            "frame",
            [(1280, 720), (960, 720)]
                .iter()
                .map(|&f| {
                    (
                        format!("{} × {}", f.0, f.1),
                        vec![Camera { frame: f, ..base }],
                    )
                })
                .collect(),
        ),
    ];
    // Angle × distance: yaw a and pitch a / 2, at each code width.
    let mut grid = Vec::new();
    for a in [0.0f32, 15.0, 30.0, 40.0, 45.0] {
        for c in [0.6f32, 0.4, 0.25, 0.15, 0.1] {
            let cam = |s: f32| Camera {
                yaw: s * a,
                pitch: s * a / 2.0,
                coverage: c,
                ..base
            };
            grid.push((format!("{a}° / {c}"), vec![cam(1.0), cam(-1.0)]));
        }
    }
    out.push(("angle × width (yaw a, pitch a/2; code width)", grid));
    out.push(("combined", combined()));
    out
}

/// The combined views, each with its signs flipped too.
fn combined() -> Vec<(String, Vec<Camera>)> {
    let base = Camera::default();
    let mild = Camera {
        yaw: 15.0,
        pitch: 10.0,
        roll: 5.0,
        coverage: 0.35,
        ..base
    };
    let moderate = Camera {
        yaw: 25.0,
        pitch: 20.0,
        roll: 10.0,
        skew_x: 5.0,
        coverage: 0.25,
        off_centre: (0.1, 0.05),
        ..base
    };
    let steep = Camera {
        yaw: 35.0,
        pitch: 30.0,
        roll: 20.0,
        skew_x: 10.0,
        keystone: 0.2,
        coverage: 0.2,
        off_centre: (0.15, 0.1),
        ..base
    };
    let extreme = Camera {
        frame: (960, 720),
        yaw: 45.0,
        pitch: 45.0,
        roll: 30.0,
        skew_x: 15.0,
        coverage: 0.15,
        ..base
    };
    let flip = |c: Camera| Camera {
        yaw: -c.yaw,
        pitch: -c.pitch,
        roll: -c.roll,
        skew_x: -c.skew_x,
        keystone: -c.keystone,
        off_centre: (-c.off_centre.0, -c.off_centre.1),
        ..c
    };
    [
        ("mild", mild),
        ("moderate", moderate),
        ("steep", steep),
        ("extreme", extreme),
    ]
    .into_iter()
    .map(|(name, c)| (name.to_string(), vec![c, flip(c)]))
    .collect()
}

fn group(c: &Case) -> usize {
    (!c.border as usize) * 2 + c.dark as usize
}

const GROUPS: [&str; 4] = [
    "bordered light",
    "bordered dark",
    "plain light",
    "plain dark",
];

#[test]
#[ignore = "an experiment over a local TermCapture run"]
fn camera_sweep() {
    let Some(run) = std::env::var_os("TERMCAPTURE_RUN") else {
        eprintln!("skipped: set TERMCAPTURE_RUN");
        return;
    };
    let run = PathBuf::from(run);
    let out_dir = std::env::var_os("CAMERA_SIM_OUT").map(PathBuf::from);
    let cases = manifest(&std::fs::read_to_string(run.join("manifest.toml")).unwrap());
    // SWEEP_AXES: only the axes whose names contain one of these words.
    let only: Option<Vec<String>> = std::env::var("SWEEP_AXES")
        .ok()
        .map(|v| v.split(',').map(str::to_string).collect());
    let axes: Vec<Axis> = axes()
        .into_iter()
        .filter(|(name, _)| {
            only.as_ref()
                .is_none_or(|o| o.iter().any(|w| name.contains(w.as_str())))
        })
        .collect();

    // Each case's grey levels and its code's corners and side, clean.
    let images: Vec<Capture> = cases
        .iter()
        .map(|c| {
            let img = image::open(run.join(&c.file)).unwrap().to_luma8();
            let (w, h) = (img.width() as usize, img.height() as usize);
            let code = scan(Luma::new(w, h, w, img.as_raw()).unwrap())
                .unwrap_or_else(|| panic!("{} does not read clean", c.name));
            assert_eq!(code.bytes, c.expected.as_bytes(), "{}", c.name);
            let n = 17 + 4 * code.version as usize;
            (c.clone(), img, code.corners, n)
        })
        .collect();

    // results[axis][level] = (case index, outcome) for every camera.
    type Results = Vec<Vec<Vec<(usize, Outcome)>>>;
    let shoot = |i: usize, cam: &Camera, seed: u64| -> (Outcome, Photo) {
        let (case, img, corners, n) = &images[i];
        let screen = Screen {
            width: img.width() as usize,
            height: img.height() as usize,
            grey: img.as_raw(),
            code: *corners,
        };
        let photo = photograph(&screen, cam, seed);
        let frame = || Luma::new(photo.width, photo.height, photo.width, &photo.grey).unwrap();
        let start = std::time::Instant::now();
        let read = scan(frame());
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        let outcome = match read {
            Some(code) if code.bytes == case.expected.as_bytes() => Outcome::Read(code.pass, ms),
            Some(_) => Outcome::Wrong(ms),
            None => Outcome::Missed(super::diagnose(&frame(), &photo.code, *n), ms),
        };
        (outcome, photo)
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let per_case: Vec<Results> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|t| {
                let (axes, shoot, images) = (&axes, &shoot, &images);
                s.spawn(move || {
                    let mut mine: Vec<Results> = Vec::new();
                    for i in (t..images.len()).step_by(threads) {
                        let r: Results = axes
                            .iter()
                            .map(|(_, levels)| {
                                levels
                                    .iter()
                                    .map(|(_, cams)| {
                                        cams.iter()
                                            .enumerate()
                                            .map(|(k, cam)| (i, shoot(i, cam, 7 + k as u64).0))
                                            .collect()
                                    })
                                    .collect()
                            })
                            .collect();
                        mine.push(r);
                    }
                    mine
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    // Merge the cases' results.
    let mut results: Results = axes
        .iter()
        .map(|(_, levels)| levels.iter().map(|_| Vec::new()).collect())
        .collect();
    for r in per_case {
        for (a, levels) in r.into_iter().enumerate() {
            for (l, outcomes) in levels.into_iter().enumerate() {
                results[a][l].extend(outcomes);
            }
        }
    }

    let mut md = String::new();
    let _ = writeln!(
        md,
        "{} captures ({} pairs), each view scanned with the default options, then the terminal gap repair.\n",
        images.len(),
        images.len() / 2
    );
    for ((axis, levels), res) in axes.iter().zip(&results) {
        let _ = writeln!(md, "### {axis}\n");
        let _ = writeln!(
            md,
            "| Level | {} | All | Border only / plain only (pairs) | Read by | Misses: how far the straightener got | Scan ms, median / max |",
            GROUPS.join(" | ")
        );
        let _ = writeln!(md, "|{}", "---|".repeat(10));
        for ((label, _), outcomes) in levels.iter().zip(res) {
            let mut read = [0usize; 4];
            let mut total = [0usize; 4];
            let mut passes: BTreeMap<String, usize> = BTreeMap::new();
            let mut misses: BTreeMap<String, usize> = BTreeMap::new();
            // pair -> camera k -> (bordered read, plain read)
            let mut pairs: BTreeMap<(String, usize), [bool; 2]> = BTreeMap::new();
            let mut k_of: BTreeMap<usize, usize> = BTreeMap::new();
            let mut times: Vec<f32> = Vec::new();
            for (i, o) in outcomes {
                times.push(match o {
                    Outcome::Read(_, t) | Outcome::Wrong(t) | Outcome::Missed(_, t) => *t,
                });
                let case = &images[*i].0;
                let g = group(case);
                total[g] += 1;
                let k = k_of.entry(*i).or_insert(0);
                let ok = matches!(o, Outcome::Read(..));
                pairs.entry((case.pair.clone(), *k)).or_default()[(!case.border) as usize] = ok;
                *k += 1;
                match o {
                    Outcome::Read(p, _) => {
                        read[g] += 1;
                        *passes.entry(format!("{p:?}")).or_default() += 1;
                    }
                    Outcome::Wrong(_) => *misses.entry("wrong payload".into()).or_default() += 1,
                    Outcome::Missed(why, _) => *misses.entry(why.to_string()).or_default() += 1,
                }
            }
            let cells: Vec<String> = (0..4)
                .map(|g| format!("{}/{}", read[g], total[g]))
                .collect();
            let border_only = pairs.values().filter(|p| p[0] && !p[1]).count();
            let plain_only = pairs.values().filter(|p| !p[0] && p[1]).count();
            let fmt = |m: &BTreeMap<_, usize>| {
                m.iter()
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            times.sort_by(f32::total_cmp);
            let _ = writeln!(
                md,
                "| {label} | {} | {}/{} | {border_only} / {plain_only} | {} | {} | {:.0} / {:.0} |",
                cells.join(" | "),
                read.iter().sum::<usize>(),
                total.iter().sum::<usize>(),
                fmt(&passes),
                fmt(&misses),
                times[times.len() / 2],
                times[times.len() - 1]
            );
        }
        let _ = writeln!(md);
    }

    // The combined views by font size and line spacing.
    let combined_axis = axes.len() - 1;
    if axes[combined_axis].0 != "combined" {
        println!("{md}");
        return;
    }
    let _ = writeln!(md, "### combined, by font size and line spacing\n");
    let _ = writeln!(md, "| View | Font size | Line spacing | Bordered | Plain |");
    let _ = writeln!(md, "|---|---|---|---|---|");
    for ((label, _), outcomes) in axes[combined_axis].1.iter().zip(&results[combined_axis]) {
        let mut by: BTreeMap<(String, String), [(usize, usize); 2]> = BTreeMap::new();
        for (i, o) in outcomes {
            let c = &images[*i].0;
            let e = &mut by
                .entry((c.font_size.clone(), c.line_spacing.clone()))
                .or_default()[(!c.border) as usize];
            e.1 += 1;
            e.0 += matches!(o, Outcome::Read(..)) as usize;
        }
        for ((size, spacing), [b, p]) in by {
            let _ = writeln!(
                md,
                "| {label} | {size} | {spacing} | {}/{} | {}/{} |",
                b.0, b.1, p.0, p.1
            );
        }
    }
    println!("{md}");

    if let Some(dir) = out_dir {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sweep.md"), &md).unwrap();
        save_samples(&dir, &images, &shoot);
    }
}

/// A few frames per combined view: one bordered light and one plain dark
/// capture, as PNG.
fn save_samples(
    dir: &Path,
    images: &[Capture],
    shoot: &dyn Fn(usize, &Camera, u64) -> (Outcome, Photo),
) {
    let pick = |border: bool, dark: bool| {
        images
            .iter()
            .position(|(c, ..)| c.border == border && c.dark == dark && c.font_size == "13.0")
            .unwrap_or(0)
    };
    for i in [pick(true, false), pick(false, true)] {
        for (view, cams) in combined() {
            let (outcome, photo) = shoot(i, &cams[0], 7);
            let name = format!("{view}-{}.png", images[i].0.name);
            image::GrayImage::from_raw(photo.width as u32, photo.height as u32, photo.grey)
                .unwrap()
                .save(dir.join(&name))
                .unwrap();
            println!("{name}: {outcome:?}");
        }
    }
}
