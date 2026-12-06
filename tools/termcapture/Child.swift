// The part that runs inside the Terminal window: `TermCapture --child
// <job.plist>`. It clears the screen, hides the cursor, runs the case's
// argv without a shell, then says it is done by writing a file, and waits
// to be released. Nothing it prints besides the command's own output stays
// on the screen, so the window shows exactly what the command printed.

import Foundation

/// What the capturing side hands the child.
struct Job: Codable {
    var argv: [String]
    var directory: String
    /// Written with the command's exit status when it has finished.
    var done: String
    /// The child exits, closing the window, once this file exists.
    var release: String
}

func runChild(_ jobPath: String) -> Int32 {
    guard let data = FileManager.default.contents(atPath: jobPath),
        let job = try? PropertyListDecoder().decode(Job.self, from: data), !job.argv.isEmpty
    else {
        FileHandle.standardError.write("termcapture: cannot read \(jobPath)\n".data(using: .utf8)!)
        sleep(30)
        return 1
    }
    // Hide the cursor, home it, clear the screen and the scrollback.
    FileHandle.standardOutput.write("\u{1b}[?25l\u{1b}[H\u{1b}[2J\u{1b}[3J".data(using: .utf8)!)

    var status: Int32 = 127
    let process = Process()
    process.executableURL = URL(fileURLWithPath: job.argv[0])
    process.arguments = Array(job.argv.dropFirst())
    process.currentDirectoryURL = URL(fileURLWithPath: job.directory)
    do {
        try process.run()
        process.waitUntilExit()
        status = process.terminationStatus
    } catch {
        FileHandle.standardError.write("termcapture: cannot run \(job.argv[0]): \(error)\n".data(using: .utf8)!)
    }
    FileManager.default.createFile(atPath: job.done, contents: "\(status)\n".data(using: .utf8))

    // Wait to be released, at most 10 minutes.
    for _ in 0..<6000 {
        if FileManager.default.fileExists(atPath: job.release) { break }
        usleep(100_000)
    }
    return 0
}
