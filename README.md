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
