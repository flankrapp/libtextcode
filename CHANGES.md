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
