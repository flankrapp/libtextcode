---
title: The QR reader as libtextcode, sans-IO, with a straightener for codes drawn in a terminal
date: 2026-12-05
status: In implementation
covers:
  - "Moving libmobile's QR reader (`src/camera/qr/scan.rs`: frames,
    decoders, gap repair, inverted and halved passes, measures) into a new
    crate, libtextcode, that takes raw greyscale pixels and nothing else"
  - "A straightener that reads QR codes drawn with half-block characters
    in a terminal and photographed off a screen, where the rows come out
    uneven: from QR's own timing patterns, and from an optional
    calibration border"
  - "Test images from real screens, with their expected payloads"
  - "libmobile's camera reading QR codes through libtextcode, with its
    public API unchanged"
  - "Not covered: a code format of our own (a second plan in this
    repository); what a terminal program prints; camera control (zoom,
    exposure, focus), which stays in libmobile; apps moving onto the
    libmobile release"
sources:
  - "The owner, 2026-12-05: \"let's plan to extract the QR reader/corrector from libmorph as libtextcode sans-IO (so it handles raw bitmap data only), we'll also add our own format (I'm going to discuss this with Gemini also) in second plan in that repo\"; earlier: \"QR from an image works reliably, I'm trying to make pairing work from the terminal without a special terminal (like kitty) and without needing extra resizing\""
  - "libmobile at 586a1c6 (v0.5.7): src/camera/qr.rs, src/camera/qr/scan.rs, src/camera/qr/control.rs"
  - "The straightener prototype of 2026-12-05 (scratch, not in any repository): locate, border, timing-pattern fallback and sampling, about 1,100 lines; its results are recorded in section 4"
  - "Screenshots of the S23's scanner pointed at a terminal QR in Terminal.app over Screen Sharing, 2026-12-05 20:49 to 21:07 EST: 6 with a calibration border, 10 without"
related:
  - "libmobile docs/design/20261028_01_CAMERA_CAPTURE_AND_QR_PLAN.md (In implementation): the camera and the QR scanning whose reader moves here"
  - "A second plan in this repository, not yet written: a code format of our own"
---

# The QR reader as libtextcode

## 1. Why

A QR code shown as an image reads reliably on the phone. A QR code that a
command-line program draws in a terminal with Unicode half blocks (`▀`,
two modules per character cell) does not, in a terminal such as macOS
Terminal.app with no inline images. Such a terminal draws a block glyph
inside the font's box and adds line spacing above and below it. Whatever
the cell's background, one edge of each cell has the wrong colour. The
two halves of each text row come out at uneven heights (the top band is
about 0.42 of the row pitch, not 0.5), and the finder patterns are
deformed. Measured on 16 screenshots of the S23's scanner, 2026-12-05:

| Decoder | Without a border (10) | With a calibration border (6) |
| --- | --- | --- |
| rqrr 0.11, as libmobile uses it | 0 | 0 |
| rxing 0.7 (ZXing), try harder | 0 | 0 |
| Apple Vision | 2 | 4 |
| The straightener prototype | 10 | 6 |

The prototype knows the grid exactly, from the code's timing patterns or
from the border. It samples each module at the centre of its band, and
hands the bits to rqrr's decoder without finder detection.

The reader lives inside libmobile's camera code today, where only an
Android camera can use it. As a sans-IO crate over raw pixels, it can be
tested on stored images on any machine, and used by any app, camera or
file. The second plan's format of our own will sit beside it.

## 2. Decisions

1. **Sans-IO.** libtextcode takes frames of 8-bit luma and returns what it
   found. It never opens a camera, file or socket, starts a thread, reads
   a clock, sleeps or logs, and no output of it contains a payload except
   the decoded bytes it returns. Timing, logging and repeat suppression
   stay with the caller.
2. **The frame.** A borrowed view, so a camera's Y plane is read in place:

   ```rust
   /// 8-bit luma, 0 black to 255 white, row by row; `stride` ≥ `width`
   /// bytes per row.
   #[derive(Clone, Copy, Debug)]
   pub struct Luma<'a> { width: usize, height: usize, stride: usize, data: &'a [u8] }
   impl<'a> Luma<'a> {
       /// `FrameError::Size` if width or height is 0 or over 16384;
       /// `FrameError::Stride` if stride < width; `FrameError::Short`
       /// if data is shorter than (height − 1) × stride + width.
       pub fn new(width: usize, height: usize, stride: usize, data: &'a [u8]) -> Result<Self, FrameError>;
       pub fn width(&self) -> usize;
       pub fn height(&self) -> usize;
       pub fn at(&self, x: usize, y: usize) -> u8;
   }
   #[non_exhaustive]
   pub enum FrameError { Size, Stride, Short }
   ```

   Owned working copies (`Frame`: halved, inverted, gap-repaired) are
   internal.
3. **What moves, and what stays.** From libmobile's `scan.rs` at 586a1c6:
   - **Moves:** the frame operations (halved, inverted, the gap repair
     with its constants), `Detection`, the `Decoder` trait and its rqrr
     implementation, `Measure`, `Luma` (as `LumaStats`), `Target`,
     `Read` (as `Code`), `Scan`, and `analyse` (as `Scanner::scan`), with
     their tests.
   - **Stays in libmobile:** the camera worker; `control.rs` (zoom,
     exposure, focus); `Dedup`, which reads a clock; `QrOptions`,
     `QrMode`, `QrCode` and the other public types; `turn_point` and
     orientation; the analysis rate and the decode-budget log; and the
     exposure policy (`QR_SAT_*`, `overexposed`). Policy takes its
     numbers as parameters: `LumaStats::of(frame, area, saturated_at)`.
4. **The scanner's API.**

   ```rust
   pub struct Scanner { /* a Box<dyn Decoder>, ScanOptions */ }
   impl Scanner {
       pub fn new(options: ScanOptions) -> Scanner;  // rqrr
       pub fn with_decoder(decoder: Box<dyn Decoder>, options: ScanOptions) -> Scanner;
       pub fn scan(&mut self, frame: Luma<'_>) -> Scan;
   }
   #[derive(Clone, Copy, Debug)]
   pub struct ScanOptions {
       pub gap_repair: GapRepair,       // Off, Standard (default), Terminal
       pub invert: bool,                // default true: the 0.5.7 inverted pass
       pub straighten: bool,            // default true
       pub retry_halved_px: f32,        // default 8.0, libmobile's QR_RETRY_MODULE_PX
   }
   pub struct Scan { pub width: usize, pub height: usize, pub codes: Vec<Code>, pub target: Target }
   pub struct Code { pub bytes: Vec<u8>, pub corners: [(f32, f32); 4], pub version: u8, pub pass: Pass }
   #[non_exhaustive] pub enum Pass { Plain, GapRepaired, Inverted, Halved, Timing, Border }
   #[non_exhaustive] pub enum Target { Decoded(Measure), Found(Measure), Missed }
   pub struct Measure { pub module_px: f32, pub offset: (f32, f32), pub half: (f32, f32), pub bbox: (f32, f32, f32, f32) }
   pub trait Decoder: Send { fn detect(&mut self, frame: &Luma<'_>) -> Vec<Detection>; }
   ```

   The pass order is libmobile 0.5.7's (gap-repaired, plain, inverted,
   halved), then the straightener, only when nothing has decoded.
   `Decoder` is public so that another decoder (rxing, a platform's) can
   be plugged in; it is the same seam libmobile has today, not a test
   hook.
5. **The straightener** (module `straighten`), as the prototype built it:
   1. **Locate:** an Otsu threshold, the largest bright, roughly square
      blob, and its four edges fitted as lines. Each edge keeps the
      outermost pixel per scan line, takes a running maximum across gaps
      and drops outliers. The corners are where the lines meet, giving a
      homography in cell units. This may run on the frame halved.
   2. **The grid:** from either of two sources.
      - **The timing patterns**, with no border needed. QR's timing column
        6 shows a dark top and a light bottom in every text row between
        the finders, when the quiet zone is even. Timing row 6 shows
        alternating modules. For each version, the right one shows
        exactly (N − 15) / 2 dashes and ticks, evenly spaced (within 25% of
        their mean spacing), and must then decode.
      - **The calibration border** (decision 6), when it is there: the
        rulers give each row and the ticks each column.
   3. **Sample:** each module where its column line meets its row line,
      at the centre of its band. Bits are thresholded by one Otsu
      threshold over the samples, and given to rqrr's `SimpleGrid` and
      `Grid::decode`, without its finder detection.
   4. **Refit:** the homography is fitted again from the measured centres
      of the dashes and ticks, before sampling. The prototype lacked this;
      it fell off between 20° and 30° of rotation.
6. **The calibration border**, as a layout a renderer may draw around a
   half-height QR code. libtextcode reads it but does not draw it.
   Outside the code's quiet zone, in character cells:
   - a ruler column on the left and the right: `▀` in every text row,
     black foreground on a white background;
   - a tick row at the top and the bottom: cells alternating black and
     white backgrounds, starting black at the first column inside the
     rulers;
   - one blank line, the terminal's own background, above and below, so
     no prompt text touches the code.

   The black outer frame of the 2026-12-05 test is dropped: it merged
   with the dark terminal and did nothing. A white one would hide the
   ticks.
7. **Numbers it must meet.** On the Mac mini (M4), one thread, release
   build, at 960 × 720, the app's analysis size: the straightener takes at
   most 10 ms per frame (the prototype took about 6), and a frame with no
   code at most 15 ms through every pass. The S23 has a 40 ms budget per
   frame.
8. **Test images** (`tests/fixtures/`):
   - **Screenshots:** the 16 of 2026-12-05, cropped to the code and its
     border only, with no terminal text, as 8-bit greyscale PNG. The
     scanner's corner brackets are masked where they cross the code.
   - **Camera photos** (step 6).
   - **A manifest,** `tests/fixtures/manifest.toml`, listing each image
     with its payload and source.

   The payloads are either test text, or pairing strings that carry only
   public keys, addresses and the offer of an expired run, so no secret is
   published.
9. **libmobile on libtextcode.** libmobile's `scan.rs` becomes an adapter:
   - the camera's Y plane becomes a `Luma` with its row stride, no copy;
   - a `Scan` becomes what `control.rs` and the worker take today;
   - `terminal_qr_compatibility` turns on `GapRepair::Terminal`, with the
     straightener on in every mode.

   libmobile's public API does not change. Its release is a patch, a fix
   as 0.5.7 was. libmobile's camera plan (20261028_01) is frozen, so the
   move is recorded in libmobile's `CHANGES.md`, naming this plan.
10. **Licence and source.** MIT OR Apache-2.0, as libmobile. rqrr brings
    `(MIT OR Apache-2.0) AND ISC` (the ISC part from quirc), stated in the
    README. The moved code is copied from libmobile at 586a1c6, named in
    the commit; its history stays in libmobile.

## 3. Steps

1. **The crate.** `Cargo.toml` (edition 2024, rqrr 0.11 without default
   features), `Luma` and `FrameError`, and the frame operations with tests.
   **Done when:** a frame with a stride larger than its width reads the
   same as its packed copy, and each `FrameError` is returned for its case.
2. **The scanner moved.** Decisions 3 and 4, without the straightener;
   libmobile's scan tests ported. **Done when:** the ported tests pass,
   and on every synthetic frame of those tests `Scanner::scan` gives the
   same codes and target as libmobile 0.5.7's `analyse`.
3. **The test images.** Decision 8, screenshots only, with a test that
   records the baseline. **Done when:** with `straighten: false`, the test
   asserts exactly what is read today (0 of 6 bordered, 0 of 10 without),
   so any change shows.
4. **The straightener from the timing patterns.** Decision 5 with the
   timing source and the refit. **Done when:** 10 of 10 borderless images
   decode at full size and scaled to 960 wide; 9 of 10 still decode
   rotated 10°; no wrong version is accepted; and an example,
   `examples/bench.rs`, prints a time per frame within decision 7.
5. **The straightener from the border.** Decisions 5 and 6. **Done when:**
   6 of 6 bordered images decode at full size, scaled to 960 wide, and
   rotated 10° and 20°.
6. **Camera photos.** The owner takes 12 photos with the phone's own camera
   app of a terminal QR, with and without the border. They cover three
   distances and both straight-on and about 15° off, on Terminal.app
   directly and over Screen Sharing. Each is scaled to 960 wide and added
   to the fixtures. **Done when:** at least 10 of the 12 decode, and the
   ones that fail are listed in `CHANGES.md` with the stage they fail at.
7. **Release 0.1.0.** README usage, the `VERSIONS.md` entry, tag
   `v0.1.0`. **Done when:** a crate outside the repository depends on it
   by tag and reads a fixture.
8. **libmobile on libtextcode.** Decision 9, in libmobile's own commits,
   and its release. **Done when:**
   - libmobile's tests pass;
   - `aarch64-linux-android` builds with `camera-qr`;
   - on the S23, the companion app built with libmobile patched to this
     release (a local `[patch]`, not committed) reads `flankr pair`'s
     terminal code in Terminal.app over Screen Sharing.

## 4. Open questions

1. **Where it is published:** public under `tmzt/libtextcode` and
   mirrored at `flankrapp/libtextcode`, as libhardline is?
2. **Whether the border stays.** The timing patterns alone read all 10
   borderless images. The border reads better rotated: 6 of 6 at 10°,
   against 7 of 10 without one before the refit. Decide after step 5.
3. **Step 8's version:** libmobile 0.5.8, a patch like 0.5.7, or 0.6.0
   because the reader now reads codes it missed? 0.5.7 was a patch on
   the owner's word.

## Amendment — 2026-12-05 21:53 EST: approved; the open questions answered; camera photos in the repository

The owner, 2026-12-05: "yes to all of those, if we include camera shots in
the repository they need to be stripped and converted to jpeg or png at the
smallest reasonable resolution". The plan is approved. It stays `Draft`
until its first implementing commit (Rule 1.5).

This amendment replaces section 4, "Open questions", with these answers:

1. **Publication.** libtextcode is public at `github.com/tmzt/libtextcode`
   and mirrored at `github.com/flankrapp/libtextcode`, pushed to both ref
   for ref.
2. **The border.** Whether the calibration border stays is decided after
   step 5, from its results, and recorded as an amendment.
3. **libmobile's version at step 8:** 0.5.8, a patch, as 0.5.7 was.

It adds to decision 8 and step 6. A camera photo goes into
`tests/fixtures/` only in this form:

- **Stripped:** re-encoded from its pixels alone, so no EXIF, GPS, maker
  notes, ICC profile, XMP or thumbnail is carried over. A test,
  `fixtures_carry_no_metadata`, checks that every fixture holds only the
  image chunks or segments it needs: for PNG `IHDR`, `IDAT` and `IEND`;
  for JPEG no `APPn` segment other than a bare JFIF `APP0`.
- **Small:** cropped to the code and its border with a margin of two
  modules, and scaled down to the smallest size that still decodes. That
  is about 4 pixels per module, and never more than 6, so a version 9 code
  is at most about 400 pixels on a side.
- **8-bit greyscale,** PNG when the image is a clean screenshot and JPEG
  (quality 85) when it is a camera photo, whichever is smaller for the
  same decode result.
- **The originals stay out of the repository,** under the gitignored
  `out/`, with the same file names.

The screenshots of decision 8 follow the same rules.

## Amendment — 2026-12-05 21:57 EST: implementation begins

Implementation has started with step 1, the crate (`Cargo.toml`, `Luma`,
`FrameError` and the frame operations), in the commit that carries this
amendment. The status is now `In implementation`, and this document is
immutable: it changes only on the owner's explicit instruction (Rule 1.5).
Departures are recorded in `CHANGES.md`, naming this plan and the step.

## Amendment — 2026-12-06 11:57 EST: each pass must improve the odds, in place of a time limit

The owner, 2026-12-05: "the fixed limit isn't that important if the rounds
actually improve the odds or getting a valid code", then "yes" to this
amendment. At step 4 a frame with no code took up to 22.6 ms through every
pass on the Mac mini, against decision 7's 15. About 20 ms of that is the
passes moved unchanged from libmobile 0.5.7; the straightener adds at most
1.8 ms.

This amendment replaces decision 7, and the words "and an example,
`examples/bench.rs`, prints a time per frame within decision 7" in step
4's **Done when**:

1. **No fixed time limit.** `examples/bench.rs` records each pass's time
   per frame as evidence (Rule 3.5), not as a check. The S23's 40 ms
   budget per frame stays libmobile's to manage.
2. **Each pass must improve the odds.** Over every test image, the
   screenshots now and the camera photos of step 6 when they are added,
   each pass in the order must read at least one code that no earlier pass
   reads. Synthetic images count for what they stand for: a light-on-dark
   code for the inverted pass, an ordinary printed code for the plain
   pass. A pass that adds no read is turned off by default in
   `ScanOptions`, and a caller can still turn it on.
3. **The test.** `every_pass_adds_reads` runs the images through the passes
   in order and asserts each pass's added reads. Each change to the passes,
   or to the images, records the resulting table in `CHANGES.md`.

Step 4's other **Done when** conditions stand. Step 6's **Done when** also
requires `every_pass_adds_reads` to pass with the photos added.

## Amendment — 2026-12-06 12:33 EST: the calibration border is not drawn

The 21:53 EST amendment left the border's future to be decided after step
5. The owner's rule, 2026-12-06: "draw the border if it's helping in our
test set, otherwise we should move on to the native format".

The measurement after step 5 (the ignored test `border_experiment`; the
evidence is in `out/straightener/20261206_02_border_value/`): the same
code drawn with and without the border, 3 sizes, 3 to 5 px per cell, top
bands 0.36 to 0.5, sharp and blurred, turned 0°, ±10° and ±20° (150
cases). Drawn with the border, 146 read; drawn without it, 150. The border
read none that the drawing without it missed.

This amendment adds to decisions 5 and 6:

1. **Programs that draw a terminal code draw it without the border,** with
   the 4-module quiet zone that QR's timing patterns need (decision 5.2).
2. **The reader for the border stays** (`Pass::Border`, decision 6), as
   written and tested, for codes already drawn with one. It costs a frame
   with no border only its two-tick check.
3. **Next is a code format of our own,** in the second plan of this
   repository, as the owner said.

## Amendment — 2026-12-06 12:56 EST: rulers that show the line spacing, and the border found by its pattern

The owner, 2026-12-06, after TermCapture's first run of 24 real
Terminal.app windows (`out/termcapture/20261206_01_suite/` in the
TermCapture worktree): "should we change it to a pattern two on, then one
on one off in sequence? that would allow us to see the line-spacing
clearly", and "yes" to this amendment. Before that: "if the timing data is
available that should drive the straightener, not just merging blocks",
the timing data being the border's alternating blocks.

What the run showed: every window with a dark background read (12 of 12),
and only 1 of 12 with a light one. Locate (decision 5.1) looks for a bright
square, and on a light window the code's quiet zone merges with the
window, so nothing is found. The windows also show a light seam between
text rows even at line spacing 1.0: Terminal draws the line spacing in the
window's background, not the cell's.

This amendment replaces the ruler item of decision 6 and item 1 of
decision 5, and adds to decision 5.2, step 5 and the 12:33 EST amendment:

1. **The side rulers** (replacing decision 6's first item): down the left
   and right ruler columns the text rows alternate a full block `█` and
   an upper half block `▀`, starting with `█` on the first row below the
   top tick row, black foreground on a white background. Read as modules
   from the top, the rulers run dark, dark, dark, light, repeating every
   two text rows, and end wherever the code ends.
   - In a `█` row the whole cell is dark, so a light line in it, or
     between it and the next row's dark top half, is the terminal's line
     spacing, and its position and height are measured directly.
   - In a `▀` row the dark part is the top band, so the share of the row
     the terminal gives each half (about 0.42 for the top in the
     2026-12-05 screenshots) is measured directly.
   The tick rows at the top and the bottom are unchanged: across a row a
   terminal draws cells edge to edge, so one cell on and one off is right
   there. The blank line above and below is unchanged.
2. **Locate** (replacing decision 5.1's bright square as the first
   method), in this order:
   1. **the border**, found by its own pattern: runs alternating dark and
      light at a steady pitch along all four sides, which show on a light
      or a dark background alike; its four lines are fitted from them;
   2. **without a border, the finder patterns**: the three 1:1:3:1:1
      squares, tolerating seams and uneven bands, with the fourth corner
      fitted, giving the homography and the version estimate;
   3. **the bright square**, as decision 5.1 describes, as the last resort.
3. **The grid from the border** (adding to decision 5.2): each pair of
   text rows gives its pitch, its top band and its seam from the rulers,
   and each column its position from the ticks. Every module is sampled
   at the centre of its own band, as measured. Gap repair is not used by
   the straightener; it stays a pre-pass for rqrr's own detector.
4. **The old rulers** (`▀` in every row, as in the 6 bordered test images)
   are still read.
5. **Whether the border is drawn** (replacing item 1 of the 12:33 EST
   amendment, which was decided on synthetic images only): decided on
   real captures. TermCapture captures the same payloads with the new
   border and without one, in light and dark windows. The owner's rule,
   "draw the border if it's helping in our test set", decides it, and the
   result is recorded in a later amendment. Until then no program is told
   to draw it or not to. Items 2 and 3 of that amendment stand.
6. **`examples/terminal.rs`** draws the new rulers with `--border`.
7. **Step 5's Done when**, in addition: every case of a TermCapture run
   reads, with the new border and without, light and dark, at line
   spacing 1.0, 1.1 and 1.2; and the 6 bordered test images still read.

## Amendment — 2026-12-06 16:05 EST: the border with mixed rulers is drawn

The owner, 2026-12-06: "yes, draw the mixed border", after the camera
sweep below. This records the decision item 5 of the 12:56 EST amendment
left to real captures, and replaces item 1 of the 12:33 EST amendment.

The evidence:
- **TermCapture's paired run** (`out/termcapture/20261206_02_suite` in the
  TermCapture worktree): 26 pairs in real Terminal.app windows, the same
  case with the `█`/`▀` border and without, light and dark, Menlo and SF
  Mono at 11 to 16 pt, line spacing 1.0 to 1.2. Seen straight on, all 52
  read, so the border made no difference.
- **The camera sweep** (`out/camera_sim/20261206_03_geometry_sweep_final/`):
  those 52 captures seen from 8008 camera positions (angle, roll, skew,
  keystone, distance, placement). Of the pairs where only one side read,
  223 read only with the border and 129 only without. The border wins
  most where the code is small and seen off axis: at 30° with the code
  15 % of the frame wide, 20 to 1.

Decided:
1. **Programs that draw a terminal code for a camera draw the calibration
   border** of decision 6 with the side rulers of the 12:56 EST amendment
   (`█` and `▀` alternating, `█` first), the tick rows above and below,
   and a blank line beyond each. `examples/terminal.rs --border` is the
   reference drawing.
2. **The quiet zone inside the border stays at 2 modules**, as decision 6
   and the reference drawing have it.
3. Items 2 and 3 of the 12:33 EST amendment stand: the reader still reads
   codes without a border, and a code format of our own is the second plan
   of this repository.

## Amendment — 2026-12-06 16:45 EST: drawing moves to the QR drawing plan

The owner approved `docs/design/20261206_01_QR_DRAWING_PLAN.md` on
2026-12-06, after agreeing that it would be named here. That plan replaces
two pieces of text in this plan:
- decision 6's "libtextcode reads it but does not draw it": libtextcode
  now draws the border too, in its `draw` feature;
- the covers' "Not covered: … what a terminal program prints": what a
  terminal program prints is drawn by libtextcode and printed by that
  program.

The 16:05 EST amendment's "`examples/terminal.rs --border` is the
reference drawing" becomes the library's `Qr::terminal_bordered`, which
the example wraps (that plan's decision 5). Step 7 (release 0.1.0) carries
that plan's steps 1 to 3, as its step 4 says. The second plan of this
repository is that plan; the code format of our own is a later one.
