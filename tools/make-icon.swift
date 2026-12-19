// Draws the Turlupin app icon.
//
//   swift tools/make-icon.swift assets
//
// Writes icon-macos.png (the tile inset on a transparent canvas, as macOS
// draws icons), AppIcon.icns, which stops at 512 px to keep the app small, and
// the browser extension's icons in extension/icons.
// The mark is Turlupin's handlebar moustache, read as a fork: one start and 2 ways,
// the chosen one lit orange, the other grey.

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let grid: CGFloat = 1024
let centre = grid / 2

let groundTop = CGColor(red: 0.086, green: 0.098, blue: 0.133, alpha: 1)  // #161922
let groundBottom = CGColor(red: 0.059, green: 0.067, blue: 0.082, alpha: 1)  // #0F1115
let markTop = CGColor(red: 1.000, green: 0.812, blue: 0.490, alpha: 1)  // #FFCF7D
let markBottom = CGColor(red: 0.969, green: 0.600, blue: 0.384, alpha: 1)  // #F79962
let idle = CGColor(red: 0.42, green: 0.45, blue: 0.53, alpha: 1)  // #6B7387

let outputDir = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "assets"

enum Mark {
    static let stroke: CGFloat = 88

    /// One half, from high under the nose, sloping down and out, then curling up and
    /// back in. `side` is 1 for the right half and -1 for the left one.
    static func half(_ side: CGFloat) -> CGPath {
        let x = { (v: CGFloat) in centre + side * v }
        let path = CGMutablePath()
        path.move(to: CGPoint(x: x(0), y: 560))
        path.addCurve(
            to: CGPoint(x: x(230), y: 450),
            control1: CGPoint(x: x(60), y: 560), control2: CGPoint(x: x(130), y: 450))
        path.addCurve(
            to: CGPoint(x: x(330), y: 560),
            control1: CGPoint(x: x(300), y: 450), control2: CGPoint(x: x(340), y: 500))
        path.addCurve(
            to: CGPoint(x: x(250), y: 590),
            control1: CGPoint(x: x(322), y: 610), control2: CGPoint(x: x(270), y: 625))
        return path.copy(strokingWithWidth: stroke, lineCap: .round, lineJoin: .round, miterLimit: 10)
    }

    static let left = half(-1)
    static let right = half(1)
    static var bounds: CGRect { left.boundingBoxOfPath.union(right.boundingBoxOfPath) }
}

func gradient(_ colors: [CGColor]) -> CGGradient {
    CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors as CFArray, locations: nil)!
}

func render(_ pixels: Int, inset: CGFloat, radius: CGFloat, markScale: CGFloat) -> CGImage {
    let context = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    context.interpolationQuality = .high
    context.scaleBy(x: CGFloat(pixels) / grid, y: CGFloat(pixels) / grid)

    let body = CGRect(x: inset, y: inset, width: grid - inset * 2, height: grid - inset * 2)
    let tile = CGPath(roundedRect: body, cornerWidth: radius, cornerHeight: radius, transform: nil)

    context.saveGState()
    context.addPath(tile)
    context.clip()
    context.drawLinearGradient(
        gradient([groundTop, groundBottom]),
        start: CGPoint(x: 0, y: body.maxY), end: CGPoint(x: 0, y: body.minY), options: []
    )
    context.drawRadialGradient(
        gradient([
            CGColor(red: 0.969, green: 0.600, blue: 0.384, alpha: 0.16),
            CGColor(red: 0.969, green: 0.600, blue: 0.384, alpha: 0),
        ]),
        startCenter: CGPoint(x: centre, y: centre), startRadius: 100,
        endCenter: CGPoint(x: centre, y: centre), endRadius: 520, options: [.drawsBeforeStartLocation]
    )
    context.restoreGState()

    context.saveGState()
    context.addPath(tile)
    context.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.09))
    context.setLineWidth(3)
    context.strokePath()
    context.restoreGState()

    // Centre the mark on the tile, from its real bounding box, at its share of the tile.
    let box = Mark.bounds
    context.translateBy(x: centre, y: centre)
    context.scaleBy(x: markScale, y: markScale)
    context.translateBy(x: -box.midX, y: -box.midY)

    // The way not taken, drawn first so the lit half covers the joint in the middle.
    context.saveGState()
    context.addPath(Mark.left)
    context.setFillColor(idle)
    context.fillPath()
    context.restoreGState()

    context.saveGState()
    context.addPath(Mark.right)
    context.clip()
    context.drawLinearGradient(
        gradient([markTop, markBottom]),
        start: CGPoint(x: 0, y: box.maxY), end: CGPoint(x: 0, y: box.minY),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
    )
    context.restoreGState()
    return context.makeImage()!
}

func write(_ image: CGImage, to url: URL) {
    let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else { fatalError("cannot write \(url.path)") }
}

let output = URL(filePath: outputDir)
let iconset = FileManager.default.temporaryDirectory.appending(path: "AppIcon.iconset")
try? FileManager.default.removeItem(at: iconset)
try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)

// macOS: an 824 pt body on the 1024 grid, with room around the mark.
let app = { (size: Int) in render(size, inset: 100, radius: 185, markScale: 0.85) }
write(app(1024), to: output.appending(path: "icon-macos.png"))
for size in [16, 32, 128, 256] {
    write(app(size), to: iconset.appending(path: "icon_\(size)x\(size).png"))
    write(app(size * 2), to: iconset.appending(path: "icon_\(size)x\(size)@2x.png"))
}
// The extension's icons fill their square, as browser toolbar icons do, and the
// mark is larger, to stay bold at 16 px.
let extensionIcons = URL(filePath: "extension/icons")
try FileManager.default.createDirectory(at: extensionIcons, withIntermediateDirectories: true)
for size in [16, 32, 48, 128] {
    write(render(size, inset: 0, radius: 225, markScale: 1.1), to: extensionIcons.appending(path: "icon-\(size).png"))
}

let iconutil = Process()
iconutil.executableURL = URL(filePath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", output.appending(path: "AppIcon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()
print("wrote \(output.path)")
