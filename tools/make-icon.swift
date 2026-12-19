// Draws the Turlupin app icon.
//
//   swift tools/make-icon.swift assets
//
// Writes icon-macos.png (the tile inset on a transparent canvas, as macOS
// draws icons), AppIcon.icns, which stops at 512 px to keep the app small, and
// the browser extension's icons in extension/icons.
// The mark is a railway switch: one track that splits in two, with the chosen
// route lit.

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
let idle = CGColor(red: 0.33, green: 0.36, blue: 0.44, alpha: 1)  // #545C70

let outputDir = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "assets"

enum Mark {
    static let stroke: CGFloat = 92
    static let foot = CGPoint(x: centre, y: 230)
    static let split = CGPoint(x: centre, y: 470)
    static let left = CGPoint(x: centre - 190, y: 790)
    static let right = CGPoint(x: centre + 190, y: 790)

    static func branch(to end: CGPoint) -> CGPath {
        let path = CGMutablePath()
        path.move(to: split)
        path.addCurve(
            to: end,
            control1: CGPoint(x: split.x, y: split.y + 150),
            control2: CGPoint(x: end.x, y: end.y - 170)
        )
        return path.copy(strokingWithWidth: stroke, lineCap: .round, lineJoin: .round, miterLimit: 10)
    }

    static var lit: CGPath {
        let path = CGMutablePath()
        path.move(to: foot)
        path.addLine(to: split)
        let stem = path.copy(strokingWithWidth: stroke, lineCap: .round, lineJoin: .round, miterLimit: 10)
        let both = CGMutablePath()
        both.addPath(stem)
        both.addPath(branch(to: right))
        return both
    }
}

func gradient(_ colors: [CGColor]) -> CGGradient {
    CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors as CFArray, locations: nil)!
}

func render(_ pixels: Int, inset: CGFloat, radius: CGFloat) -> CGImage {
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

    // The route not taken, drawn first so the lit one covers the join.
    context.saveGState()
    context.addPath(Mark.branch(to: Mark.left))
    context.setFillColor(idle)
    context.fillPath()
    context.restoreGState()

    context.saveGState()
    context.addPath(Mark.lit)
    context.clip()
    context.drawLinearGradient(
        gradient([markTop, markBottom]),
        start: CGPoint(x: 0, y: Mark.right.y + Mark.stroke / 2),
        end: CGPoint(x: 0, y: Mark.foot.y - Mark.stroke / 2), options: []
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

// macOS: an 824 pt body on the 1024 grid.
write(render(1024, inset: 100, radius: 185), to: output.appending(path: "icon-macos.png"))
for size in [16, 32, 128, 256] {
    write(render(size, inset: 100, radius: 185), to: iconset.appending(path: "icon_\(size)x\(size).png"))
    write(render(size * 2, inset: 100, radius: 185), to: iconset.appending(path: "icon_\(size)x\(size)@2x.png"))
}
// The extension's icons fill their square, as browser toolbar icons do.
let extensionIcons = URL(filePath: "extension/icons")
try FileManager.default.createDirectory(at: extensionIcons, withIntermediateDirectories: true)
for size in [16, 32, 48, 128] {
    write(render(size, inset: 0, radius: 225), to: extensionIcons.appending(path: "icon-\(size).png"))
}

let iconutil = Process()
iconutil.executableURL = URL(filePath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", output.appending(path: "AppIcon.icns").path]
try iconutil.run()
iconutil.waitUntilExit()
print("wrote \(output.path)")
