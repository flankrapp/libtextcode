---
title: Drawing QR codes in libtextcode, sans-IO, with true black and white in terminals
date: 2026-12-06
status: In implementation
covers:
  - "Moving flankr's qrcodeurl crate (the QR matrix, the terminal drawings
    plain and bordered, PNG, data URLs and inline image escapes) into
    libtextcode as a `draw` module behind a Cargo feature, returning bytes
    and strings and doing no I/O"
  - "Terminal drawings in the 256-colour palette's fixed black (16) and
    white (231, #FFFFFF) where the terminal supports it, decided from
    values the caller passes in"
  - "flankr, libflankr and flankr-companion moving onto libtextcode's
    drawing, and qrcodeurl's removal"
  - "Not covered: a code format of our own (a later plan in this
    repository); binary-mode pairing payloads"
sources:
  - "The owner, 2026-12-06: \"why is it printing the qr on gray background?\"; \"move the output code including qrcodeurl into libtextcode\"; \"sans-IO\"; \"yes, on supported terminals use 256-color mode with 0xffffff for white\""
  - "qrcodeurl 0.1.3 in flankr at cf7bdb2 (tag qrcodeurl-v0.1.3): crates/qrcodeurl/src/lib.rs, src/png.rs, tests/roundtrip.rs and tests/fixtures/"
  - "TermCapture run 20261206_02_suite: SGR 107's bright white measured 229 (#E5E5E5) in Terminal.app's Basic profile, against the window's 255"
related:
  - "docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md (In implementation): its decision 6 says libtextcode reads the border but does not draw it, and its covers leave out what a terminal program prints; this plan replaces both, and its step 7 (release 0.1.0) carries this plan's steps 1 to 3"
  - "flankr: src/pair.rs (flankr pair), crates/libflankr and crates/flankr-companion (qrcodeurl as a dev-dependency only)"
---

# Drawing QR codes in libtextcode

## 1. Why

`flankr pair` draws its terminal code with qrcodeurl, a crate in flankr's
workspace. libtextcode reads those codes, and the two must agree on every
byte of the bordered drawing: today a test in qrcodeurl compares its
output with libtextcode's `examples/terminal.rs`. Keeping the drawing in
the reader's own crate makes one copy of it, tested against the reader.

The drawing also has a fault. It uses SGR 30/97 and 40/107, the
terminal's own black and bright white, which each profile sets for
itself. Terminal.app's default bright white is #E5E5E5, so the code is
black on light grey. The 256-colour palette's indices 16 (#000000) and
231 (#FFFFFF) are fixed and not themed, and Terminal.app, iTerm2 and most
terminals support them.

## 2. Decisions

1. **Sans-IO.** The `draw` module returns `String` and `Vec<u8>`. It does
   not print, write files or read the environment. Where it needs to know
   the terminal, the caller passes the values in (decision 4).
2. **Behind a feature.** `draw`, off by default. It brings `qrcode` 0.14
   (without default features), `miniz_oxide` 0.8 (`with-alloc`) and
   `base64` 0.22 as optional dependencies. A reader-only user, such as
   libmobile, builds without them.
3. **What moves**, from qrcodeurl 0.1.3, with the same names, fields and
   behaviour unless decision 4 says otherwise:

   ```rust
   // libtextcode::draw
   pub enum Ecc { L, M (default), Q, H }
   #[non_exhaustive] pub struct Png { pub scale: u32, pub quiet_zone: u32 }
   impl Png { pub fn new(scale: u32, quiet_zone: u32) -> Result<Png, Error>; } // Default: 8, 4
   pub enum Terminal { LightOnDark (default), DarkOnLight }
   pub enum Inline { Kitty, Iterm2 }
   #[non_exhaustive] pub enum Error { TooLong { len: usize, ecc: Ecc }, BadSize, Unencodable }
   pub struct Qr { /* qrcode::QrCode */ }
   impl Qr {
       pub fn new(text: &str) -> Result<Qr, Error>;
       pub fn with_ecc(text: &str, ecc: Ecc) -> Result<Qr, Error>;
       pub fn version(&self) -> u8;
       pub fn modules(&self) -> usize;
       pub fn is_dark(&self, x: usize, y: usize) -> bool;
       pub fn png_side(&self, png: Png) -> u32;
       pub fn png(&self, png: Png) -> Vec<u8>;
       pub fn data_url(&self, png: Png) -> String;
       pub fn base64url(&self, png: Png) -> String;
       pub fn terminal(&self, style: Terminal) -> String;
       pub fn terminal_black_on_white(&self, colors: Colors) -> String; // takes Colors (decision 4)
       pub fn terminal_bordered(&self, colors: Colors) -> String;       // takes Colors (decision 4)
       pub fn inline(&self, png: Png, protocol: Inline) -> String;
   }
   pub fn png(text: &str) -> Result<Vec<u8>, Error>;
   pub fn data_url(text: &str) -> Result<String, Error>;
   pub fn terminal(text: &str) -> Result<String, Error>;
   ```

   `terminal` (the theme's own colours, for a terminal that cannot be told
   colours) is unchanged and takes no `Colors`.
4. **Colours.**

   ```rust
   #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
   pub enum Colors {
       /// SGR 30/97 and 40/107: the terminal's own black and bright white.
       #[default]
       Ansi16,
       /// SGR 38;5;16 / 38;5;231 and 48;5;16 / 48;5;231: #000000 and #FFFFFF.
       Ansi256,
   }
   impl Colors {
       /// From the caller's environment values; it reads none itself.
       pub fn detect(term: Option<&str>, colorterm: Option<&str>, term_program: Option<&str>) -> Colors;
   }
   ```

   `detect` gives `Ansi256` when any of these holds, and `Ansi16`
   otherwise:
   - `term` contains `256color` or `direct`;
   - `colorterm` is `truecolor` or `24bit`;
   - `term_program` is `Apple_Terminal`, `iTerm.app`, `WezTerm`,
     `ghostty` or `vscode`.

   With `Ansi16` the drawings are byte for byte qrcodeurl 0.1.3's. With
   `Ansi256` only the colour sequences differ: a cell whose bottom module is
   light starts `\x1b[38;5;16;48;5;231m`, one whose bottom module is dark
   `\x1b[38;5;231;48;5;16m`, lines still end with `\x1b[0m`, and the
   glyphs and their order are the same.
5. **The reference drawing is the library.** `examples/terminal.rs` becomes
   a thin wrapper over `draw`, with `--colors 16|256|auto` (`auto` reads
   `TERM`, `COLORTERM` and `TERM_PROGRAM` in the example and passes them to
   `Colors::detect`; the default is `auto`). TermCapture runs it as now.
6. **qrcodeurl is removed from flankr** once libtextcode 0.1.0 is public.
   It has no users outside flankr's workspace. flankr depends on
   libtextcode by git tag with the `draw` feature. libflankr and
   flankr-companion use qrcodeurl only as a dev-dependency, so their move
   changes no public API and bumps no version of theirs.
7. **The daemon's colours.** `flankr pair` calls
   `Colors::detect` with its own `TERM`, `COLORTERM` and `TERM_PROGRAM`,
   and prints `terminal_bordered` in those colours.

## 3. Steps

1. **The drawing moved.** Decisions 2 and 3, with `Colors::Ansi16` only:
   `src/draw/mod.rs` and `src/draw/png.rs`, and qrcodeurl's tests and
   fixtures ported to `tests/draw.rs` and `tests/fixtures/draw/`.
   **Done when:** the ported tests pass with `--features draw`;
   `cargo build` without the feature does not build `qrcode`,
   `miniz_oxide` or `base64`; and the four fixtures from qrcodeurl 0.1.3
   (`bordered_m_184.txt`, `bordered_m_136.txt`, `bordered_m_short.txt`,
   `plain_m_184.txt`) are matched byte for byte.
2. **256 colours.** Decision 4, and decision 5's example. **Done when:**
   `Ansi256` drawings differ from `Ansi16` ones only in their colour
   sequences (a test strips the SGR sequences from both and compares);
   a table test covers every rule of `detect` and a case of each that
   falls back to `Ansi16`; and the bordered `Ansi256` drawing reads back
   through the tests' terminal picture on light and dark grounds.
3. **Checked in Terminal.app.** A TermCapture run of the 26 pairs with
   `--colors 256`. **Done when:** all 52 read; in the light windows the
   code's white measures 255 (against 229 before); the dark windows'
   white is recorded in `CHANGES.md` (Pro draws cell backgrounds at its
   own 0.85 alpha); and `tests/camera.rs` still passes.
4. **Into 0.1.0.** The reader plan's step 7 releases this with the
   reader, the `draw` feature listed in the `VERSIONS.md` entry and in the
   README's usage. **Done when:** the release's tag builds with and
   without `draw`.
5. **flankr on libtextcode.** In flankr's own commits, after 0.1.0 is
   public on both remotes:
   - the root crate depends on libtextcode by tag with `draw`, and
     `flankr pair` follows decision 7;
   - libflankr's and flankr-companion's dev-dependencies move to it;
   - `crates/qrcodeurl` leaves the workspace and the tree, and the
     workspace `Cargo.toml` and `Cargo.lock` follow;
   - the daemon goes to 0.12.6 (the next patch under its hold) with an
     `UPDATES.md` entry such as "the pairing code is pure black on white";
   - `CHANGES.md` records that qrcodeurl's history ends at the commit
     before its removal, so it can be recovered from there.

   **Done when:** flankr's, libflankr's and flankr-companion's gates pass;
   no `qrcodeurl` remains in any `Cargo.toml` or `Cargo.lock`; and a
   TermCapture capture of `flankr pair` with a test address in a Basic
   window reads, with its white at 255.

## 4. Open questions

1. **Kitty and iTerm2 inline images**: whether `flankr pair` should use
   them where the terminal speaks them (a PNG needs no line spacing). Not
   decided here; the functions move either way.

## Amendment — 2026-12-06 16:45 EST: approved

The owner, 2026-12-06: "yes, approve the QR drawing plan". The plan is
approved as written. Its status stays `Draft` until the commit that starts
step 1, which sets `In implementation` (Rule 1.5).

## Amendment — 2026-12-06 16:50 EST: implementation begins

Implementation starts with step 1, in the commit that adds this
amendment. The status is now `In implementation`, and the document is
now immutable: it changes from here only on the owner's explicit
instruction (Rule 1.5).
