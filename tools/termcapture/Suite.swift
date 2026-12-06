// The suite file, and the Terminal settings file written for each case.

import AppKit
import CoreText

/// `suite.plist`: the example's path and the cases.
struct Suite: Decodable {
    /// What `$EXAMPLE` in a case's command stands for: a path relative to
    /// the repository root, or absolute.
    var example: String
    var cases: [Case]
}

/// One window to open and capture.
struct Case: Decodable {
    var name: String
    /// A PostScript name, e.g. `Menlo-Regular` or `SFMono-Regular`.
    var font: String
    var fontSize: Double
    /// Terminal's `FontHeightSpacing`: 1.0 is the font's own line height.
    var lineSpacing: Double
    /// Terminal's `FontWidthSpacing`.
    var characterSpacing: Double
    var columns: Int
    var rows: Int
    /// A black background with white text, or white with black.
    var dark: Bool
    /// The argv to run, without a shell. `$EXAMPLE` is replaced by the
    /// example's path.
    var command: [String]
    /// The exact payload the image should decode to.
    var expected: String

    var border: Bool { command.contains("--border") }
}

/// The name every settings file carries. Terminal adds an opened settings
/// file to its profiles under this name; it is removed after a run.
let profileName = "TermCapture"

/// The window title for a case. Unique on the screen while it is open.
func windowTitle(_ c: Case) -> String { "termcapture \(c.name)" }

/// Makes the fonts Terminal bundles (SF Mono) available to this process,
/// so `NSFont(name:size:)` can build them for the archive.
func registerTerminalFonts() {
    let dir = URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app/Contents/Resources/Fonts")
    guard let urls = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil) else {
        return
    }
    CTFontManagerRegisterFontURLs(urls as CFArray, .process, false, nil)
}

private func archived(_ object: Any) throws -> Data {
    try NSKeyedArchiver.archivedData(withRootObject: object, requiringSecureCoding: false)
}

private func grey(_ v: CGFloat) -> NSColor { NSColor(srgbRed: v, green: v, blue: v, alpha: 1) }

/// The colour keys a case's settings take from a Terminal profile.
let colourKeys = [
    "BackgroundColor", "TextColor", "TextBoldColor", "CursorColor", "SelectionColor",
    "ANSIBlackColor", "ANSIRedColor", "ANSIGreenColor", "ANSIYellowColor", "ANSIBlueColor",
    "ANSIMagentaColor", "ANSICyanColor", "ANSIWhiteColor", "ANSIBrightBlackColor",
    "ANSIBrightRedColor", "ANSIBrightGreenColor", "ANSIBrightYellowColor", "ANSIBrightBlueColor",
    "ANSIBrightMagentaColor", "ANSIBrightCyanColor", "ANSIBrightWhiteColor",
]

/// The colours of a case: those of Terminal's own profile, Basic for a
/// light window and Pro for a dark one, read from Terminal's preferences.
struct Colours {
    var profile: String
    /// Each colour key: the profile's archived colour, as stored.
    var settings: [String: Data] = [:]
    /// Each key, as "r g b a" in sRGB, or where it came from instead.
    var described: [(String, String)] = []
}

private func describe(_ data: Data) -> String {
    guard let c = try? NSKeyedUnarchiver.unarchivedObject(ofClass: NSColor.self, from: data),
        let s = c.usingColorSpace(.sRGB)
    else { return "unreadable" }
    return String(format: "%.4f %.4f %.4f %.3f", s.redComponent, s.greenComponent, s.blueComponent, s.alphaComponent)
}

/// Reads the colours of the profile for a light or dark case. A key the
/// profile does not store: the background and text colours become pure
/// white and black (light) or black and white (dark); an ANSI colour is
/// left out, so Terminal draws it with its own default, as it does for
/// the profile itself.
func colours(dark: Bool) throws -> Colours {
    let profile = dark ? "Pro" : "Basic"
    let all = UserDefaults(suiteName: "com.apple.Terminal")?.dictionary(forKey: "Window Settings")
    guard let stored = all?[profile] as? [String: Any] else {
        throw Failure("Terminal has no profile named \(profile)")
    }
    var out = Colours(profile: profile)
    let (bg, fg): (CGFloat, CGFloat) = dark ? (0, 1) : (1, 0)
    let fallback: [String: CGFloat] = [
        "BackgroundColor": bg, "TextColor": fg, "TextBoldColor": fg, "CursorColor": fg,
        "SelectionColor": 0.5,
    ]
    for key in colourKeys {
        if let data = stored[key] as? Data {
            out.settings[key] = data
            out.described.append((key, describe(data)))
        } else if let v = fallback[key] {
            let data = try archived(grey(v))
            out.settings[key] = data
            out.described.append((key, "\(describe(data)) (\(profile) stores none)"))
        } else {
            out.described.append((key, "Terminal's default (\(profile) stores none)"))
        }
    }
    return out
}

/// The `.terminal` settings file for a case: a plist Terminal opens as a
/// new window with exactly these settings. `command` is the shell command
/// line Terminal runs in place of the login shell.
func settingsFile(for c: Case, colours: Colours, command: String) throws -> Data {
    guard let font = NSFont(name: c.font, size: CGFloat(c.fontSize)) else {
        throw Failure("no font named \(c.font)")
    }
    let settings: [String: Any] = [
        "name": profileName,
        "type": "Window Settings",
        "ProfileCurrentVersion": 2.07,
        "Font": try archived(font),
        "FontAntialias": true,
        "FontWidthSpacing": c.characterSpacing,
        "FontHeightSpacing": c.lineSpacing,
        "columnCount": c.columns,
        "rowCount": c.rows,
        "UseBrightBold": false,
        "BackgroundBlur": 0.0,
        "BackgroundSettingsForInactiveWindows": false,
        "CursorBlink": false,
        "CommandString": command,
        "RunCommandAsShell": true,
        // 0: close the window when the command exits.
        "shellExitAction": 0,
        // 0: never ask before closing.
        "warnOnShellCloseAction": 0,
        "WindowTitle": windowTitle(c),
        "ShowActiveProcessInTitle": false,
        "ShowActiveProcessArgumentsInTitle": false,
        "ShowCommandKeyInTitle": false,
        "ShowDimensionsInTitle": false,
        "ShowShellCommandInTitle": false,
        "ShowTTYNameInTitle": false,
        "ShowWindowSettingsNameInTitle": false,
        "ShowRepresentedURLInTitle": false,
        "ShowRepresentedURLPathInTitle": false,
        "Bell": false,
        "VisualBell": false,
    ]
    var all = settings
    for (key, data) in colours.settings { all[key] = data }
    return try PropertyListSerialization.data(fromPropertyList: all, format: .xml, options: 0)
}

/// Single-quotes a word for the shell Terminal hands `CommandString` to.
func shellQuoted(_ s: String) -> String {
    "'" + s.replacingOccurrences(of: "'", with: "'\\''") + "'"
}

struct Failure: Error, CustomStringConvertible {
    var description: String
    init(_ d: String) { description = d }
}
