// Capturing one window with ScreenCaptureKit, and writing it as an 8-bit
// greyscale PNG with no metadata: only IHDR, IDAT and IEND.

import Compression
import CoreGraphics
import Foundation
import ScreenCaptureKit

/// An 8-bit greyscale image.
struct Grey: Equatable {
    var width: Int
    var height: Int
    var pixels: [UInt8]
}

/// Terminal's on-screen windows: ID and bounds in points. Readable without
/// the Screen Recording permission; window titles are not.
func terminalWindows() -> [CGWindowID: CGRect] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    var out: [CGWindowID: CGRect] = [:]
    for w in list {
        guard (w[kCGWindowOwnerName as String] as? String) == "Terminal",
            (w[kCGWindowLayer as String] as? Int) == 0,
            let id = w[kCGWindowNumber as String] as? CGWindowID,
            let b = w[kCGWindowBounds as String] as? [String: Any],
            let rect = CGRect(dictionaryRepresentation: b as CFDictionary)
        else { continue }
        out[id] = rect
    }
    return out
}

/// Captures window `id` at its backing scale, without its shadow. Returns
/// the image and the scale. Checks the title if one is given.
func capture(windowID id: CGWindowID, title: String) async throws -> (Grey, Double) {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    guard let window = content.windows.first(where: { $0.windowID == id }) else {
        throw Failure("window \(id) is not shareable")
    }
    if window.title != title {
        throw Failure("window \(id) is titled \(window.title ?? "nothing"), not \(title)")
    }
    let filter = SCContentFilter(desktopIndependentWindow: window)
    let scale = Double(filter.pointPixelScale)
    let config = SCStreamConfiguration()
    config.width = Int((filter.contentRect.width * CGFloat(scale)).rounded())
    config.height = Int((filter.contentRect.height * CGFloat(scale)).rounded())
    config.showsCursor = false
    config.ignoreShadowsSingleWindow = true
    config.captureResolution = .best
    config.colorSpaceName = CGColorSpace.sRGB
    let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
    return (try greyscale(image), scale)
}

/// Luma, BT.601 weights over sRGB values, of the image composited on black
/// (the window's rounded corners are transparent).
func greyscale(_ image: CGImage) throws -> Grey {
    let (w, h) = (image.width, image.height)
    var rgba = [UInt8](repeating: 0, count: w * h * 4)
    let drawn = rgba.withUnsafeMutableBytes { buf -> Bool in
        guard let ctx = CGContext(
            data: buf.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
            space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return false }
        ctx.interpolationQuality = .none
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
        return true
    }
    guard drawn else { throw Failure("cannot draw the capture") }
    var out = [UInt8](repeating: 0, count: w * h)
    for i in 0..<(w * h) {
        let (r, g, b) = (UInt32(rgba[4 * i]), UInt32(rgba[4 * i + 1]), UInt32(rgba[4 * i + 2]))
        out[i] = UInt8((77 * r + 150 * g + 29 * b + 128) >> 8)
    }
    return Grey(width: w, height: h, pixels: out)
}

// MARK: PNG

private let crcTable: [UInt32] = (0..<256).map { n in
    var c = UInt32(n)
    for _ in 0..<8 { c = c & 1 != 0 ? 0xEDB8_8320 ^ (c >> 1) : c >> 1 }
    return c
}

private func crc32(_ bytes: [UInt8]) -> UInt32 {
    var c: UInt32 = 0xFFFF_FFFF
    for b in bytes { c = crcTable[Int((c ^ UInt32(b)) & 0xFF)] ^ (c >> 8) }
    return c ^ 0xFFFF_FFFF
}

private func be32(_ v: UInt32) -> [UInt8] {
    [UInt8(v >> 24), UInt8((v >> 16) & 0xFF), UInt8((v >> 8) & 0xFF), UInt8(v & 0xFF)]
}

private func chunk(_ type: String, _ data: [UInt8]) -> [UInt8] {
    let body = Array(type.utf8) + data
    return be32(UInt32(data.count)) + body + be32(crc32(body))
}

/// A zlib stream (RFC 1950) around Compression's raw DEFLATE.
private func zlib(_ input: [UInt8]) throws -> [UInt8] {
    let capacity = input.count + input.count / 10 + 1024
    var out = [UInt8](repeating: 0, count: capacity)
    let n = compression_encode_buffer(&out, capacity, input, input.count, nil, COMPRESSION_ZLIB)
    guard n > 0 else { throw Failure("deflate failed") }
    var (a, b): (UInt32, UInt32) = (1, 0)
    for byte in input {
        a = (a + UInt32(byte)) % 65521
        b = (b + a) % 65521
    }
    return [0x78, 0x01] + out[0..<n] + be32((b << 16) | a)
}

/// The image as a PNG of IHDR, IDAT and IEND only: 8-bit greyscale, no
/// interlace, filter 0 on every row.
func png(_ g: Grey) throws -> Data {
    var raw = [UInt8]()
    raw.reserveCapacity((g.width + 1) * g.height)
    for y in 0..<g.height {
        raw.append(0)
        raw.append(contentsOf: g.pixels[(y * g.width)..<((y + 1) * g.width)])
    }
    let ihdr = be32(UInt32(g.width)) + be32(UInt32(g.height)) + [8, 0, 0, 0, 0]
    let bytes: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        + chunk("IHDR", ihdr) + chunk("IDAT", try zlib(raw)) + chunk("IEND", [])
    return Data(bytes)
}
