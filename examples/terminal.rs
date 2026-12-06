//! Prints a QR code to stdout as `flankr pair` draws it, so that test
//! images can be made by screenshotting a real terminal without a private
//! address in them.
//!
//! ```text
//! cargo run --example terminal -- [--border] [--level L|M] <text>
//! cargo run --example terminal -- [--border] [--level L|M] --pairing <host:port>
//! ```
//!
//! The cells are those of flankr's qrcodeurl 0.1.2,
//! `Qr::terminal_black_on_white`: two modules per text row, the cell's
//! background the bottom module and `▀` in the foreground the top one, a
//! space where they match, a 4-module quiet zone and a reset at each line
//! end. `--border` draws the calibration border of plan 20261205_01,
//! decision 6, around it, with the rulers of its 2026-12-06 12:56 EST
//! amendment.
//!
//! `--pairing` makes a payload shaped like a pairing URL,
//! `flankr://<host:port>/pair#flankr1` and base58 of 91 random bytes, the
//! length of a real one. It accepts only reserved test hosts (names ending
//! `.invalid`, `.test` or `.example`, or `example.com`, `example.net` and
//! `example.org`), so a real address cannot be printed by mistake.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::process::ExitCode;

use qrcode::{Color, EcLevel, QrCode};

/// A cell whose bottom module is light: black foreground, bright white
/// background.
const BLACK_ON_WHITE: &str = "\x1b[30;107m";
/// A cell whose bottom module is dark: bright white foreground, black
/// background.
const WHITE_ON_BLACK: &str = "\x1b[97;40m";
/// The end of every line.
const RESET: &str = "\x1b[0m";
/// The quiet zone, in modules.
const QUIET: usize = 4;
/// The quiet zone inside the calibration border, in modules.
const BORDER_QUIET: usize = 2;

const USAGE: &str = "usage: terminal [--border] [--level L|M] (<text> | --pairing <host:port>)";

/// One cell: its colours and its character.
type Cell = (&'static str, char);

/// Joins cells into a line, setting the colours only where they change,
/// with a reset at the end.
fn line(cells: impl IntoIterator<Item = Cell>) -> String {
    let mut out = String::new();
    let mut colours = None;
    for (sgr, c) in cells {
        if colours != Some(sgr) {
            out.push_str(sgr);
            colours = Some(sgr);
        }
        out.push(c);
    }
    out.push_str(RESET);
    out
}

/// The code's text rows with a quiet zone of `quiet` modules, as
/// `terminal_black_on_white` draws them.
fn code_rows(code: &QrCode, quiet: usize) -> Vec<Vec<Cell>> {
    let n = code.width();
    let side = n + 2 * quiet;
    let dark = |x: usize, y: usize| {
        let inside = (quiet..quiet + n).contains(&x) && (quiet..quiet + n).contains(&y);
        inside && code[(x - quiet, y - quiet)] == Color::Dark
    };
    (0..side)
        .step_by(2)
        .map(|y| {
            (0..side)
                .map(|x| {
                    let (top, bottom) = (dark(x, y), dark(x, y + 1));
                    let sgr = if bottom {
                        WHITE_ON_BLACK
                    } else {
                        BLACK_ON_WHITE
                    };
                    (sgr, if top == bottom { ' ' } else { '▀' })
                })
                .collect()
        })
        .collect()
}

/// The code as `flankr pair` prints it.
fn plain(code: &QrCode) -> Vec<String> {
    code_rows(code, QUIET).into_iter().map(line).collect()
}

/// The code inside decision 6's calibration border: a 2-module quiet zone,
/// a ruler down each side alternating `█` and `▀` (black on white) by text
/// row, from `█`, so that it shows the terminal's line spacing and where
/// it draws the top band (the 12:56 EST amendment); a tick row along the
/// top and the bottom alternating black and white cells from black at the
/// first column inside the rulers; and a blank line above and below.
fn bordered(code: &QrCode) -> Vec<String> {
    let side = code.width() + 2 * BORDER_QUIET;
    let ruler =
        |k: usize| -> Cell { (BLACK_ON_WHITE, if k.is_multiple_of(2) { '█' } else { '▀' }) };
    let ticks = || {
        line((0..side + 2).map(|x| {
            let black = (1..=side).contains(&x) && x % 2 == 1;
            (
                if black {
                    WHITE_ON_BLACK
                } else {
                    BLACK_ON_WHITE
                },
                ' ',
            )
        }))
    };
    let mut lines = vec![String::new(), ticks()];
    for (k, row) in code_rows(code, BORDER_QUIET).into_iter().enumerate() {
        lines.push(line(std::iter::once(ruler(k)).chain(row).chain([ruler(k)])));
    }
    lines.push(ticks());
    lines.push(String::new());
    lines
}

/// Whether `host` is reserved for tests and documentation (RFC 2606 and
/// RFC 6761).
fn reserved_test_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let in_domain = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    [".invalid", ".test", ".example"]
        .iter()
        .any(|tld| host.ends_with(tld))
        || ["example.com", "example.net", "example.org"]
            .iter()
            .any(|d| in_domain(d))
}

/// Base58 (the Bitcoin alphabet) of `bytes`.
fn base58(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits: Vec<u8> = Vec::new();
    for &b in bytes {
        let mut carry = b as u32;
        for d in digits.iter_mut() {
            carry += (*d as u32) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = bytes.iter().take_while(|&&b| b == 0).count();
    std::iter::repeat_n('1', zeros)
        .chain(digits.iter().rev().map(|&d| ALPHABET[d as usize] as char))
        .collect()
}

/// `n` random bytes, from the standard library's randomly seeded hasher.
fn random_bytes(n: usize) -> Vec<u8> {
    let state = RandomState::new();
    (0..n.div_ceil(8))
        .flat_map(|i| {
            let mut h = state.build_hasher();
            h.write_usize(i);
            h.finish().to_le_bytes()
        })
        .take(n)
        .collect()
}

/// A pairing-URL-shaped payload for `host_port`, or why it is refused.
fn pairing(host_port: &str) -> Result<String, String> {
    let (host, port) = host_port
        .rsplit_once(':')
        .ok_or_else(|| format!("--pairing wants <host:port>, not {host_port:?}"))?;
    if port.parse::<u16>().is_err() {
        return Err(format!("--pairing: {port:?} is not a port"));
    }
    if !reserved_test_host(host) {
        return Err(format!(
            "--pairing: {host:?} is not a reserved test host; use a name ending \
             .invalid, .test or .example, or example.com, example.net or example.org, \
             so no real address is printed"
        ));
    }
    Ok(format!(
        "flankr://{host_port}/pair#flankr1{}",
        base58(&random_bytes(91))
    ))
}

fn run(args: &[String]) -> Result<Vec<String>, String> {
    let (mut border, mut level, mut text) = (false, EcLevel::M, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--border" => border = true,
            "--level" => {
                level = match it.next().map(String::as_str) {
                    Some("L") => EcLevel::L,
                    Some("M") => EcLevel::M,
                    other => return Err(format!("--level wants L or M, not {other:?}")),
                }
            }
            "--pairing" => {
                let host_port = it.next().ok_or("--pairing wants <host:port>")?;
                text = Some(pairing(host_port)?);
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => {
                if text.is_some() {
                    return Err("give one text, or --pairing".into());
                }
                text = Some(other.to_string());
            }
        }
    }
    let text = text.ok_or("give a text, or --pairing <host:port>")?;
    let code = QrCode::with_error_correction_level(text.as_bytes(), level)
        .map_err(|e| format!("cannot encode: {e:?}"))?;
    Ok(if border {
        bordered(&code)
    } else {
        plain(&code)
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(lines) => {
            println!("{}", lines.join("\n"));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use libtextcode::{Luma, Pass, ScanOptions, Scanner};

    /// The printed lines as a terminal shows them: each cell 4 pixels
    /// wide and 8 tall, `▀` covering the top 0.42, on a dark terminal.
    fn shown(lines: &[String]) -> (usize, usize, Vec<u8>) {
        let rows: Vec<Vec<(bool, bool)>> = lines
            .iter()
            .map(|l| {
                let mut cells = Vec::new();
                let mut bg_dark = false;
                let mut rest = l.as_str();
                while let Some(c) = rest.chars().next() {
                    if let Some(r) = rest.strip_prefix(BLACK_ON_WHITE) {
                        (bg_dark, rest) = (false, r);
                    } else if let Some(r) = rest.strip_prefix(WHITE_ON_BLACK) {
                        (bg_dark, rest) = (true, r);
                    } else if let Some(r) = rest.strip_prefix(RESET) {
                        rest = r;
                    } else {
                        // Top dark, bottom dark: the half block's
                        // foreground is the other colour from the cell's.
                        let (top_dark, bottom_dark) = match c {
                            '▀' => (!bg_dark, bg_dark),
                            '█' => (!bg_dark, !bg_dark),
                            _ => (bg_dark, bg_dark),
                        };
                        cells.push((top_dark, bottom_dark));
                        rest = &rest[c.len_utf8()..];
                    }
                }
                cells
            })
            .collect();
        let (cw, ch) = (4, 8);
        let width = rows.iter().map(Vec::len).max().unwrap() * cw + 2 * 40;
        let height = rows.len() * ch + 2 * 40;
        let mut data = vec![25u8; width * height];
        for (r, cells) in rows.iter().enumerate() {
            for (c, &(top, bottom)) in cells.iter().enumerate() {
                for y in 0..ch {
                    let dark = if (y as f32) < 0.42 * ch as f32 {
                        top
                    } else {
                        bottom
                    };
                    for x in 0..cw {
                        data[(40 + r * ch + y) * width + 40 + c * cw + x] =
                            if dark { 15 } else { 235 };
                    }
                }
            }
        }
        (width, height, data)
    }

    fn read(lines: &[String]) -> (Vec<u8>, Pass) {
        let (w, h, data) = shown(lines);
        let scan = Scanner::new(ScanOptions::default()).scan(Luma::new(w, h, w, &data).unwrap());
        let code = scan.codes.into_iter().next().expect("read");
        (code.bytes, code.pass)
    }

    #[test]
    fn a_pairing_payload_reads_back_with_the_border_and_without() {
        let text = pairing("pair.example.invalid:443").unwrap();
        assert!(text.len() >= 160, "{}", text.len());
        let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).unwrap();
        assert_eq!(read(&plain(&code)).0, text.as_bytes());
        // Drawn clean, plain rqrr may read either before the straightener.
        let (bytes, pass) = read(&bordered(&code));
        assert_eq!(bytes, text.as_bytes());
        assert!([Pass::Plain, Pass::Border].contains(&pass), "{pass:?}");
    }

    #[test]
    fn the_border_is_decision_6s_layout() {
        let code = QrCode::new(b"flankr://pair.example.invalid:443/pair#border").unwrap();
        let side = code.width() + 2 * BORDER_QUIET;
        let lines = bordered(&code);
        let rows = side.div_ceil(2);
        assert_eq!(lines.len(), rows + 4);
        assert!(lines[0].is_empty() && lines[rows + 3].is_empty());
        let cells = |l: &str| -> Vec<(bool, bool)> {
            let (w, _, data) = shown(&[l.to_string()]);
            // Back from pixels: each cell's top and bottom band.
            (0..(w - 80) / 4)
                .map(|c| {
                    let at = |y: usize| data[(40 + y) * w + 40 + c * 4] < 128;
                    (at(1), at(6))
                })
                .collect()
        };
        for tick_row in [&lines[1], &lines[rows + 2]] {
            let c = cells(tick_row);
            assert_eq!(c.len(), side + 2);
            for (x, &(top, bottom)) in c.iter().enumerate() {
                let black = (1..=side).contains(&x) && x % 2 == 1;
                assert_eq!((top, bottom), (black, black), "tick cell {x}");
            }
        }
        // The rulers: █ then ▀, from the first row below the tick row.
        for (k, line) in lines[2..rows + 2].iter().enumerate() {
            let c = cells(line);
            assert_eq!(c.len(), side + 2);
            let want = (true, k % 2 == 0);
            assert_eq!((c[0], c[side + 1]), (want, want), "row {k}");
        }
    }

    #[test]
    fn only_reserved_test_hosts() {
        for ok in [
            "pair.example.invalid",
            "a.test",
            "x.example",
            "example.com",
            "pair.example.org",
        ] {
            assert!(reserved_test_host(ok), "{ok}");
        }
        for no in [
            "example.co",
            "notexample.com",
            "flankr.app",
            "10.0.0.1",
            "localhost",
        ] {
            assert!(!reserved_test_host(no), "{no}");
            assert!(pairing(&format!("{no}:443")).is_err());
        }
    }

    #[test]
    fn base58_of_known_bytes() {
        assert_eq!(base58(b"hello world"), "StV1DL6CwTryKyV");
        assert_eq!(base58(&[0, 0, 1]), "112");
    }
}
