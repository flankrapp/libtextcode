# TermCapture

A small macOS app that opens Terminal.app windows with exact, repeatable
settings, runs a command in each, and captures each window as a PNG. It
makes real terminal-rendered QR codes for libtextcode's tests (plan
`docs/design/20261205_01_QR_READER_EXTRACTION_PLAN.md`, decision 8).

## How it works

- **The suite** is `suite.plist`: `example`, the path that `$EXAMPLE` in a
  command stands for, and `cases`. Each case has `name`, `font` (a
  PostScript name), `fontSize`, `lineSpacing`, `characterSpacing`,
  `columns`, `rows`, `dark`, `command` (an argv, run without a shell) and
  `expected` (the payload the image must decode to).
- **Each window** is opened from a `.terminal` settings file written for
  the case, so the owner's profiles are never changed. Terminal runs
  TermCapture itself in the window (`--child`); it clears the screen, hides
  the cursor, runs the case's argv, writes a "done" file and waits. The
  window is captured with ScreenCaptureKit, found by its window ID and
  checked by its title (`termcapture <name>`), after two captures in a row
  match. Then the child exits, and the window closes itself.
- **The output** is `out/termcapture/<YYYYMMDD_NN_suite>/`: one
  `<name>.png` per case (8-bit greyscale, the whole window without its
  shadow, at the display's backing scale, only `IHDR`, `IDAT` and `IEND`),
  `manifest.toml` with every case's settings, scale, size and `expected`,
  and `settings/<name>/TermCapture.terminal`. Each run appends an entry to
  `out/termcapture/LOG.md`.
- **Terminal's profiles:** Terminal adds every settings file it opens to
  its profiles, as `TermCapture`, `TermCapture 1`, `TermCapture 2` and so
  on. After a run TermCapture deletes them by AppleScript, which needs the
  Automation permission, and removes their saved window frames from
  Terminal's preferences. `--clean` does only that.
- **Colours:** a light case takes the colours of Terminal's Basic profile
  and a dark one Pro's, read from Terminal's preferences at the start of a
  run. A colour the profile does not store is pure white or black for the
  background and text, and Terminal's own default for an ANSI colour, as
  for the profile itself. The manifest lists every value used.
- **The suite** is in pairs: every case once with `--border` and once
  without, everything else equal. The command is `examples/terminal.rs`;
  `example` in `suite.plist` is `target/release/examples/terminal`
  (`cargo build --release --example terminal`), and `--example <path>`
  points elsewhere. The payloads are fixed test text: `--pairing` makes a
  random one, so the pairing-shaped payload is passed as text.

## Build

`setup.sh` does it all once, from a Terminal window on the desktop: it
makes a self-signed code-signing certificate, `TermCapture Signing`,
builds the app signed with it, and asks for the permissions.

`build.sh` builds `target/termcapture/TermCapture.app`, signed with
`TERMCAPTURE_SIGN_IDENTITY`, else `TermCapture Signing` when it exists,
else ad hoc. macOS ties the permissions to the signature: an ad hoc build
loses them on every rebuild, a build signed with the certificate keeps
them. Signing needs the login keychain unlocked, so it fails over ssh;
the new bundle then replaces nothing, and the signed app stays. Rebuild
from the desktop; macOS may ask to let codesign use the key.

## Run

Once, from the desktop session (a Terminal window on the Mac itself, not
ssh), with Terminal running:

```sh
tools/termcapture/run.sh --check
```

Allow Screen Recording (System Settings > Privacy & Security > Screen &
System Audio Recording > TermCapture) and allow TermCapture to control
Terminal when asked (Automation). Then, from anywhere, ssh included, while
the owner is logged in to the desktop:

```sh
tools/termcapture/run.sh                 # the whole suite
tools/termcapture/run.sh --example <path>   # another build of the example
tools/termcapture/run.sh --only <name>   # some cases, comma-separated
tools/termcapture/run.sh --settings-only <dir>   # the .terminal files only
```

`run.sh` launches the app with `open -W`, so it is its own responsible
process for the permissions, and prints what it logged.
