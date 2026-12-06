//! The drawing (docs/design/20261206_01_QR_DRAWING_PLAN.md, step 1): the
//! PNG read back by `png`, the code read back by `rqrr`, and the other
//! renderings. Ported from flankr's qrcodeurl 0.1.3, `tests/roundtrip.rs`,
//! with its four reference drawings in `tests/fixtures/draw/`.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use libtextcode::draw::{Colors, Ecc, Error, Inline, Png, Qr, Terminal};

const BASE58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// `flankr1` and base58 from a fixed seed, `len` characters in all.
fn pairing_like(len: usize) -> String {
    let mut seed: u32 = 0x2545_F491;
    let mut s = String::from("flankr1");
    while s.len() < len {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        s.push(BASE58[seed as usize % BASE58.len()] as char);
    }
    s
}

/// A pairing-shaped URL, `len` characters after the `#`, on a reserved
/// test host (qrcodeurl used a made-up tailnet name here).
fn pairing_url(len: usize) -> String {
    test_host_url(len)
}

/// The PNG as 8-bit luma: (side, pixels).
fn decode_png(bytes: &[u8]) -> (usize, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    {
        let info = reader.info();
        assert_eq!(info.color_type, png::ColorType::Grayscale);
        assert_eq!(info.bit_depth, png::BitDepth::One);
        assert_eq!(info.width, info.height);
    }
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut buf).unwrap();
    assert_eq!(frame.bit_depth, png::BitDepth::Eight);
    buf.truncate(frame.buffer_size());
    (frame.width as usize, buf)
}

/// What `rqrr` reads from the PNG.
fn read_back(bytes: &[u8]) -> String {
    let (side, luma) = decode_png(bytes);
    let mut img =
        rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| luma[y * side + x]);
    let grids = img.detect_grids();
    assert_eq!(grids.len(), 1, "one code in the image");
    match grids[0].decode() {
        Ok((_, text)) => text,
        Err(e) => format!("<{e:?}>"),
    }
}

#[test]
fn every_level_and_scale_reads_back() {
    let texts = [
        pairing_like(136),
        pairing_url(184),
        pairing_url(241),
        "héllo wörld".to_string(),
    ];
    for text in &texts {
        for ecc in [Ecc::L, Ecc::M, Ecc::Q, Ecc::H] {
            let qr = Qr::with_ecc(text, ecc).unwrap();
            // rqrr cannot sample the densest of these (version 18 at H) at
            // one pixel per module; scale 1 is checked below on its own.
            for scale in [2, 8] {
                let png = qr.png(Png::new(scale, 4).unwrap());
                assert_eq!(&read_back(&png), text, "{ecc:?}, scale {scale}");
            }
        }
    }
}

#[test]
fn one_pixel_per_module_reads_back() {
    let text = pairing_url(184);
    let png = Qr::new(&text).unwrap().png(Png::new(1, 4).unwrap());
    assert_eq!(read_back(&png), text);
}

#[test]
fn chunks_crcs_and_header() {
    let qr = Qr::new(&pairing_url(184)).unwrap();
    let png = qr.png(Png::default());
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let mut kinds = Vec::new();
    let mut at = 8;
    while at < png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let body = &png[at + 4..at + 8 + len];
        let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
        assert_eq!(crc, crc32(body), "{}", String::from_utf8_lossy(&body[..4]));
        kinds.push(String::from_utf8_lossy(&body[..4]).into_owned());
        if &body[..4] == b"IHDR" {
            let side = qr.png_side(Png::default());
            assert_eq!(&body[4..8], &side.to_be_bytes());
            assert_eq!(&body[8..12], &side.to_be_bytes());
            assert_eq!(&body[12..17], &[1, 0, 0, 0, 0]);
        }
        at += 12 + len;
    }
    assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
    assert_eq!(&png[png.len() - 4..], &[0xAE, 0x42, 0x60, 0x82]);
    println!("a 184-character pairing URL: {} bytes of PNG", png.len());
    assert!(png.len() < 4096);
}

/// An independent CRC-32, bit by bit.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn quiet_zone_finder_and_odd_sides() {
    let qr = Qr::new(&pairing_like(136)).unwrap();
    let (side, luma) = decode_png(&qr.png(Png::default()));
    assert_eq!(side, (qr.modules() + 8) * 8);
    let at = |x: usize, y: usize| luma[y * side + x];
    for i in 0..side {
        for q in 0..32 {
            assert_eq!(at(i, q), 255);
            assert_eq!(at(q, i), 255);
            assert_eq!(at(i, side - 1 - q), 255);
            assert_eq!(at(side - 1 - q, i), 255);
        }
    }
    // The top-left finder pattern's corner.
    assert_eq!(at(32, 32), 0);

    // A side that is not a multiple of 8 pads its rows.
    let png = qr.png(Png::new(3, 4).unwrap());
    let (side, _) = decode_png(&png);
    assert_eq!(side, (qr.modules() + 8) * 3);
    assert_ne!(side % 8, 0);
    assert_eq!(read_back(&png), pairing_like(136));
}

#[test]
fn versions_at_level_m() {
    for (len, version) in [(136, 8), (184, 10), (211, 10), (241, 11)] {
        let qr = Qr::new(&pairing_like(len)).unwrap();
        assert_eq!(qr.version(), version, "{len} characters");
        assert_eq!(qr.modules(), 17 + 4 * version as usize);
    }
}

#[test]
fn both_base64_forms_carry_the_png() {
    let qr = Qr::new(&pairing_url(184)).unwrap();
    let png = qr.png(Png::default());
    let url = qr.data_url(Png::default());
    let b64 = url.strip_prefix("data:image/png;base64,").unwrap();
    assert_eq!(STANDARD.decode(b64).unwrap(), png);
    let b64url = qr.base64url(Png::default());
    assert!(!b64url.contains(['+', '/', '=']));
    assert_eq!(URL_SAFE_NO_PAD.decode(b64url).unwrap(), png);
    assert_eq!(libtextcode::draw::data_url(&pairing_url(184)).unwrap(), url);
}

#[test]
fn terminal_size_and_colours() {
    let qr = Qr::new(&pairing_url(184)).unwrap();
    let side = qr.modules() + 8;
    let light = qr.terminal(Terminal::LightOnDark);
    let dark = qr.terminal(Terminal::DarkOnLight);
    let lines: Vec<&str> = light.lines().collect();
    assert_eq!(lines.len(), side.div_ceil(2));
    assert!(lines.iter().all(|l| l.chars().count() == side));
    assert!(light.contains(['█', '▀', '▄']));
    assert_ne!(light, dark);
}

/// A picture of terminal text as a terminal draws it: each cell `scale`
/// pixels wide and `2 * scale + gap` tall, its glyph's upper and lower
/// halves `scale` rows each, then `gap` rows of line spacing in the cell's
/// background. SGR 30 and 97 set the foreground black and white, 40 and 107
/// the background, 38;5 and 48;5 with 16 or 231 the same in 256 colours,
/// and 0 resets them to the theme's `fg` and `bg`.
fn terminal_picture(
    text: &str,
    fg: u8,
    bg: u8,
    scale: usize,
    gap: usize,
) -> (usize, usize, Vec<u8>) {
    let rows: Vec<Vec<(u8, u8, u8)>> = text
        .lines()
        .map(|line| {
            let (mut fore, mut back) = (fg, bg);
            let mut cells = Vec::new();
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                if c == '\x1b' {
                    // CSI: ESC [ parameters, then one final byte.
                    assert_eq!(chars.next(), Some('['));
                    let mut params = String::new();
                    for c in chars.by_ref() {
                        if c.is_ascii_alphabetic() {
                            assert_eq!(c, 'm');
                            break;
                        }
                        params.push(c);
                    }
                    let mut params = params.split(';');
                    while let Some(p) = params.next() {
                        match p {
                            "0" | "" => (fore, back) = (fg, bg),
                            "30" => fore = 0,
                            "97" => fore = 255,
                            "40" => back = 0,
                            "107" => back = 255,
                            // 256 colours: 38;5;n or 48;5;n, n 16 or 231.
                            "38" | "48" => {
                                assert_eq!(params.next(), Some("5"));
                                let value = match params.next() {
                                    Some("16") => 0,
                                    Some("231") => 255,
                                    other => panic!("unexpected colour {other:?}"),
                                };
                                if p == "38" {
                                    fore = value;
                                } else {
                                    back = value;
                                }
                            }
                            other => panic!("unexpected SGR {other}"),
                        }
                    }
                    continue;
                }
                cells.push(match c {
                    ' ' => (back, back, back),
                    '▀' => (fore, back, back),
                    '▄' => (back, fore, back),
                    '█' => (fore, fore, back),
                    other => panic!("unexpected {other:?}"),
                });
            }
            cells
        })
        .collect();
    // An empty line is the theme's background, as wide as the others.
    let width = rows.iter().map(Vec::len).max().unwrap();
    assert!(rows.iter().all(|r| r.len() == width || r.is_empty()));
    let rows: Vec<Vec<(u8, u8, u8)>> = rows
        .into_iter()
        .map(|r| {
            if r.is_empty() {
                vec![(bg, bg, bg); width]
            } else {
                r
            }
        })
        .collect();
    let cell = 2 * scale + gap;
    let (w, h) = (width * scale, rows.len() * cell);
    let mut luma = vec![0; w * h];
    for (row, cells) in rows.iter().enumerate() {
        for (x, &(top, bottom, spacing)) in cells.iter().enumerate() {
            for dy in 0..cell {
                let value = match dy / scale {
                    0 => top,
                    1 => bottom,
                    _ => spacing,
                };
                let start = (row * cell + dy) * w + x * scale;
                luma[start..start + scale].fill(value);
            }
        }
    }
    (w, h, luma)
}

/// What `rqrr` finds in a picture: `None` for no code at all.
fn read_picture((width, height, luma): (usize, usize, Vec<u8>)) -> Option<String> {
    let mut img =
        rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * width + x]);
    let grids = img.detect_grids();
    assert!(grids.len() <= 1, "{} codes", grids.len());
    grids.first().map(|grid| match grid.decode() {
        Ok((_, text)) => text,
        Err(e) => format!("<{e:?}>"),
    })
}

#[test]
fn black_on_white_terminal_reads_back_in_its_own_colours() {
    for text in [pairing_like(136), pairing_url(184), pairing_url(241)] {
        let qr = Qr::new(&text).unwrap();
        let painted = qr.terminal_black_on_white(Colors::Ansi16);
        assert!(!painted.ends_with('\n'));
        // Every line starts in the quiet zone's colours and resets them.
        let lines: Vec<&str> = painted.lines().collect();
        assert_eq!(lines.len(), (qr.modules() + 8).div_ceil(2));
        for line in &lines {
            assert!(line.starts_with("\x1b[30;107m"), "{line:?}");
            assert!(line.ends_with("\x1b[0m"), "{line:?}");
        }
        // Its own colours, on a light theme and a dark one, with and without
        // line spacing under each row: it reads.
        for (fg, bg) in [(0, 255), (230, 30)] {
            for scale in [2, 4, 8] {
                for gap in [0, scale / 2, scale] {
                    assert_eq!(
                        read_picture(terminal_picture(&painted, fg, bg, scale, gap)).as_deref(),
                        Some(text.as_str()),
                        "theme {fg} on {bg}, scale {scale}, gap {gap}"
                    );
                }
            }
        }
    }
}

#[test]
fn uncoloured_dark_on_light_is_lost_on_a_dark_theme() {
    // What `flankr pair` printed before 0.12.3: the dark modules in the
    // theme's foreground. On a light theme it reads; on a dark theme the
    // code is inverted and no code is found.
    let text = pairing_url(184);
    let plain = Qr::new(&text).unwrap().terminal(Terminal::DarkOnLight);
    assert_eq!(
        read_picture(terminal_picture(&plain, 0, 255, 4, 0)).as_deref(),
        Some(text.as_str())
    );
    assert_eq!(read_picture(terminal_picture(&plain, 230, 30, 4, 0)), None);
}

#[test]
fn glyphs_in_one_colour_are_split_by_line_spacing() {
    // What `flankr pair` 0.12.3 printed: the same glyphs in black on white,
    // so the line spacing below each row is white, through dark modules too.
    let text = pairing_url(184);
    let plain = Qr::new(&text).unwrap().terminal(Terminal::DarkOnLight);
    let painted: Vec<String> = plain
        .lines()
        .map(|l| format!("\x1b[30;107m{l}\x1b[0m"))
        .collect();
    let painted = painted.join("\n");
    assert_eq!(
        read_picture(terminal_picture(&painted, 230, 30, 4, 0)).as_deref(),
        Some(text.as_str())
    );
    for gap in [1, 2, 4] {
        assert_eq!(
            read_picture(terminal_picture(&painted, 230, 30, 4, gap)),
            None,
            "gap {gap}"
        );
    }
}

/// A pairing-shaped URL on a reserved test host, `len` characters after
/// the `#`.
fn test_host_url(len: usize) -> String {
    format!(
        "flankr://pair.example.invalid:7347/pair#{}",
        pairing_like(len)
    )
}

/// The reference drawings, made by libtextcode's `examples/terminal.rs`
/// (plan 20261205_01 there, its 2026-12-06 16:05 EST amendment) at level M,
/// as `flankr pair` encodes, with `--border` for the `bordered_` files:
/// its stdout, which `println!` ends with one `\n` more than the text.
fn reference_drawings() -> Vec<(String, bool, &'static str)> {
    vec![
        (
            test_host_url(184),
            true,
            include_str!("fixtures/draw/bordered_m_184.txt"),
        ),
        (
            test_host_url(136),
            true,
            include_str!("fixtures/draw/bordered_m_136.txt"),
        ),
        (
            "flankr://pair.example.invalid:7347/pair#border".to_string(),
            true,
            include_str!("fixtures/draw/bordered_m_short.txt"),
        ),
        (
            test_host_url(184),
            false,
            include_str!("fixtures/draw/plain_m_184.txt"),
        ),
    ]
}

#[test]
fn terminal_drawings_match_the_reference_byte_for_byte() {
    for (text, bordered, reference) in reference_drawings() {
        let qr = Qr::new(&text).unwrap();
        let drawn = if bordered {
            qr.terminal_bordered(Colors::Ansi16)
        } else {
            qr.terminal_black_on_white(Colors::Ansi16)
        };
        assert!(
            format!("{drawn}\n") == reference,
            "{} characters, bordered {bordered}",
            text.len()
        );
    }
}

/// A line's cells, its SGR sequences taken out: (colours, character).
fn cells_of(line: &str) -> Vec<(&str, char)> {
    let mut cells = Vec::new();
    let mut colours = "";
    let mut rest = line;
    while !rest.is_empty() {
        if rest.starts_with('\x1b') {
            let end = rest.find('m').unwrap() + 1;
            colours = &rest[..end];
            rest = &rest[end..];
        } else {
            let c = rest.chars().next().unwrap();
            cells.push((colours, c));
            rest = &rest[c.len_utf8()..];
        }
    }
    cells
}

#[test]
fn the_border_has_its_rulers_ticks_and_blank_lines() {
    const BLACK: &str = "\x1b[97;40m";
    const WHITE: &str = "\x1b[30;107m";
    for text in [test_host_url(136), test_host_url(184), test_host_url(241)] {
        let qr = Qr::new(&text).unwrap();
        let drawn = qr.terminal_bordered(Colors::Ansi16);
        let side = qr.modules() + 4;
        let rows = side.div_ceil(2);
        let lines: Vec<&str> = drawn.split('\n').collect();
        assert_eq!(lines.len(), rows + 4);
        assert!(lines[0].is_empty() && lines[rows + 3].is_empty());
        for line in &lines[1..rows + 3] {
            assert!(line.starts_with(WHITE), "{line:?}");
            assert!(line.ends_with("\x1b[0m"), "{line:?}");
        }
        // The tick rows: side + 2 cells, black at the odd columns inside
        // the rulers, so side / 2 black cells and a white one at each end.
        for tick_row in [lines[1], lines[rows + 2]] {
            let cells = cells_of(tick_row);
            assert_eq!(cells.len(), side + 2);
            for (x, &(colours, c)) in cells.iter().enumerate() {
                let black = (1..=side).contains(&x) && x % 2 == 1;
                assert_eq!(c, ' ', "tick {x}");
                assert_eq!(colours == BLACK, black, "tick {x}");
            }
            let black = cells.iter().filter(|&&(s, _)| s == BLACK).count();
            assert_eq!(black, side.div_ceil(2));
        }
        // The rulers: █ in the first row below the ticks, then ▀, black on
        // white, rows of them on each side.
        let (mut full, mut half) = (0, 0);
        for (k, line) in lines[2..rows + 2].iter().enumerate() {
            let cells = cells_of(line);
            assert_eq!(cells.len(), side + 2);
            let want = (WHITE, if k % 2 == 0 { '█' } else { '▀' });
            assert_eq!(cells[0], want, "left ruler, row {k}");
            assert_eq!(cells[side + 1], want, "right ruler, row {k}");
            if k % 2 == 0 {
                full += 1;
            } else {
                half += 1;
            }
            // The code's cells use only the glyphs of the unbordered one.
            assert!(cells[1..=side].iter().all(|&(_, c)| c == ' ' || c == '▀'));
        }
        assert_eq!((full, half), (rows.div_ceil(2), rows / 2));
    }
}

#[test]
fn bordered_terminal_reads_back_in_its_own_colours() {
    for text in [test_host_url(136), test_host_url(184), test_host_url(241)] {
        let drawn = Qr::new(&text).unwrap().terminal_bordered(Colors::Ansi16);
        for (fg, bg) in [(0, 255), (230, 30)] {
            for scale in [2, 4, 8] {
                for gap in [0, scale / 2, scale] {
                    assert_eq!(
                        read_picture(terminal_picture(&drawn, fg, bg, scale, gap)).as_deref(),
                        Some(text.as_str()),
                        "{} characters, theme {fg} on {bg}, scale {scale}, gap {gap}",
                        text.len()
                    );
                }
            }
        }
    }
}

#[test]
fn inline_images() {
    let qr = Qr::new(&pairing_url(184)).unwrap();
    let png = qr.png(Png::default());

    let kitty = qr.inline(Png::default(), Inline::Kitty);
    assert!(kitty.starts_with("\x1b_Ga=T,f=100,q=2,m="));
    assert!(kitty.ends_with("\x1b\\\n"));
    let mut b64 = String::new();
    let frames: Vec<&str> = kitty
        .trim_end()
        .split("\x1b\\")
        .filter(|f| !f.is_empty())
        .collect();
    for (i, frame) in frames.iter().enumerate() {
        let (head, data) = frame.split_once(';').unwrap();
        let last = i + 1 == frames.len();
        assert!(head.ends_with(if last { "m=0" } else { "m=1" }), "{head}");
        assert!(data.len() <= 4096);
        b64.push_str(data);
    }
    assert_eq!(STANDARD.decode(b64).unwrap(), png);

    // Big enough for several chunks.
    let big = Qr::new(&pairing_url(241)).unwrap();
    let chunks = big
        .inline(Png::new(32, 4).unwrap(), Inline::Kitty)
        .matches("\x1b_G")
        .count();
    assert!(chunks > 1, "{chunks}");

    let iterm = qr.inline(Png::default(), Inline::Iterm2);
    let head = format!(
        "\x1b]1337;File=inline=1;size={};preserveAspectRatio=1:",
        png.len()
    );
    let data = iterm
        .strip_prefix(&head)
        .unwrap()
        .strip_suffix("\x07\n")
        .unwrap();
    assert_eq!(STANDARD.decode(data).unwrap(), png);
}

#[test]
fn errors_never_show_the_text() {
    let secret = "s3cret".repeat(500);
    let err = Qr::new(&secret).unwrap_err();
    assert_eq!(
        err,
        Error::TooLong {
            len: 3000,
            ecc: Ecc::M
        }
    );
    assert!(!err.to_string().contains("s3cret"));
    assert!(!format!("{err:?}").contains("s3cret"));
    let qr = Qr::new("s3cret").unwrap();
    assert!(!format!("{qr:?}").contains("s3cret"));
    assert_eq!(Png::new(0, 4), Err(Error::BadSize));
    assert_eq!(Png::new(33, 4), Err(Error::BadSize));
    assert_eq!(Png::new(8, 17), Err(Error::BadSize));
}

/// `text` without its SGR sequences.
fn strip_sgr(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find('m').expect("an SGR sequence ends with m");
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}

/// The SGR sequences of `text`, in order.
fn sgr_sequences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('\x1b') {
        let end = at + rest[at..].find('m').unwrap() + 1;
        out.push(&rest[at..end]);
        rest = &rest[end..];
    }
    out
}

#[test]
fn ansi256_differs_from_ansi16_only_in_its_colours() {
    const LIGHT_BOTTOM: &str = "\x1b[38;5;16;48;5;231m";
    const DARK_BOTTOM: &str = "\x1b[38;5;231;48;5;16m";
    for text in [test_host_url(136), test_host_url(184), "x".to_string()] {
        let qr = Qr::new(&text).unwrap();
        for (a, b) in [
            (
                qr.terminal_black_on_white(Colors::Ansi16),
                qr.terminal_black_on_white(Colors::Ansi256),
            ),
            (
                qr.terminal_bordered(Colors::Ansi16),
                qr.terminal_bordered(Colors::Ansi256),
            ),
        ] {
            assert_ne!(a, b);
            // The same glyphs, lines and order.
            assert_eq!(strip_sgr(&a), strip_sgr(&b));
            // The same colour changes in the same places, each mapped.
            let (sa, sb) = (sgr_sequences(&a), sgr_sequences(&b));
            assert_eq!(sa.len(), sb.len());
            for (x, y) in sa.iter().zip(&sb) {
                let want = match *x {
                    "\x1b[30;107m" => LIGHT_BOTTOM,
                    "\x1b[97;40m" => DARK_BOTTOM,
                    "\x1b[0m" => "\x1b[0m",
                    other => panic!("unexpected {other:?}"),
                };
                assert_eq!(*y, want);
            }
        }
    }
}

#[test]
fn colours_detected_from_the_callers_values() {
    use Colors::{Ansi16, Ansi256};
    // (TERM, COLORTERM, TERM_PROGRAM) and what each gives.
    type Case<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>, Colors);
    let cases: [Case; 17] = [
        // TERM contains 256color or direct.
        (Some("xterm-256color"), None, None, Ansi256),
        (Some("screen-256color"), None, None, Ansi256),
        (Some("xterm-direct"), None, None, Ansi256),
        (Some("xterm"), None, None, Ansi16),
        (Some("xterm-color"), None, None, Ansi16),
        // COLORTERM is truecolor or 24bit.
        (None, Some("truecolor"), None, Ansi256),
        (None, Some("24bit"), None, Ansi256),
        (None, Some("yes"), None, Ansi16),
        // TERM_PROGRAM is one of five.
        (None, None, Some("Apple_Terminal"), Ansi256),
        (None, None, Some("iTerm.app"), Ansi256),
        (None, None, Some("WezTerm"), Ansi256),
        (None, None, Some("ghostty"), Ansi256),
        (None, None, Some("vscode"), Ansi256),
        (None, None, Some("tmux"), Ansi16),
        (None, None, Some("apple_terminal"), Ansi16),
        // Nothing known, or nothing at all.
        (Some("dumb"), Some(""), Some(""), Ansi16),
        (None, None, None, Ansi16),
    ];
    for (term, colorterm, program, want) in cases {
        assert_eq!(
            Colors::detect(term, colorterm, program),
            want,
            "{term:?} {colorterm:?} {program:?}"
        );
    }
    assert_eq!(Colors::default(), Ansi16);
}

#[test]
fn ansi256_drawings_read_back_on_light_and_dark_grounds() {
    for text in [test_host_url(136), test_host_url(184), test_host_url(241)] {
        let qr = Qr::new(&text).unwrap();
        for drawn in [
            qr.terminal_bordered(Colors::Ansi256),
            qr.terminal_black_on_white(Colors::Ansi256),
        ] {
            for (fg, bg) in [(0, 255), (230, 30)] {
                for scale in [2, 4, 8] {
                    for gap in [0, scale / 2, scale] {
                        assert_eq!(
                            read_picture(terminal_picture(&drawn, fg, bg, scale, gap)).as_deref(),
                            Some(text.as_str()),
                            "{} characters, theme {fg} on {bg}, scale {scale}, gap {gap}",
                            text.len()
                        );
                    }
                }
            }
        }
    }
}
