// TermCapture: opens Terminal.app windows with exact settings, runs a
// command in each, and captures each window as a PNG.
//
//   TermCapture --repo <dir> [--suite <plist>] [--example <path>]
//               [--only <name>[,<name>…]] [--no-capture] [--status <file>]
//               [--settings-only <dir>]   (writes the .terminal files only)
//   TermCapture --check      (asks for both permissions, from the desktop)
//   TermCapture --clean      (removes the profiles runs added to Terminal)
//   TermCapture --child <job.plist>          (run by Terminal, not by hand)
//
// Launch it with `open -W -a TermCapture.app --args …` (see run.sh), so it
// is its own responsible process for the Screen Recording permission.

import AppKit
import ScreenCaptureKit

func log(_ s: String) {
    FileHandle.standardOutput.write((s + "\n").data(using: .utf8)!)
}

struct Options {
    var repo: URL?
    var suite: URL?
    var example: String?
    var only: Set<String>?
    var capture = true
    var status: String?
    var check = false
    var clean = false
    var settingsOnly: URL?
}

func parse(_ args: [String]) throws -> Options {
    var o = Options()
    var it = args.makeIterator()
    func value(_ flag: String) throws -> String {
        guard let v = it.next() else { throw Failure("\(flag) wants a value") }
        return v
    }
    while let a = it.next() {
        switch a {
        case "--repo": o.repo = URL(fileURLWithPath: try value(a)).standardizedFileURL
        case "--suite": o.suite = URL(fileURLWithPath: try value(a)).standardizedFileURL
        case "--example": o.example = try value(a)
        case "--only": o.only = Set(try value(a).split(separator: ",").map(String.init))
        case "--no-capture": o.capture = false
        case "--status": o.status = try value(a)
        case "--check": o.check = true
        case "--clean": o.clean = true
        case "--settings-only": o.settingsOnly = URL(fileURLWithPath: try value(a)).standardizedFileURL
        // LaunchServices may add its own, e.g. -NSDocumentRevisionsDebugMode.
        case let x where x.hasPrefix("-NS") || x.hasPrefix("-Apple"): _ = it.next()
        default: throw Failure("unknown argument \(a)")
        }
    }
    return o
}

let permissionHelp = """
    TermCapture has no Screen Recording permission. In the desktop session:
      1. System Settings > Privacy & Security > Screen & System Audio Recording:
         turn TermCapture on (it was added by this run; if not, click + and
         choose target/termcapture/TermCapture.app).
      2. Run again. An ad hoc signed build loses the permission on every
         rebuild; see tools/termcapture/README.md for a signing certificate.
    """

/// The next `YYYYMMDD_NN_<label>` directory in `area`.
func nextRunDirectory(in area: URL, label: String) throws -> URL {
    try FileManager.default.createDirectory(at: area, withIntermediateDirectories: true)
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyyMMdd"
    let day = f.string(from: Date())
    let existing = (try? FileManager.default.contentsOfDirectory(atPath: area.path)) ?? []
    let used = existing.compactMap { name -> Int? in
        let parts = name.split(separator: "_")
        guard parts.count >= 2, parts[0] == day else { return nil }
        return Int(parts[1])
    }
    let nn = String(format: "%02d", (used.max() ?? 0) + 1)
    let dir = area.appendingPathComponent("\(day)_\(nn)_\(label)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
    return dir
}

func waitFor(_ seconds: Double, _ condition: () -> Bool) async -> Bool {
    let end = Date().addingTimeInterval(seconds)
    while Date() < end {
        if condition() { return true }
        try? await Task.sleep(nanoseconds: 100_000_000)
    }
    return condition()
}

/// One case's result, for the manifest.
struct Result {
    var c: Case
    var file: String
    var scale: Double
    var width: Int
    var height: Int
    var bounds: CGRect
}

/// Opens the case's window, waits for its command, captures it if asked,
/// and closes it.
func runCase(
    _ c: Case, colours: Colours, example: String, repo: URL, work: URL, settingsDir: URL, outDir: URL?
)
    async throws -> Result
{
    let argv = c.command.map { $0 == "$EXAMPLE" ? example : $0 }
    let job = Job(
        argv: argv, directory: repo.path,
        done: work.appendingPathComponent("\(c.name).done").path,
        release: work.appendingPathComponent("\(c.name).release").path)
    let jobURL = work.appendingPathComponent("\(c.name).job.plist")
    try PropertyListEncoder().encode(job).write(to: jobURL)

    // With RunCommandAsShell, Terminal splits CommandString at spaces and
    // runs it directly, as the window's shell: no quoting is possible.
    let words = [Bundle.main.executablePath!, "--child", jobURL.path]
    if words.contains(where: { $0.contains(where: \.isWhitespace) }) {
        throw Failure("\(c.name): a path has a space in it, which CommandString cannot carry")
    }
    let command = words.joined(separator: " ")
    // Terminal adds an opened settings file to its profiles under the
    // file's name, so every case's file has the same name.
    let caseDir = settingsDir.appendingPathComponent(c.name)
    try FileManager.default.createDirectory(at: caseDir, withIntermediateDirectories: true)
    let settingsURL = caseDir.appendingPathComponent("\(profileName).terminal")
    try settingsFile(for: c, colours: colours, command: command).write(to: settingsURL)

    let before = Set(terminalWindows().keys)
    let terminal = URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app")
    let config = NSWorkspace.OpenConfiguration()
    config.activates = true
    _ = try await NSWorkspace.shared.open([settingsURL], withApplicationAt: terminal, configuration: config)

    defer { FileManager.default.createFile(atPath: job.release, contents: Data()) }
    guard await waitFor(30, { FileManager.default.fileExists(atPath: job.done) }) else {
        throw Failure("\(c.name): the command did not finish within 30 s")
    }
    let status = (try? String(contentsOfFile: job.done, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines)
    guard status == "0" else { throw Failure("\(c.name): the command exited with \(status ?? "?")") }

    var id: CGWindowID = 0
    var bounds = CGRect.zero
    _ = await waitFor(5) {
        let new = terminalWindows().filter { !before.contains($0.key) }
        guard new.count == 1, let w = new.first else { return false }
        (id, bounds) = (w.key, w.value)
        return true
    }
    guard id != 0 else { throw Failure("\(c.name): no single new Terminal window") }

    var result = Result(c: c, file: "\(c.name).png", scale: 0, width: 0, height: 0, bounds: bounds)
    if let outDir {
        // Let the window draw, then take captures until two in a row match.
        try await Task.sleep(nanoseconds: 700_000_000)
        var (last, scale) = try await capture(windowID: id, title: windowTitle(c))
        var stable = false
        for _ in 0..<8 {
            try await Task.sleep(nanoseconds: 300_000_000)
            let (next, s) = try await capture(windowID: id, title: windowTitle(c))
            if next == last {
                stable = true
                break
            }
            (last, scale) = (next, s)
        }
        guard stable else { throw Failure("\(c.name): the window never stopped changing") }
        try png(last).write(to: outDir.appendingPathComponent(result.file))
        (result.scale, result.width, result.height) = (scale, last.width, last.height)
    }

    FileManager.default.createFile(atPath: job.release, contents: Data())
    if !(await waitFor(10, { terminalWindows()[id] == nil })) {
        log("warning: \(c.name): the window did not close")
    }
    return result
}

func manifest(_ results: [Result], palettes: [Colours], example: String, suite: URL) -> String {
    var s = """
        # TermCapture run: each image, the Terminal settings it was drawn with,
        # and the exact payload it should decode to. Written by
        # tools/termcapture from \(suite.lastPathComponent); the example was
        # \(example). Images are 8-bit greyscale PNG of the whole window,
        # without its shadow, at `scale` pixels per point. A case's `pair` is
        # the same for its bordered and its plain capture.
        #
        # Colours: a light case has those of Terminal's Basic profile and a
        # dark one Pro's, read from Terminal's preferences, as sRGB
        # "r g b alpha":

        """
    for p in palettes {
        for (key, value) in p.described { s += "#   \(p.profile) \(key): \(value)\n" }
    }
    for r in results {
        let c = r.c
        let profile = c.dark ? "Pro" : "Basic"
        let pair = c.name.replacingOccurrences(of: "-border", with: "").replacingOccurrences(of: "-plain", with: "")
        s += """

            [[case]]
            name = "\(c.name)"
            file = "\(r.file)"
            font = "\(c.font)"
            font_size = \(c.fontSize)
            line_spacing = \(c.lineSpacing)
            character_spacing = \(c.characterSpacing)
            columns = \(c.columns)
            rows = \(c.rows)
            dark = \(c.dark)
            profile = "\(profile)"
            pair = "\(pair)"
            border = \(c.border)
            scale = \(r.scale)
            width = \(r.width)
            height = \(r.height)
            expected = "\(c.expected)"

            """
    }
    return s
}

func appendLog(_ area: URL, _ dir: URL, results: [Result], failures: [String]) throws {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "yyyy-MM-dd HH:mm zzz"
    let name = dir.lastPathComponent
    var entry = "\n## \(f.string(from: Date())) — \(name)\n\n"
    entry += "TermCapture opened \(results.count + failures.count) Terminal.app windows with the settings of "
    entry += "[the manifest](./\(name)/manifest.toml), one per case, ran the QR printer in each and "
    entry += "captured \(results.count) of them as 8-bit greyscale PNG, the whole window without its "
    entry += "shadow, at scale \(Set(results.map(\.scale)).sorted().map { String($0) }.joined(separator: ", ")). "
    entry += "Each image should decode to the case's `expected` payload.\n\n"
    for r in results {
        entry += "- [\(r.c.name)](./\(name)/\(r.file)): \(r.c.font) \(r.c.fontSize) pt, line spacing "
        entry += "\(r.c.lineSpacing), \(r.c.dark ? "dark" : "light"), \(r.c.border ? "with" : "without") "
        entry += "the border, \(r.width) × \(r.height) px.\n"
    }
    for fail in failures { entry += "- Failed: \(fail)\n" }
    let logURL = area.appendingPathComponent("LOG.md")
    if !FileManager.default.fileExists(atPath: logURL.path) {
        try "# TermCapture runs\n".write(to: logURL, atomically: true, encoding: .utf8)
    }
    let h = try FileHandle(forWritingTo: logURL)
    h.seekToEndOfFile()
    h.write(entry.data(using: .utf8)!)
    try h.close()
}

func runSuite(_ o: Options) async throws -> Int32 {
    guard let repo = o.repo else { throw Failure("--repo <dir> is needed") }
    let suiteURL = o.suite ?? repo.appendingPathComponent("tools/termcapture/suite.plist")
    let suite = try PropertyListDecoder().decode(Suite.self, from: Data(contentsOf: suiteURL))
    var example = o.example ?? suite.example
    if !example.hasPrefix("/") { example = repo.appendingPathComponent(example).path }
    guard FileManager.default.isExecutableFile(atPath: example) else {
        throw Failure("the example \(example) is not an executable file")
    }
    let cases = suite.cases.filter { o.only?.contains($0.name) ?? true }
    if let only = o.only, cases.count != only.count {
        throw Failure("--only names a case the suite does not have")
    }
    if let out = o.settingsOnly {
        // Writes each case's settings file, opening nothing.
        registerTerminalFonts()
        for c in cases {
            let dir = out.appendingPathComponent(c.name)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let command = [Bundle.main.executablePath!, "--child", dir.appendingPathComponent("job.plist").path]
            try settingsFile(for: c, colours: try colours(dark: c.dark), command: command.joined(separator: " "))
                .write(to: dir.appendingPathComponent("\(profileName).terminal"))
        }
        log("wrote \(cases.count) settings files under \(out.path)")
        return 0
    }
    if o.capture && !CGPreflightScreenCaptureAccess() {
        _ = CGRequestScreenCaptureAccess()
        log(permissionHelp)
        return 3
    }
    registerTerminalFonts()
    // Read once, before any window opens: Basic for light, Pro for dark.
    let palettes = [try colours(dark: false), try colours(dark: true)]

    let area = repo.appendingPathComponent("out/termcapture")
    let label = suiteURL.deletingPathExtension().lastPathComponent
    let dir: URL? = o.capture ? try nextRunDirectory(in: area, label: label) : nil
    let base = dir ?? FileManager.default.temporaryDirectory.appendingPathComponent("termcapture-\(getpid())")
    let work = base.appendingPathComponent(".work")
    let settingsDir = base.appendingPathComponent("settings")
    try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: settingsDir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: dir == nil ? base : work) }

    var results: [Result] = []
    var failures: [String] = []
    for c in cases {
        do {
            let r = try await runCase(
                c, colours: palettes[c.dark ? 1 : 0], example: example, repo: repo, work: work, settingsDir: settingsDir, outDir: dir)
            results.append(r)
            let b = r.bounds
            log("\(c.name): window \(Int(b.width)) × \(Int(b.height)) pt"
                + (dir == nil ? "" : ", image \(r.width) × \(r.height) px at scale \(r.scale)"))
        } catch {
            failures.append("\(error)")
            log("FAILED \(error)")
        }
    }
    let left = await removeProfiles()
    for l in left { log("left in Terminal: \(l)") }
    if let dir {
        try manifest(results, palettes: palettes, example: example, suite: suiteURL)
            .write(to: dir.appendingPathComponent("manifest.toml"), atomically: true, encoding: .utf8)
        try appendLog(area, dir, results: results, failures: failures)
        log("wrote \(dir.path)")
    }
    return failures.isEmpty ? 0 : 1
}

// MARK: entry

let args = Array(CommandLine.arguments.dropFirst())
if args.first == "--child", args.count == 2 {
    exit(runChild(args[1]))
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
Task {
    var code: Int32 = 2
    var options = Options()
    do {
        options = try parse(args)
        if options.check {
            let ok = CGPreflightScreenCaptureAccess()
            if !ok { _ = CGRequestScreenCaptureAccess() }
            log(ok ? "Screen Recording: allowed." : permissionHelp)
            // Asks in the desktop session; Terminal must be running.
            let automation = automationAllowed(ask: true)
            log(automation == noErr
                ? "Automation of Terminal: allowed."
                : "Automation of Terminal: not allowed (\(automation)). System Settings > Privacy & "
                    + "Security > Automation > TermCapture: turn Terminal on. Without it, the "
                    + "TermCapture profiles a run adds to Terminal stay.")
            code = ok && automation == noErr ? 0 : 3
        } else if options.clean {
            let left = await removeProfiles()
            for l in left { log("left in Terminal: \(l)") }
            code = left.isEmpty ? 0 : 1
        } else {
            code = try await runSuite(options)
        }
    } catch {
        log("termcapture: \(error)")
    }
    if let s = options.status { try? "\(code)\n".write(toFile: s, atomically: true, encoding: .utf8) }
    exit(code)
}
app.run()
