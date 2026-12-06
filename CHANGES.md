## 2026-12-05 22:01 EST — the QR reader extraction plan, steps 1 and 2: the public API's details

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decisions 2 to
4, steps 1 and 2. These are small departures from the plan's API sketch,
needed to make it work. Each one only adds to that sketch.

- **`MAX_SIDE`** (16384) is public. It is the limit decision 2 gives for
  `FrameError::Size`, so a caller can check against it.
- **`Detection`** is public, because the public `Decoder` trait returns it.
  It is `#[non_exhaustive]` at the enum level only, so another decoder can
  still build its variants.
- **`Measure::of(corners, modules, width, height)`** is public, as it was
  `pub(crate)` in libmobile. libmobile's controller tests build measures
  with it, and a caller with another decoder's corners can use it too.
- **`LumaStats`** has libmobile's two fields, `mean` and `p_sat`. Its area
  is a plain `(f32, f32, f32, f32)` in frame fractions, as `Measure::bbox`
  is. libmobile's `FracBox` alias and `CENTRE` stay in libmobile with the
  exposure policy.
- **`Pass`**: a code read on the inverted frame is `Inverted`, whether or
  not that frame was gap-repaired. A code read on either halved frame is
  `Halved`. `Timing` and `Border` are added with the straightener (steps 4
  and 5), and so is `ScanOptions::straighten`. `Pass` is
  `#[non_exhaustive]`, so adding them breaks nothing.
- **`Debug`** of `Code` and `Detection` prints a payload as `<N bytes>`,
  never its bytes (decision 1). `Scanner`'s `Debug` shows only its options.

## 2026-12-05 22:09 EST — the QR reader extraction plan, step 3: the screenshots as test images

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decision 8,
its 2026-12-05 21:53 EST amendment, and step 3. These are small departures,
needed to make the step work. The evidence is in `out/fixtures/LOG.md`.

- **The margin is measured from the bright area.** The prototype's locate
  stage (decision 5.1) finds the code by its bright area's edges: the
  border's white cells, or the code's white quiet zone. A margin of two
  modules from the code itself would cut a borderless code's quiet zone and
  lose those edges. So each image is cropped to that bright area plus two
  modules.
- **The margin is filled flat.** In every screenshot the margin held
  terminal text: the shell's command line and prompt, the window's title,
  and the pairing URL printed under the code. Each image keeps its bright
  area and a quarter of a module beyond it. The rest of the margin is one
  flat grey, the median of the pixels it replaces (the terminal's dark
  background). No screenshot is left out.
- **The borderless test images are synthetic.** The 10 real borderless
  screenshots encode a private address in their pairing URLs, so they and
  their payloads stay local, under the gitignored `out/`, and are never
  committed. In their place, `tests/fixtures/synthetic/terminal1.png` to
  `terminal10.png` are drawn by `terminal_shot` in `tests/fixtures.rs` (the
  ignored test `make_synthetic_terminal_fixtures` writes them) as
  Terminal.app draws `flankr pair`'s code:
  - half blocks, two modules per text row;
  - the `▀` top band 0.40 to 0.44 of the row, the rest of the row (line
    spacing included) in the cell's background;
  - a 4-module light quiet zone on the dark terminal background;
  - seen by a camera with a slight perspective (2 to 6 % wider at the
    bottom), a turn of up to 1.2°, a blur of sigma 0.9 to 1.2 px and noise
    of ±6 to ±10 grey levels, at 4 px per module.

  Their payloads are pairing-URL-length test text on the made-up host
  `pair.example.invalid`. The ignored test `real_borderless_screenshots`
  still reads the real ones where they are present: the crops in
  `out/fixtures/20261205_01_screenshots/made/`, with their payloads in
  `payloads.tsv` beside them.
- **Three images are read without the straightener.** Step 3's Done when
  expected 0 of 6 bordered and 0 of 10 without. Those numbers came from rqrr
  alone on the full screenshots. At the fixtures' 4 px per module, the
  scanner as moved in step 2 reads border1 with the standard gap repair,
  and plain rqrr reads synthetic terminal8 and terminal10 with either
  repair. The test records exactly that, with the pass each one is read
  on. (The real borderless screenshots gave new2, new3 and re1 to the
  standard repair, and nothing to plain rqrr.)
- **Names.** The bordered fixtures keep the originals' names under
  `tests/fixtures/screenshots/`. The originals stay where the prototype
  left them, in `out/prototype/20261205_01_straightener/screenshots/`.

## 2026-12-05 22:25 EST — the QR reader extraction plan, step 4: the straightener from the timing patterns

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decision 5 and
step 4. These are small departures, needed to make the step work. The
evidence is in `out/straightener/LOG.md`.

- **"Scaled to 960 wide" is a 960 × 720 frame.** The fixtures are cropped
  to about 4 pixels per module, so scaling one up to 960 wide is not what
  the app's analysis frame shows. On the lead's instruction, step 4's
  analysis-size case places each fixture at its stored scale in a
  960 × 720 frame of its own background. The test reads it that way, at its
  stored size, and in the 960 × 720 frame turned 10° each way.
- **Four quarter turns.** libmobile hands the scanner the sensor's frame,
  not turned upright, so a terminal code can arrive at any quarter turn.
  The straightener tries the located quad at each of the four.
  Wrong turns fail the timing checks or the decode.
- **Locate (decision 5.1).** Each edge is first fitted, trimmed, to its
  raw outermost pixels. The running maximum is used only when fewer than
  60 % of those pixels lie within 2 px of that line, as a border's ticks
  make them. When it is used, the outward shift it gives a sloping edge
  (its window times the slope) is taken back. The edges are taken inside
  the box the four corner pixels span. The running maximum on every edge
  failed on two kinds of frame:
  - turned frames: it lost the thin timing band at −10°;
  - the original re1 to re3: the pairing URL printed under the code
    hangs glyphs off the quiet zone's edge.
- **A bright area over 0.8 of its quad is not a code.** A code's bright
  area fills about 0.6 of it (0.52 to 0.62 in the fixtures), because about
  half its modules are dark. A window of sparse text fills over 0.9.
  Without this check, such a window cost the straightener 7.5 ms trying
  every version and turn.
- **The version check (decision 5.2)** also requires each timing pattern's
  mean spacing within 25 % of its nominal pitch (1 text row, 2 modules).
  It tries only versions whose modules would be at least 1.5 pixels
  across. A decode is accepted only when rqrr's version is the one the
  sampled size gives.
- **The refit (decision 5.4)** fits the homography to the quiet zone's four
  corners as well as the dashes' and ticks' measured centres, and then reads
  the timing patterns again through it. If they no longer pass, or the
  modules don't decode, the coarse grid is sampled as the prototype did.
  On the real borderless screenshots the refit changes no count: 10 of 10
  read from −35° to +35° with or without it.
- **The tests' borderless images are synthetic** (see step 3). All 10 read
  at their stored size (2 of them by plain rqrr, the rest by the
  straightener), in the 960 × 720 frame and turned 10° each way, all by
  the straightener: 10 of 10 where the plan asks 9.
- **Which frame.** The straightener runs on the frame as it is, not
  inverted: `flankr pair` draws its code black on white.

## 2026-12-05 22:34 EST — the QR reader extraction plan, step 5: the straightener from the border

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decisions 5
and 6 and step 5. These are small departures, needed to make the step work.
The evidence is in `out/straightener/LOG.md`.

- **"Scaled to 960 wide" is a 960 × 720 frame,** as for step 4: each
  bordered fixture is read at its stored size, placed at its stored scale
  in a 960 × 720 frame of its own background, and in that frame turned
  10° and 20° each way.
- **The screenshots have the old outer frame; decision 6 does not.** The
  six bordered screenshots were drawn with the 2026-12-05 test's black
  outer frame, which decision 6 drops. The frame is as dark as the
  terminal, so locate finds the same bright area with it or without it,
  and one reader serves both. A synthetic renderer in the tests draws
  decision 6's layout exactly (no outer frame), for four payloads from
  version 1 up at three cell sizes, and one code at each quarter turn; the
  border reads all of them.
- **Any version, not only 53 modules.** The prototype fixed the layout at
  a version 9 code. The border is read for each version whose modules
  would be at least 1.5 pixels across: `(side + 1) / 2` ticks per tick
  row and one dash per text row on each ruler, `side = n + 4`, all evenly
  spaced, the first in its place. A decode is accepted only as the
  version the size gives, as for the timing patterns.
- **The border first, then the timing patterns.** For each located area
  the straightener tries the border at every quarter turn and version, and
  only then the timing patterns. A few samples at the top tick row's two
  corner ticks turn away a frame without a border before any profile is
  read, so the borderless images take no longer than at step 4
  (1.6 to 1.8 ms). A small code inside a border (version 1) can also read
  from its timing patterns; it reads the same payload, and the border
  comes first.
- **The refit (decision 5.4) for the border too:** the homography is
  fitted again to the bright area's corners and the measured ticks and
  dashes, and the border read again through it; failing that, the coarse
  one is sampled.
- **Locate's raw edge tolerance is 1 px, not 2.** A ruler dents its edge by
  one cell in every text row. At 3 pixels per cell, a line fitted between
  the dented and undented pixels lay within 2 px of nearly all of them, so
  the dented edge passed as straight and the corners came out slanted. At
  1 px it fails, and the running maximum is used, as for the ticks. The
  step 4 tests and the 16 originals read as before.
- **`Pass::Border`** is added to the non-exhaustive `Pass`: a code read
  by the straightener from the border.
- **Turned, rqrr reads one first.** With the straightener options of the
  tests, rqrr's own finder detection reads border1 turned 10° before the
  straightener runs, so the fixtures test allows that pass there. The
  straightener's own test reads all six from the border at every size and
  turn.
- **Decision 7 is unchanged,** as instructed: the straightener alone takes
  at most 1.8 ms on any screenshot at 960 × 720; a frame with no code
  still takes 7.6 ms (flat) and 22.9 ms (the noisy window) through every
  pass, nearly all of it in the moved passes.

## 2026-12-06 11:59 EST — the QR reader extraction plan, each pass must improve the odds: the first table

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, its
2026-12-06 11:57 EST amendment ("each pass must improve the odds, in place
of a time limit"), items 1 to 3.

`every_pass_adds_reads` (`tests/fixtures.rs`) reads every image with the
default options and counts each read against the pass that made it.
`Scanner::scan` stops at the first pass that reads, so a pass's reads are
the ones no earlier pass made. The images are:

- each of the 16 screenshots at its stored size, placed in a 960 × 720
  frame, and in that frame turned 10° each way: 64 frames;
- two ordinary printed codes, dark on a light page, which stand for the
  plain pass;
- the same two light on a dark page, which stand for the inverted pass.

| Pass, in order | Reads it adds |
| --- | --- |
| Gap-repaired | 5 (border1, new2, new3 and re1 at stored size; border1 turned 10°) |
| Plain | 2 (the two printed codes) |
| Inverted | 2 (the two light-on-dark codes) |
| Halved | 0 |
| Straightener, from the border | 22 (the bordered screenshots, but for gap-repaired's two) |
| Straightener, from the timing patterns | 37 (the borderless screenshots, but for gap-repaired's three) |

Every one of the 68 images is read, and read right.

**The halved retry adds no read.** The amendment would turn it off by
default. On the lead's instruction it stays on until the owner decides.
The test lists it in `ADDING_NONE_YET`, which exempts it from "at least
one" but still asserts its 0. The retry runs only when a code is found
but not read and has modules of at least 8 pixels. The screenshots have
about 4 pixels per module, so it cannot fire on them, and step 6's photos
are kept at 6 or fewer.

`examples/bench.rs` now prints, as evidence only, what each pass adds
to a frame's time at 960 × 720. It turns the passes on one at a time, in
order: plain, gap repair, inverted, halved, straightener. It no longer
checks a limit. The log is `out/straightener/LOG.md`.

## 2026-12-06 12:02 EST — the QR reader extraction plan, each pass must improve the odds: the halved retry's stand-in

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, its
2026-12-06 11:57 EST amendment, items 2 and 3. This entry follows the
11:59 EST entry, where the halved retry added no read.

On the lead's instruction, the halved retry stays on. It gets a synthetic
image of the kind the amendment lists as examples: one that stands for
what the pass exists for. libmobile's camera plan (20261028_01, 6.1) made
the 2 × 2 retry for a screen seen close up. At 8 pixels per module and
more, the display's pixel grid causes a moiré that the decoder cannot read
through. The step 3 originals showed it: new5 at full size was read by the
halved pass. Only the fixtures' cap of 6 pixels per module hides it.

The stand-in is the one libmobile's own test of the retry uses, now in
`every_pass_adds_reads` too:
- a code at 10 pixels per module, dark on a light page;
- a dark dot at every odd pixel of the light area, as the gaps between a
  display's pixels look close up;
- the code placed on an even pixel, so the pixel grid lines up with the
  modules.

With the code on an odd pixel instead, rqrr finds a grid of about 4
pixels per module. The retry then does not run, and nothing reads it. The
stand-in shows the case the retry is for, not every phase of the grid.

The `ADDING_NONE_YET` exemption is removed: every pass must now add at
least one read. The table, over the same 64 screenshot frames, with the
four synthetic codes of 11:59 EST and two of these:

| Pass, in order | Reads it adds |
| --- | --- |
| Gap-repaired | 5 (border1, new2, new3 and re1 at stored size; border1 turned 10°) |
| Plain | 2 (the two printed codes) |
| Inverted | 2 (the two light-on-dark codes) |
| Halved | 2 (the two screen close-ups) |
| Straightener, from the border | 22 |
| Straightener, from the timing patterns | 37 |

All 70 images are read, and read right.

## 2026-12-06 12:30 EST — the QR reader extraction plan, each pass must improve the odds: the table with synthetic borderless images

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decision 8
and its 2026-12-06 11:57 EST amendment, item 3.

The borderless test images are synthetic because the real ones encode a
private address. The real ones stay local, under `out/`, and are read by
the ignored test `real_borderless_screenshots` (see the step 3 entry).
With them replaced, `every_pass_adds_reads` gives this table over the
same frames (each terminal image at its stored size, in 960 × 720, and
turned ±10°: 64 frames) and the six other synthetic codes:

| Pass, in order | Reads it adds |
| --- | --- |
| Gap-repaired | 2 (border1 at its stored size and turned 10°) |
| Plain | 4 (the two printed codes; synthetic terminal8 and terminal10 at their stored size) |
| Inverted | 2 (the two light-on-dark codes) |
| Halved | 2 (the two screen close-ups) |
| Straightener, from the border | 22 |
| Straightener, from the timing patterns | 38 (the borderless images, except plain's two) |

Every pass adds at least one read, and all 70 images are read right. This
replaces the 11:59 EST and 12:02 EST tables, which counted the real
screenshots.

## 2026-12-06 12:33 EST — the QR reader extraction plan: the history of steps 3 to 5 rebuilt

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, steps 3 to 5.
The commits of steps 3 to 5 were made before any was pushed, and held test
images that encode a private address. They were rebuilt from a78ef75, the
last pushed commit, as fewer commits (the plan's amendments, steps 3 to 5,
the terminal example, the README), so that no commit holds that address.
The addenda above describe the work as it now stands; earlier tables are
left as written and the 12:30 EST one replaces them.

## 2026-12-06 13:06 EST — the QR reader extraction plan: locate order and the new rulers

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, steps 4 and
5, as amended at 2026-12-06 12:56 EST. Routine work under that amendment.

- The straightener locates a code in the amendment's order: the border
  by its tick rows (`src/straighten/ticks.rs`, rows and columns of a
  thresholded frame); without a border, the code's finder patterns
  (`src/straighten/finder.rs`, 1:1:3:1:1 with seams of up to 3 px
  merged, the fourth corner completing the parallelogram), whose grid
  comes from the timing patterns; and the bright area last. `Pass` is
  unchanged: the finder route reports `Pass::Timing`.
- The timing reader places each text row's bottom module from where the
  rows begin (the top-left finder's run down the timing column) rather
  than one dash height below the top band, because Terminal.app draws the
  half block's glyph inside the row, not at its top.
- The border reader reads the new rulers, `█` and `▀` alternating from
  `█`: each pair of rows gives its start and pitch, the `▀` rows where
  the top band lies, and each module is sampled at its own band's centre.
  The first rulers, `▀` in every row, are still read.
- `examples/terminal.rs --border` draws the new rulers.
- `tests/termcapture.rs` reads a TermCapture run named by
  `TERMCAPTURE_RUN` (skipped when unset). Three captures of that run, two
  light windows and one dark, are test images under
  `tests/fixtures/termcapture/`, cropped to the window's text area.

`every_pass_adds_reads` over the same frames and the three captures:

| Pass, in order | Reads it adds |
| --- | --- |
| Gap-repaired | 2 |
| Plain | 4 |
| Inverted | 2 |
| Halved | 2 |
| Straightener, from the border | 23 (22, and the bordered capture) |
| Straightener, from the timing patterns | 40 (38, and the two plain captures) |

This replaces the 12:30 EST table.


## 2026-12-06 14:27 EST — the QR reader extraction plan, decision 8: TermCapture for terminal test images

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decision 8
(test images) and the amendment on rulers that show the line spacing, item 5.
This adds a tool. It changes neither the crate nor the plan.

- **`tools/termcapture/`** is a small macOS app in Swift. It opens
  Terminal.app windows from `.terminal` settings files with exact fonts,
  sizes, line and character spacing, columns and rows. It runs
  `examples/terminal.rs` in each window without a shell, then captures the
  window with ScreenCaptureKit as an 8-bit greyscale PNG carrying only
  `IHDR`, `IDAT` and `IEND`. Light windows take the colours of Terminal's
  Basic profile and dark windows Pro's, read from Terminal's preferences.
  After a run it deletes the profiles Terminal added for its settings
  files.
- **The suite,** `suite.plist`, is 26 pairs, 52 windows in all. Each pair
  is the same case with `--border` and without. It covers Menlo and SF Mono
  at 11 pt (line spacing 1.0, 1.1 and 1.2) and 13 pt (1.0 and 1.2), light
  and dark, plus Menlo 16 at 1.0 light and SF Mono 16 at 1.2 dark. All of
  those use a 171-character pairing-shaped payload on
  `pair.example.invalid`. A short payload is added at 11 pt and 1.0. Both
  payloads are fixed text, because `--pairing` is random.
- **The first paired run,** `out/termcapture/20261206_02_suite`, read in
  all 52 windows with the reader at 439498e. It stays under the gitignored
  `out/`, with its manifest and a `LOG.md` entry (Rule 3.5). Captures
  become fixtures only after the owner's privacy review, cropped and
  re-encoded as decision 8's amendment says.

## 2026-12-06 15:46 EST — the QR reader extraction plan: a camera simulator, and the straightener off axis

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, steps 4 and 5. This is routine work under them, on the owner's request for camera angles of a screen.

- **Test camera.** `tests/common/camera.rs` (test-only) photographs a capture from a camera off axis: yaw, pitch, roll, skew, keystone, distance and off-centre placement, resampled into a 1280 × 720 or 960 × 720 frame with a slight blur, light noise and JPEG at quality 85. It is deterministic.
- **The sweep.** `camera_sweep` (ignored) runs over a TermCapture run. `tests/camera.rs` reads the three committed captures from five moderate views. The evidence is in `out/camera_sim/`.
- **Fourth corner from the finder patterns.** It completes the parallelogram with its sides scaled by the finders' module ratios.
- **Timing refit.** It leaves the unmeasured bottom-right corner out.
- **Far-corner search.** When nothing else reads, the likeliest finder code's far corner is searched for, up to 2 modules each way (40 places).
- **Border around a finder code.** A code found by its finder patterns is read from a border around it when there is one. The border is placed from the code's corners, or from the bright area's corners when they lie within 2 modules of that.
- **The `█` of the new rulers.** It is read as filling its glyph box only. Terminal.app leaves a light gap below it once there is line spacing, so the bottom module is sampled between the `▀`'s end and the box's end.
- **Bright area.** It is located once per frame.

On the sweep, 3740 of 8008 views read before these changes and 4392 after. `every_pass_adds_reads` is unchanged. In `no_wrong_version_or_grid_is_accepted_in_the_screenshots`, a bordered image may now also read from its timing patterns beside its border. The checks on version, side and turn stand.

## 2026-12-06 16:50 EST — the QR drawing plan, step 1: the drawing moved

Plan: `docs/design/20261206_01_QR_DRAWING_PLAN.md`, step 1. Implementation
begins, and the plan is now `In implementation`.

- **The drawing.** flankr's qrcodeurl 0.1.3 (at cf7bdb2) is now
  `libtextcode::draw`, in `src/draw/mod.rs` and `src/draw/png.rs`, behind
  the `draw` feature, which is off by default. `qrcode`, `miniz_oxide` and
  `base64` are optional dependencies, so a build without the feature
  compiles none of them.
- **The API.** It is decision 3's. `terminal_black_on_white` and
  `terminal_bordered` take a `Colors`, which has only `Ansi16` in this
  step; that drawing is byte for byte qrcodeurl's.
- **The tests.** qrcodeurl's tests are now `tests/draw.rs` (it needs
  `draw`), with its four reference drawings in `tests/fixtures/draw/`, and
  `png` 0.18 joins the dev-dependencies. The image-fixture checks in
  `tests/fixtures.rs` skip `tests/fixtures/draw/`, which holds text.
- **A departure, small.** Ported tests that used a made-up tailnet host
  (`m4.tail1a2b3c.ts.net`) now use `pair.example.invalid`, the reserved
  test host of this repository's other tests. No reference drawing used
  that host, so they are unchanged.


## 2026-12-06 16:51 EST — the QR drawing plan, step 2: 256 colours

Plan: `docs/design/20261206_01_QR_DRAWING_PLAN.md`, step 2 (decisions 4
and 5).

- **`Colors::Ansi256`.** A cell whose bottom module is light starts
  `\x1b[38;5;16;48;5;231m`, and one whose bottom module is dark starts
  `\x1b[38;5;231;48;5;16m`. Lines still end with `\x1b[0m`, and the
  glyphs and their order are `Ansi16`'s.
- **`Colors::detect`.** It takes `TERM`, `COLORTERM` and
  `TERM_PROGRAM` from the caller and reads no environment itself.
- **`examples/terminal.rs`.** It is now a thin wrapper over `draw`,
  with `--colors 16|256|auto`, default `auto`; only the example reads
  the environment. It needs the `draw` feature. `--border`,
  `--level` and `--pairing` (reserved test hosts only) stay, with
  their tests. With `--colors 16` its output matches the reference
  drawings byte for byte.
- **Tests.** `tests/draw.rs` gains three tests:
  - one that strips the SGR sequences from `Ansi16` and `Ansi256`
    drawings and compares them;
  - a table test of every `detect` rule, with a case of each that falls
    back to `Ansi16`;
  - one that reads the `Ansi256` drawings back through the terminal
    picture, on light and dark grounds, with and without line spacing.

## 2026-12-06 17:48 EST — the QR drawing plan, step 3: checked in Terminal.app

Plan: `docs/design/20261206_01_QR_DRAWING_PLAN.md`, step 3.
TermCapture run `20261206_03_suite` (in the TermCapture worktree's
`out/termcapture/`): the 26 pairs of `suite.plist`, drawn by
`examples/terminal.rs --colors 256` through a wrapper script, as the
suite's commands take no colour flag of their own.

- All 52 read, through `tests/termcapture.rs`.
- **Light windows (Basic):** the code's white measures 255, as the
  window's own; it was 229 with SGR 107 in run `20261206_02_suite`. Black
  is 0.
- **Dark windows (Pro):** the code's white cell backgrounds measure 217,
  which is 255 at Pro's own background alpha of 0.85 over the black the
  capture composites onto; white `▀` glyphs measure 255. With SGR 107
  they were 195 and 229.
- `tests/camera.rs` passes, with and without the `draw` feature.

## 2026-12-06 17:55 EST — the QR reader extraction plan, step 7 before step 6: 0.1.0, and the S23 in place of the photos

Plan: `docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, steps 6 to 8;
and `docs/design/20261206_01_QR_DRAWING_PLAN.md`, step 4.

A departure, on the owner's instruction, 2026-12-06: "if it passed the
simulated camera let's merge it and test it on the s23". Step 6 (12 camera
photos) is not done before the release. The camera simulator of
`tests/camera.rs` and `camera_sweep` stands for it in the meantime, and
step 8's check on the S23 is the first test with a real camera. Step 6
stays open; its photos are taken when the owner chooses, and a failure
there is recorded here.

- **0.1.0** is tagged `v0.1.0`. It carries the reader and the drawing
  plan's steps 1 to 3 (its step 4). The README has usage for both.
- Step 7's **Done when** (a crate outside the repository depends on it by
  tag and reads a fixture) is met by libmobile at step 8.
