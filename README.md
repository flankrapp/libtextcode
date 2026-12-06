# libtextcode

libtextcode reads machine-readable codes from raw greyscale pixels: today
QR codes, including QR codes a command-line program draws as text in a
terminal and a phone photographs off the screen, where the terminal's line
spacing makes the rows uneven. It is sans-IO: a caller hands it a frame of
8-bit luma and gets back what it found; it opens no camera or file, starts
no thread, reads no clock and logs nothing.

## Usage

```toml
[dependencies]
libtextcode = { git = "https://github.com/tmzt/libtextcode", tag = "v0.1.0" }
# with drawing:
# libtextcode = { git = "https://github.com/tmzt/libtextcode", tag = "v0.1.0", features = ["draw"] }
```

Reading: hand the scanner a frame of 8-bit luma, such as a camera's Y
plane, with its row stride.

```rust
use libtextcode::{Luma, ScanOptions, Scanner};

let frame = Luma::new(width, height, stride, &y_plane)?;
let mut scanner = Scanner::new(ScanOptions::default());
for code in scanner.scan(frame).codes {
    println!("{:?} read by {:?}", code.bytes, code.pass);
}
```

`ScanOptions` turns the passes on and off: gap repair, the inverted frame,
the halved retry, and the straightener for codes drawn in a terminal.
`Scan::target` says where a code was found but not read, for a camera to
zoom or refocus.

Drawing, with the `draw` feature: the library returns text and bytes,
and the caller prints or saves them.

```rust
use libtextcode::draw::{Colors, Png, Qr};

let qr = Qr::new("https://example.com/")?;
let colors = Colors::detect(
    std::env::var("TERM").ok().as_deref(),
    std::env::var("COLORTERM").ok().as_deref(),
    std::env::var("TERM_PROGRAM").ok().as_deref(),
);
print!("{}", qr.terminal_bordered(colors)); // half blocks inside the calibration border
let png: Vec<u8> = qr.png(Png::default());
```

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

Its one dependency, rqrr, is `(MIT OR Apache-2.0) AND ISC`: the ISC part
covers rqrr's port of quirc. The crates used only by the tests, examples
and tools are under MIT, Apache-2.0, BSD-3-Clause, Zlib, ISC, Unicode-3.0
or the Unlicense, each with an MIT or Apache-2.0 choice or terms that sit
with them.

## Tools

`examples/terminal.rs` prints a QR code to the terminal the way
`flankr pair` draws it: half blocks, two modules per text row, black on
white. Screenshot it to make test images.

```sh
cargo run --example terminal -- "some test text"
cargo run --example terminal -- --border --level L "some test text"
cargo run --example terminal -- --pairing pair.example.invalid:443
```

`--border` adds the calibration border. `--pairing` makes a payload the
length of a real pairing URL. It accepts only hosts reserved for tests:
names ending `.invalid`, `.test` or `.example`, or `example.com`,
`example.net` and `example.org`.

## Architectural decisions

| Document | Date | Status | Decision |
| --- | --- | --- | --- |
| [The QR reader as libtextcode, sans-IO, with a straightener for codes drawn in a terminal](docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md) | 2026-12-05 | In implementation | Move libmobile's QR reader here over raw luma, and add a straightener for terminal-drawn codes; approved, implementation begun. |
| [Drawing QR codes in libtextcode, sans-IO, with true black and white in terminals](docs/design/20261206_01_QR_DRAWING_PLAN.md) | 2026-12-06 | In implementation | Move flankr's qrcodeurl here as a `draw` feature returning bytes and strings, with 256-colour #000000/#FFFFFF where the terminal supports it; approved, implementation begun. |
