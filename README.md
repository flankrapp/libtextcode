# libtextcode

libtextcode reads machine-readable codes from raw greyscale pixels: today
QR codes, including QR codes a command-line program draws as text in a
terminal and a phone photographs off the screen, where the terminal's line
spacing makes the rows uneven. It is sans-IO: a caller hands it a frame of
8-bit luma and gets back what it found; it opens no camera or file, starts
no thread, reads no clock and logs nothing.

## Licence

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`).

## Architectural decisions

| Document | Date | Status | Decision |
| --- | --- | --- | --- |
| [The QR reader as libtextcode, sans-IO, with a straightener for codes drawn in a terminal](docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md) | 2026-12-05 | In implementation | Move libmobile's QR reader here over raw luma, and add a straightener for terminal-drawn codes; approved, implementation begun. |
