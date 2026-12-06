//! Drawing QR codes: a string as a QR code, rendered as terminal text, a
//! 1-bit grayscale PNG, a `data:` URL, base64url, or an inline kitty or
//! iTerm2 image. Behind the `draw` feature.
//!
//! This is flankr's qrcodeurl 0.1.3, moved here so that the drawing and
//! the reader live in one crate (docs/design/20261206_01_QR_DRAWING_PLAN.md).
//!
//! The text is encoded in byte mode at the level asked for (M by default),
//! with the 4-module quiet zone ISO/IEC 18004 requires. It is sans-IO: it
//! returns strings and bytes, prints and writes nothing, and reads no
//! environment; where it must know the terminal, the caller says
//! ([`Colors`]). Nothing is logged, and no error or `Debug` output contains
//! the text, which may be a secret.

mod png;

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use qrcode::render::unicode::Dense1x2;
use qrcode::types::QrError;
use qrcode::{Color, EcLevel, QrCode, Version};

/// The quiet zone of the terminal rendering, in modules.
const TERMINAL_QUIET_ZONE: u32 = 4;

/// What [`Colors::Ansi16`] sets for a cell whose bottom module is light:
/// SGR 30 (black foreground) and SGR 107 (bright white background). Plain
/// SGR, not 24-bit colour, so every terminal draws it.
const BLACK_ON_WHITE: &str = "\x1b[30;107m";

/// What [`Colors::Ansi16`] sets for a cell whose bottom module is dark: SGR
/// 97 (bright white foreground) and SGR 40 (black background).
const WHITE_ON_BLACK: &str = "\x1b[97;40m";

/// What [`Qr::terminal_black_on_white`] ends each line with: SGR 0, so the
/// colours never carry past the code.
const RESET: &str = "\x1b[0m";

/// The quiet zone inside [`Qr::terminal_bordered`]'s border, in modules.
const TERMINAL_BORDER_QUIET_ZONE: usize = 2;

/// What [`Colors::Ansi256`] sets for a cell whose bottom module is light:
/// the 256-colour palette's fixed black (16, #000000) in the foreground and
/// white (231, #FFFFFF) in the background, which no theme changes.
const BLACK_ON_WHITE_256: &str = "\x1b[38;5;16;48;5;231m";

/// What [`Colors::Ansi256`] sets for a cell whose bottom module is dark.
const WHITE_ON_BLACK_256: &str = "\x1b[38;5;231;48;5;16m";

/// Which colours the terminal drawings set for black and white.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Colors {
    /// SGR 30/97 and 40/107: the terminal's own black and bright white.
    #[default]
    Ansi16,
    /// SGR 38;5;16 / 38;5;231 and 48;5;16 / 48;5;231: #000000 and #FFFFFF.
    Ansi256,
}

/// `TERM_PROGRAM` values of terminals known to draw the 256-colour palette.
const TERM_PROGRAMS_256: [&str; 5] = [
    "Apple_Terminal",
    "iTerm.app",
    "WezTerm",
    "ghostty",
    "vscode",
];

impl Colors {
    /// From the caller's environment values; it reads none itself.
    ///
    /// [`Colors::Ansi256`] when `term` contains `256color` or `direct`,
    /// `colorterm` is `truecolor` or `24bit`, or `term_program` is
    /// `Apple_Terminal`, `iTerm.app`, `WezTerm`, `ghostty` or `vscode`;
    /// [`Colors::Ansi16`] otherwise.
    pub fn detect(
        term: Option<&str>,
        colorterm: Option<&str>,
        term_program: Option<&str>,
    ) -> Colors {
        let term = term.is_some_and(|t| t.contains("256color") || t.contains("direct"));
        let colorterm = colorterm.is_some_and(|c| c == "truecolor" || c == "24bit");
        let program = term_program.is_some_and(|p| TERM_PROGRAMS_256.contains(&p));
        if term || colorterm || program {
            Colors::Ansi256
        } else {
            Colors::Ansi16
        }
    }

    /// The sequences for a cell whose bottom module is light and one whose
    /// bottom module is dark.
    fn cells(self) -> (&'static str, &'static str) {
        match self {
            Colors::Ansi16 => (BLACK_ON_WHITE, WHITE_ON_BLACK),
            Colors::Ansi256 => (BLACK_ON_WHITE_256, WHITE_ON_BLACK_256),
        }
    }
}

/// One terminal cell: the SGR sequence for its colours, and its character.
type Cell = (&'static str, char);

/// Joins `cells` into a line, setting the colours only where they change,
/// and ends it with [`RESET`].
fn sgr_line(cells: Vec<Cell>) -> String {
    let mut line = String::new();
    let mut colours = None;
    for (sgr, c) in cells {
        if colours != Some(sgr) {
            line.push_str(sgr);
            colours = Some(sgr);
        }
        line.push(c);
    }
    line.push_str(RESET);
    line
}

/// The kitty graphics protocol's largest chunk of base64.
const KITTY_CHUNK: usize = 4096;

/// The error correction level: L 7 %, M 15 %, Q 25 %, H 30 %.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ecc {
    L,
    #[default]
    M,
    Q,
    H,
}

impl From<Ecc> for EcLevel {
    fn from(ecc: Ecc) -> EcLevel {
        match ecc {
            Ecc::L => EcLevel::L,
            Ecc::M => EcLevel::M,
            Ecc::Q => EcLevel::Q,
            Ecc::H => EcLevel::H,
        }
    }
}

/// How a PNG is laid out: pixels per module and the quiet zone in modules.
/// The side is `(modules + 2 × quiet_zone) × scale` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Png {
    pub scale: u32,
    pub quiet_zone: u32,
}

impl Png {
    /// `scale` in 1..=32 and `quiet_zone` in 0..=16, else [`Error::BadSize`].
    pub fn new(scale: u32, quiet_zone: u32) -> Result<Png, Error> {
        if !(1..=32).contains(&scale) || quiet_zone > 16 {
            return Err(Error::BadSize);
        }
        Ok(Png { scale, quiet_zone })
    }
}

impl Default for Png {
    /// 8 pixels per module, a 4-module quiet zone.
    fn default() -> Self {
        Png {
            scale: 8,
            quiet_zone: 4,
        }
    }
}

/// Which way round the terminal rendering's colours are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Terminal {
    /// Dark modules drawn as spaces on a light-drawn background: for a dark
    /// terminal.
    #[default]
    LightOnDark,
    DarkOnLight,
}

/// Which inline image protocol a terminal speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inline {
    /// The kitty graphics protocol (kitty, Ghostty, WezTerm, and herdr with
    /// `kitty_graphics` on).
    Kitty,
    /// iTerm2's `OSC 1337 File=` (iTerm2, WezTerm).
    Iterm2,
}

/// Why a code could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The text is longer than a version 40 code holds at this level.
    TooLong { len: usize, ecc: Ecc },
    /// [`Png::new`] was given a scale or quiet zone out of range.
    BadSize,
    /// Any other encoding error (not expected for byte input).
    Unencodable,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::TooLong { len, ecc } => write!(
                f,
                "{len} bytes is too long for a QR code at error correction level {ecc:?}"
            ),
            Error::BadSize => f.write_str("a PNG scale must be 1 to 32 and a quiet zone 0 to 16"),
            Error::Unencodable => f.write_str("the text cannot be encoded as a QR code"),
        }
    }
}

impl std::error::Error for Error {}

/// An encoded QR code.
pub struct Qr {
    code: QrCode,
    version: u8,
}

impl fmt::Debug for Qr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Qr")
            .field("version", &self.version)
            .field("modules", &self.modules())
            .finish()
    }
}

impl Qr {
    /// `text` at error correction level M.
    pub fn new(text: &str) -> Result<Qr, Error> {
        Qr::with_ecc(text, Ecc::M)
    }

    pub fn with_ecc(text: &str, ecc: Ecc) -> Result<Qr, Error> {
        let code = QrCode::with_error_correction_level(text.as_bytes(), ecc.into()).map_err(
            |e| match e {
                QrError::DataTooLong => Error::TooLong {
                    len: text.len(),
                    ecc,
                },
                _ => Error::Unencodable,
            },
        )?;
        let version = match code.version() {
            Version::Normal(v) | Version::Micro(v) => u8::try_from(v).unwrap_or(0),
        };
        Ok(Qr { code, version })
    }

    /// The version, 1 to 40.
    pub fn version(&self) -> u8 {
        self.version
    }

    /// The side in modules, without the quiet zone.
    pub fn modules(&self) -> usize {
        self.code.width()
    }

    /// Whether the module at `(x, y)` is dark; outside the code, false.
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.modules() && y < self.modules() && self.code[(x, y)] == Color::Dark
    }

    /// The side of the PNG in pixels.
    pub fn png_side(&self, png: Png) -> u32 {
        (self.modules() as u32 + 2 * png.quiet_zone) * png.scale
    }

    /// A 1-bit grayscale PNG.
    pub fn png(&self, png: Png) -> Vec<u8> {
        let offset = png.quiet_zone * png.scale;
        png::encode(self.png_side(png), |x, y| {
            let module = |p: u32| p.checked_sub(offset).map(|p| (p / png.scale) as usize);
            match (module(x), module(y)) {
                (Some(mx), Some(my)) => self.is_dark(mx, my),
                _ => false,
            }
        })
    }

    /// `data:image/png;base64,` and the PNG in standard base64, padded
    /// (RFC 2397).
    pub fn data_url(&self, png: Png) -> String {
        format!("data:image/png;base64,{}", STANDARD.encode(self.png(png)))
    }

    /// The PNG in URL-safe base64 without padding, for carrying inside
    /// another URL.
    pub fn base64url(&self, png: Png) -> String {
        URL_SAFE_NO_PAD.encode(self.png(png))
    }

    /// Unicode half blocks, two modules per character cell, with a 4-module
    /// quiet zone.
    pub fn terminal(&self, style: Terminal) -> String {
        let mut renderer = self.code.render::<Dense1x2>();
        renderer.quiet_zone(TERMINAL_QUIET_ZONE > 0);
        if style == Terminal::LightOnDark {
            renderer
                .dark_color(Dense1x2::Light)
                .light_color(Dense1x2::Dark);
        }
        renderer.build()
    }

    /// Unicode half blocks, two modules per character cell, with a 4-module
    /// quiet zone, in colours of its own: black and white in `colors`,
    /// whatever the terminal's theme. Each cell's background is its bottom module and
    /// an upper half block `▀` in the foreground its top one (a space where
    /// they match), so every pixel of the cell, the line spacing a terminal
    /// adds below the glyph included, belongs to a module: no light gaps
    /// split the rows. Colours are set where they change, each line starts
    /// with them and ends with a reset, and lines are joined by `\n`, with
    /// none after the last, as in [`Qr::terminal`].
    pub fn terminal_black_on_white(&self, colors: Colors) -> String {
        let lines: Vec<String> = self
            .cell_rows(TERMINAL_QUIET_ZONE as usize, colors)
            .into_iter()
            .map(sgr_line)
            .collect();
        lines.join("\n")
    }

    /// [`Qr::terminal_black_on_white`]'s cells inside a calibration border
    /// that a camera-side reader can measure the terminal's grid by, with a
    /// 2-module quiet zone inside it in place of the 4-module one:
    ///
    /// - a ruler column down each side, its text rows alternating a full
    ///   block `█` and an upper half block `▀` in black on white,
    ///   `█` first, so that a `█` row shows the line spacing the terminal
    ///   adds and a `▀` row where it splits a cell into its two halves;
    /// - a tick row above the code and one below, across the rulers too,
    ///   its cells alternating black and white from black at the first
    ///   column inside the left ruler (the rulers' own columns white);
    /// - an empty line above the top tick row and below the bottom one.
    ///
    /// The code is `modules + 4 + 2` cells wide and
    /// `ceil((modules + 4) / 2) + 4` lines tall, counting the empty ones.
    /// Lines are joined by `\n`, so the text starts with `\n` and, its last
    /// line being empty, ends with one; each other line starts with its
    /// colours and ends with a reset, as in [`Qr::terminal_black_on_white`].
    pub fn terminal_bordered(&self, colors: Colors) -> String {
        let (black_on_white, white_on_black) = colors.cells();
        let quiet = TERMINAL_BORDER_QUIET_ZONE;
        let side = self.modules() + 2 * quiet;
        let ruler = |k: usize| -> Cell {
            (black_on_white, if k.is_multiple_of(2) { '█' } else { '▀' })
        };
        let ticks = || {
            sgr_line(
                (0..side + 2)
                    .map(|x| {
                        let black = (1..=side).contains(&x) && x % 2 == 1;
                        (
                            if black {
                                white_on_black
                            } else {
                                black_on_white
                            },
                            ' ',
                        )
                    })
                    .collect(),
            )
        };
        let mut lines = vec![String::new(), ticks()];
        for (k, row) in self.cell_rows(quiet, colors).into_iter().enumerate() {
            let mut cells = Vec::with_capacity(side + 2);
            cells.push(ruler(k));
            cells.extend(row);
            cells.push(ruler(k));
            lines.push(sgr_line(cells));
        }
        lines.push(ticks());
        lines.push(String::new());
        lines.join("\n")
    }

    /// The code's text rows with a quiet zone of `quiet` modules: each cell's
    /// colours and character, two modules to a cell, top over bottom.
    fn cell_rows(&self, quiet: usize, colors: Colors) -> Vec<Vec<Cell>> {
        let (black_on_white, white_on_black) = colors.cells();
        let modules = self.modules();
        let side = modules + 2 * quiet;
        let dark = |x: usize, y: usize| {
            let inside =
                (quiet..quiet + modules).contains(&x) && (quiet..quiet + modules).contains(&y);
            inside && self.code[(x - quiet, y - quiet)] == Color::Dark
        };
        (0..side)
            .step_by(2)
            .map(|y| {
                (0..side)
                    .map(|x| {
                        let (top, bottom) = (dark(x, y), dark(x, y + 1));
                        let colours = if bottom {
                            white_on_black
                        } else {
                            black_on_white
                        };
                        // The foreground is black over a light bottom, white
                        // over a dark one: the half block is drawn only when
                        // the top module differs from the bottom.
                        (colours, if top == bottom { ' ' } else { '▀' })
                    })
                    .collect()
            })
            .collect()
    }

    /// The escape sequence that shows the PNG at the cursor, then a newline.
    /// Whether the terminal understands it is the caller's to know.
    pub fn inline(&self, png: Png, protocol: Inline) -> String {
        let bytes = self.png(png);
        let b64 = STANDARD.encode(&bytes);
        let mut out = String::with_capacity(b64.len() + 64);
        match protocol {
            Inline::Kitty => {
                // q=2: no replies into the pane. Base64 is ASCII, so byte
                // chunks are character chunks.
                let chunks: Vec<&[u8]> = b64.as_bytes().chunks(KITTY_CHUNK).collect();
                for (i, chunk) in chunks.iter().enumerate() {
                    let more = u8::from(i + 1 < chunks.len());
                    let chunk = std::str::from_utf8(chunk).expect("base64 is ASCII");
                    if i == 0 {
                        out.push_str(&format!("\x1b_Ga=T,f=100,q=2,m={more};{chunk}\x1b\\"));
                    } else {
                        out.push_str(&format!("\x1b_Gm={more};{chunk}\x1b\\"));
                    }
                }
            }
            Inline::Iterm2 => {
                out.push_str(&format!(
                    "\x1b]1337;File=inline=1;size={};preserveAspectRatio=1:{b64}\x07",
                    bytes.len()
                ));
            }
        }
        out.push('\n');
        out
    }
}

/// [`Qr::png`] of `text` at level M, scale 8, quiet zone 4.
pub fn png(text: &str) -> Result<Vec<u8>, Error> {
    Ok(Qr::new(text)?.png(Png::default()))
}

/// [`Qr::data_url`] of `text` at level M, scale 8, quiet zone 4.
pub fn data_url(text: &str) -> Result<String, Error> {
    Ok(Qr::new(text)?.data_url(Png::default()))
}

/// [`Qr::terminal`] of `text` at level M, light on dark.
pub fn terminal(text: &str) -> Result<String, Error> {
    Ok(Qr::new(text)?.terminal(Terminal::default()))
}
