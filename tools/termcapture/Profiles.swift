// Cleaning up after a run. Terminal adds every settings file it opens to
// its profiles, named after the file: `TermCapture`, then `TermCapture 1`,
// `TermCapture 2` and so on while one of that name exists. It also saves
// each window's frame as `NSWindow Frame TTWindow <profile>` in its
// preferences. Both are removed here; nothing else of Terminal's is
// touched.

import AppKit
import CoreServices

/// A profile this tool made: `TermCapture` or `TermCapture <n>`.
func isOurProfile(_ name: String) -> Bool {
    guard name.hasPrefix(profileName) else { return false }
    let rest = name.dropFirst(profileName.count)
    return rest.isEmpty || (rest.first == " " && rest.dropFirst().allSatisfy(\.isNumber) && rest.count > 1)
}

/// Whether TermCapture may send Terminal Apple events. Asks the user, in
/// the desktop session, only when `ask` is set.
func automationAllowed(ask: Bool) -> OSStatus {
    var address = AEAddressDesc()
    let bundleID = "com.apple.Terminal"
    _ = bundleID.withCString { AECreateDesc(DescType(typeApplicationBundleID), $0, bundleID.utf8.count, &address) }
    defer { AEDisposeDesc(&address) }
    return AEDeterminePermissionToAutomateTarget(&address, AEEventClass(typeWildCard), AEEventID(typeWildCard), ask)
}

@MainActor
private func appleScript(_ source: String) -> (NSAppleEventDescriptor?, String?) {
    var error: NSDictionary?
    let result = NSAppleScript(source: source)?.executeAndReturnError(&error)
    return (result, error.map { "\($0[NSAppleScript.errorMessage] ?? $0)" })
}

/// Deletes this tool's profiles from Terminal (by AppleScript, which
/// needs the Automation permission) and their saved window frames (from
/// Terminal's preferences). Returns what is left, if anything.
@MainActor
func removeProfiles() -> [String] {
    var left: [String] = []
    let status = automationAllowed(ask: false)
    if status != noErr {
        left.append(
            "Terminal's profiles named TermCapture… stay: no Automation permission (\(status)); "
                + "run `TermCapture --check` from the desktop once to grant it")
    } else {
        let (names, error) = appleScript(
            "with timeout of 20 seconds\ntell application \"Terminal\" to get name of every settings set\nend timeout")
        if let error {
            left.append("Terminal's profiles named TermCapture… stay: \(error)")
        } else if let names {
            for i in stride(from: 1, through: names.numberOfItems, by: 1) {
                guard let name = names.atIndex(i)?.stringValue, isOurProfile(name) else { continue }
                let (_, error) = appleScript(
                    "with timeout of 20 seconds\ntell application \"Terminal\" to delete settings set \"\(name)\"\nend timeout")
                if let error { left.append("profile \(name): \(error)") }
            }
        }
    }
    let domain = "com.apple.Terminal" as CFString
    let frame = "NSWindow Frame TTWindow "
    let keys = CFPreferencesCopyKeyList(domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost) as? [String] ?? []
    for key in keys where key.hasPrefix(frame) && isOurProfile(String(key.dropFirst(frame.count))) {
        CFPreferencesSetValue(key as CFString, nil, domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)
    }
    CFPreferencesSynchronize(domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)
    return left
}
