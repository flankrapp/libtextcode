# Versions

## 0.1.0 — 2026-12-06 (the commit tagged `v0.1.0`)

The first release.

- **Added:** reading QR codes from raw 8-bit luma, sans-IO: `Luma` and
  `FrameError` (`MAX_SIDE`), `Scanner` with `ScanOptions` (`GapRepair`,
  `invert`, `straighten`, `retry_halved_px`), `Scan`, `Code`, `Pass`,
  `Target`, `Measure`, `LumaStats`, and the `Decoder` trait with
  `Detection` for another decoder. libmobile 0.5.7's passes (gap-repaired,
  plain, inverted, halved), then a straightener for codes drawn with half
  blocks in a terminal: located by their calibration border, their finder
  patterns or their bright area, and read from the border's rulers and
  ticks or from QR's timing patterns.
- **Added:** the `draw` feature, off by default: `draw::Qr` with `Ecc`,
  PNG (`Png`), data URLs and base64url, the kitty and iTerm2 inline image
  escapes (`Inline`), and terminal drawings: `terminal` in the theme's
  colours (`Terminal`), and `terminal_black_on_white` and
  `terminal_bordered` in `Colors::Ansi16` or `Colors::Ansi256`, with
  `Colors::detect` from the caller's `TERM`, `COLORTERM` and
  `TERM_PROGRAM`. The draw module is flankr's qrcodeurl 0.1.3, moved; its
  terminal methods now take `Colors`.
