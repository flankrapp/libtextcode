//! Prints a QR code to stdout as `flankr pair` draws it, so that test
//! images can be made by screenshotting a real terminal without a private
//! address in them. A thin wrapper over `libtextcode::draw`, the reference
//! drawing (docs/design/20261206_01_QR_DRAWING_PLAN.md, decision 5).
//!
//! ```text
//! cargo run --features draw --example terminal -- [--border] [--level L|M] [--colors 16|256|auto] <text>
//! cargo run --features draw --example terminal -- [--border] [--level L|M] [--colors 16|256|auto] --pairing <host:port>
//! ```
//!
//! Without `--border` it prints `Qr::terminal_black_on_white`, with it
//! `Qr::terminal_bordered`, in the colours `--colors` names: `16` for the
//! terminal's own black and bright white, `256` for the 256-colour
//! palette's #000000 and #FFFFFF, and `auto` (the default) for what
//! `Colors::detect` makes of `TERM`, `COLORTERM` and `TERM_PROGRAM`, which
//! this example reads and the library does not.
//!
//! `--pairing` makes a payload shaped like a pairing URL,
//! `flankr://<host:port>/pair#flankr1` and base58 of 91 random bytes, the
//! length of a real one. It accepts only reserved test hosts (names ending
//! `.invalid`, `.test` or `.example`, or `example.com`, `example.net` and
//! `example.org`), so a real address cannot be printed by mistake.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::process::ExitCode;

use libtextcode::draw::{Colors, Ecc, Qr};

const USAGE: &str = "usage: terminal [--border] [--level L|M] [--colors 16|256|auto] \
                     (<text> | --pairing <host:port>)";

/// The environment values `--colors auto` decides by: `TERM`, `COLORTERM`
/// and `TERM_PROGRAM`.
type Env = (Option<String>, Option<String>, Option<String>);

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

fn run(args: &[String], env: &Env) -> Result<String, String> {
    let (mut border, mut ecc, mut colors, mut text) = (false, Ecc::M, None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--border" => border = true,
            "--level" => {
                ecc = match it.next().map(String::as_str) {
                    Some("L") => Ecc::L,
                    Some("M") => Ecc::M,
                    other => return Err(format!("--level wants L or M, not {other:?}")),
                }
            }
            "--colors" => {
                colors = match it.next().map(String::as_str) {
                    Some("16") => Some(Colors::Ansi16),
                    Some("256") => Some(Colors::Ansi256),
                    Some("auto") => None,
                    other => return Err(format!("--colors wants 16, 256 or auto, not {other:?}")),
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
    let colors = colors
        .unwrap_or_else(|| Colors::detect(env.0.as_deref(), env.1.as_deref(), env.2.as_deref()));
    let qr = Qr::with_ecc(&text, ecc).map_err(|e| format!("cannot encode: {e}"))?;
    Ok(if border {
        qr.terminal_bordered(colors)
    } else {
        qr.terminal_black_on_white(colors)
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let var = |name: &str| std::env::var(name).ok();
    let env = (var("TERM"), var("COLORTERM"), var("TERM_PROGRAM"));
    match run(&args, &env) {
        Ok(text) => {
            println!("{text}");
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

    /// Light-bottom and dark-bottom cells' sequences, in 16 and 256
    /// colours, and the reset.
    const BLACK_ON_WHITE: [&str; 2] = ["\x1b[30;107m", "\x1b[38;5;16;48;5;231m"];
    const WHITE_ON_BLACK: [&str; 2] = ["\x1b[97;40m", "\x1b[38;5;231;48;5;16m"];
    const RESET: &str = "\x1b[0m";

    /// No environment: `auto` gives 16 colours.
    const NO_ENV: Env = (None, None, None);

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(str::to_string).collect()
    }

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
                    let prefix = |set: [&str; 2]| set.iter().find_map(|p| rest.strip_prefix(p));
                    if let Some(r) = prefix(BLACK_ON_WHITE) {
                        (bg_dark, rest) = (false, r);
                    } else if let Some(r) = prefix(WHITE_ON_BLACK) {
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
        let width = rows.iter().map(Vec::len).max().unwrap().max(1) * cw + 2 * 40;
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
        for colors in ["16", "256"] {
            let args = |border: bool| {
                let mut a = vec!["--colors".to_string(), colors.to_string(), text.clone()];
                if border {
                    a.insert(0, "--border".into());
                }
                a
            };
            let plain = run(&args(false), &NO_ENV).unwrap();
            assert_eq!(read(&lines(&plain)).0, text.as_bytes());
            // Drawn clean, plain rqrr may read either before the straightener.
            let (bytes, pass) = read(&lines(&run(&args(true), &NO_ENV).unwrap()));
            assert_eq!(bytes, text.as_bytes());
            assert!([Pass::Plain, Pass::Border].contains(&pass), "{pass:?}");
        }
    }

    #[test]
    fn colours_by_flag_and_by_environment() {
        let text = "flankr://pair.example.invalid:443/pair#colours".to_string();
        let qr = Qr::new(&text).unwrap();
        let with = |args: &[&str], env: &Env| {
            let mut a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            a.push(text.clone());
            run(&a, env).unwrap()
        };
        let apple: Env = (None, None, Some("Apple_Terminal".into()));
        let ansi16 = qr.terminal_black_on_white(Colors::Ansi16);
        let ansi256 = qr.terminal_black_on_white(Colors::Ansi256);
        assert_eq!(with(&[], &NO_ENV), ansi16);
        assert_eq!(with(&[], &apple), ansi256);
        assert_eq!(with(&["--colors", "auto"], &apple), ansi256);
        assert_eq!(with(&["--colors", "16"], &apple), ansi16);
        assert_eq!(with(&["--colors", "256"], &NO_ENV), ansi256);
        assert_eq!(
            with(&["--border", "--colors", "256"], &NO_ENV),
            qr.terminal_bordered(Colors::Ansi256)
        );
        assert!(run(&["--colors".into(), "8".into(), text.clone()], &NO_ENV).is_err());
    }

    #[test]
    fn the_border_is_decision_6s_layout() {
        let qr = Qr::new("flankr://pair.example.invalid:443/pair#border").unwrap();
        let side = qr.modules() + 4;
        let lines = lines(&qr.terminal_bordered(Colors::Ansi16));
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
