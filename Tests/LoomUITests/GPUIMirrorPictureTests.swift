#if DEBUG && os(macOS)
import AppKit
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import LoomUI

final class GPUIMirrorPictureTests: GPUIPixelTestCase {
    private struct Source {
        var name: String
        var image: CGImage
        var isPlain = false
    }

    private let columns = 56
    private let rows = 68

    private func painted(_ info: UInt32, bytesPerRow: Int = 0, bits: Int = 8, space: CGColorSpace = LoomRasterSpace.sRGB) throws -> CGImage {
        let context = try XCTUnwrap(CGContext(data: nil, width: columns, height: rows, bitsPerComponent: bits, bytesPerRow: bytesPerRow, space: space, bitmapInfo: info))
        for (index, tint) in [color(0.9, 0.2, 0.1), color(0.1, 0.7, 0.3), color(0.2, 0.3, 0.8), color(0.9, 0.8, 0.1)].enumerated() {
            context.setFillColor(tint)
            context.fill(CGRect(x: index % 2 * columns / 2, y: index / 2 * rows / 2, width: columns / 2, height: rows / 2))
        }
        context.setFillColor(color(1, 1, 1, 0.5))
        context.fill(CGRect(x: 10, y: 14, width: 30, height: 40))
        context.clear(CGRect(x: 20, y: 24, width: 10, height: 10))
        return try XCTUnwrap(context.makeImage())
    }

    private func encoded(_ image: CGImage, as type: UTType) throws -> CGImage {
        let data = NSMutableData()
        let destination = try XCTUnwrap(CGImageDestinationCreateWithData(data as CFMutableData, type.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(destination, image, nil)
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        let source = try XCTUnwrap(CGImageSourceCreateWithData(data as CFData, nil))
        return try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil))
    }

    private func sources() throws -> [Source] {
        let sRGB = LoomRasterSpace.sRGB
        let translucent = try painted(LoomBitmap.bgra), opaque = try painted(LoomBitmap.bgrx)
        let padded = columns * 4 + 20
        let noise = Data((0 ..< rows * padded).map { (index: Int) -> UInt8 in UInt8(truncatingIfNeeded: index * 3 + index / padded * 5) })
        let noiseProvider = try XCTUnwrap(CGDataProvider(data: noise as CFData))
        let noisy = try XCTUnwrap(CGImage(width: columns, height: rows, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: padded, space: sRGB,
                                          bitmapInfo: CGBitmapInfo(rawValue: LoomBitmap.bgrx), provider: noiseProvider, decode: nil,
                                          shouldInterpolate: false, intent: .defaultIntent))
        let inverted = try XCTUnwrap(CGImage(width: columns, height: rows, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: padded, space: sRGB,
                                             bitmapInfo: CGBitmapInfo(rawValue: LoomBitmap.bgrx), provider: noiseProvider, decode: [1, 0, 1, 0, 1, 0],
                                             shouldInterpolate: false, intent: .defaultIntent))
        let stripes = Data((0 ..< rows * columns).map { (index: Int) -> UInt8 in index % columns < columns / 2 ? 0 : 255 })
        let stripeProvider = try XCTUnwrap(CGDataProvider(data: stripes as CFData))
        let half = try XCTUnwrap(CGImage(maskWidth: columns, height: rows, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: columns,
                                         provider: stripeProvider, decode: nil, shouldInterpolate: false))
        let palette = try XCTUnwrap(CGColorSpace(indexedBaseSpace: sRGB, last: 3, colorTable: [200, 30, 20, 20, 160, 60, 40, 60, 210, 250, 250, 250]))
        let indices = Data((0 ..< rows * columns).map { (index: Int) -> UInt8 in UInt8(index / 9 % 4) })
        let indexProvider = try XCTUnwrap(CGDataProvider(data: indices as CFData))
        let indexed = try XCTUnwrap(CGImage(width: columns, height: rows, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: columns, space: palette,
                                            bitmapInfo: [], provider: indexProvider, decode: nil, shouldInterpolate: false, intent: .defaultIntent))
        let wideGamut = try XCTUnwrap(CGColorSpace(name: CGColorSpace.displayP3))
        let none = CGImageAlphaInfo.none.rawValue, last = CGImageAlphaInfo.premultipliedLast.rawValue
        return [
            Source(name: "translucent", image: translucent, isPlain: true),
            Source(name: "opaque", image: opaque, isPlain: true),
            Source(name: "wide rows", image: try painted(LoomBitmap.bgra, bytesPerRow: columns * 4 + 64), isPlain: true),
            Source(name: "wide opaque rows", image: try painted(LoomBitmap.bgrx, bytesPerRow: columns * 4 + 64), isPlain: true),
            Source(name: "noise in the padding", image: noisy, isPlain: true),
            Source(name: "cropped", image: try XCTUnwrap(opaque.cropping(to: CGRect(x: 8, y: 6, width: 40, height: 50)))),
            Source(name: "cropped columns", image: try XCTUnwrap(opaque.cropping(to: CGRect(x: 8, y: 0, width: 40, height: rows)))),
            Source(name: "masked", image: try XCTUnwrap(opaque.masking(half))),
            Source(name: "translucent and masked", image: try XCTUnwrap(translucent.masking(half))),
            Source(name: "colour masked", image: try XCTUnwrap(opaque.copy(maskingColorComponents: [20, 30, 170, 185, 70, 80]))),
            Source(name: "inverted", image: inverted),
            Source(name: "other byte order", image: try painted(last)),
            Source(name: "sixteen bits", image: try painted(last | CGBitmapInfo.byteOrder16Little.rawValue, bits: 16)),
            Source(name: "gray", image: try painted(none, space: CGColorSpaceCreateDeviceGray())),
            Source(name: "indexed", image: indexed),
            Source(name: "cmyk", image: try painted(none, space: CGColorSpaceCreateDeviceCMYK())),
            Source(name: "wide gamut", image: try painted(LoomBitmap.bgrx, space: wideGamut)),
            Source(name: "png", image: try encoded(translucent, as: .png)),
            Source(name: "jpeg", image: try encoded(opaque, as: .jpeg)),
        ]
    }

    private func upload(_ image: CGImage) throws -> GPUIImageUpload {
        let layer = CALayer()
        layer.delegate = LoomActionlessDelegate.shared
        layer.frame = CGRect(x: 0, y: 0, width: 20, height: 20)
        layer.contents = image
        let root = makeRoot()
        root.addSublayer(layer)
        let sink = GPUIRecordingSink()
        GPUIMirror().frame(root: root, size: root.bounds.size, scale: 2, time: 1, sink: sink)
        CATransaction.flush()
        return try XCTUnwrap(sink.uploads.first)
    }

    func testOnlyPlainPicturesAreHandedOverAsTheyAre() throws {
        for source in try sources() {
            let image = source.image, name = source.name
            let sent = try upload(image)
            XCTAssertEqual([sent.width, sent.height], [image.width, image.height], name)
            let own = try XCTUnwrap(image.dataProvider?.data as NSData?)
            if source.isPlain {
                XCTAssertTrue(own.bytes == sent.pixels.bytes, name)
                XCTAssertEqual(sent.bytesPerRow, image.bytesPerRow, name)
            }
            let drawn = try XCTUnwrap(CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: image.width * 4,
                                                space: LoomRasterSpace.sRGB, bitmapInfo: LoomBitmap.bgra))
            drawn.interpolationQuality = .none
            drawn.setBlendMode(.copy)
            drawn.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
            let expected = [UInt8](try XCTUnwrap(drawn.makeImage()?.dataProvider?.data as Data?)), bytes = sent.bytes
            var different = 0
            for y in 0 ..< image.height {
                for x in 0 ..< image.width {
                    let index = y * sent.bytesPerRow + x * 4, other = (y * image.width + x) * 4
                    let alpha = sent.isOpaque ? 255 : bytes[index + 3]
                    if bytes[index ..< index + 3] != expected[other ..< other + 3] || alpha != expected[other + 3] { different += 1 }
                }
            }
            XCTAssertEqual(different, 0, name)
        }
    }

    func testPicturesOfEveryKindMatchCoreAnimation() throws {
        let all = try sources()
        for (part, group) in [all.prefix(10), all.dropFirst(10)].enumerated() {
            let root = makeRoot()
            for (index, source) in group.enumerated() {
                let frame = CGRect(x: 2 + index % 5 * 31, y: 4 + index / 5 * 56, width: source.image.width / 2, height: source.image.height / 2)
                box(frame, color(0.6, 0.6, 0.6), in: root).contents = source.image
            }
            try compare(root, "pictures-\(part)", allowed: 0.002)
        }
    }

    private func veil(_ side: Int, _ level: Int, then later: Int? = nil) throws -> CGImage {
        let context = try XCTUnwrap(CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                                              space: LoomRasterSpace.sRGB, bitmapInfo: LoomBitmap.bgra))
        context.setBlendMode(.copy)
        context.setFillColor(color(1, 1, 1, CGFloat(level) / 255))
        context.fill(CGRect(x: 0, y: 0, width: side, height: side))
        let image = try XCTUnwrap(context.makeImage())
        if let later {
            context.setFillColor(color(1, 1, 1, CGFloat(later) / 255))
            context.fill(CGRect(x: 0, y: 0, width: side, height: side))
        }
        return image
    }

    func testPixelsStayAsTheyWereSentWhenTheirPictureIsGone() throws {
        for side in [16, 100, 700] {
            var sent: [NSData] = []
            weak var picture: CGImage?
            for level in 1 ... 8 {
                try autoreleasepool {
                    let image = try veil(side, level * 20, then: 250)
                    picture = image
                    sent.append(try upload(image).pixels)
                }
            }
            for level in 0 ..< 16 {
                try autoreleasepool { _ = try upload(veil(side, level)) }
            }
            XCTAssertNil(picture)
            for (index, pixels) in sent.enumerated() {
                let bytes = pixels as Data, first = try XCTUnwrap(bytes.first)
                XCTAssertEqual(Int(first), (index + 1) * 20, accuracy: 1, "\(side) \(index)")
                XCTAssertTrue(bytes == Data(repeating: first, count: side * side * 4), "\(side) \(index)")
            }
        }
    }

    func testARenderedFrameNeedsNothingButItsOwnPictures() throws {
        guard let path = ProcessInfo.processInfo.environment["LOOM_GPUI_BUNDLE"] else { throw XCTSkip("set LOOM_GPUI_BUNDLE to the bundle built by Devkit/gpui/build.sh") }
        let bridge = try XCTUnwrap(Bundle(path: path)?.principalClass as? ValueTransformer.Type).init()
        var state: UInt64 = 7
        func next(_ count: Int) -> Int {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            return Int(state >> 33) % count
        }
        for round in 0 ..< 24 {
            let levels = (0 ..< 4).map { _ in 1 + next(250) }
            let frame = try autoreleasepool { () -> GPUIMirrorFrame in
                let root = CALayer()
                root.isGeometryFlipped = true
                root.frame = CGRect(x: 0, y: 0, width: 64, height: 16)
                for (index, level) in levels.enumerated() {
                    let layer = CALayer()
                    layer.delegate = LoomActionlessDelegate.shared
                    layer.frame = CGRect(x: index * 16, y: 0, width: 16, height: 16)
                    layer.contents = try veil(8 + next(300), level, then: 255 - level)
                    root.addSublayer(layer)
                }
                return GPUIMirror().frame(root: root, size: root.bounds.size, scale: 1, time: 1)
            }
            XCTAssertEqual(frame.pictures.count, 4)
            for _ in 0 ..< 3 {
                try autoreleasepool { _ = try veil(8 + next(300), 0) }
            }
            let request: [Any] = ["render", 64, 16, 1.0, frame.data, frame.pictures]
            let pixels = [UInt8](try XCTUnwrap(bridge.transformedValue(request) as? Data))
            for (index, level) in levels.enumerated() {
                XCTAssertEqual(Int(pixels[(8 * 64 + index * 16 + 8) * 4 + 3]), level, accuracy: 1, "round \(round) picture \(index)")
            }
        }
    }

    func testTheRendererLetsGoOfPicturesItHasUploaded() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["LOOM_GPUI_BUNDLE"] == nil, "needs LOOM_GPUI_BUNDLE")
        try XCTSkipIf(MTLCreateSystemDefaultDevice() == nil, "needs Metal")
        let layer = CAMetalLayer()
        let handle = try XCTUnwrap(LoomGPUIRenderer.call(["create", layer, 64, 64, 1]) as? NSNumber)
        XCTAssertNotEqual(handle.uint64Value, 0)
        defer { _ = LoomGPUIRenderer.call(["destroy", handle]) }
        let sent = NSHashTable<NSData>.weakObjects()
        func waiting() -> Int { autoreleasepool { sent.allObjects.count } }
        let encoder = GPUIDisplayEncoder()
        for round in 1 ... 40 {
            try autoreleasepool {
                encoder.begin(sequence: UInt64(round), time: 0)
                encoder.register(try upload(veil(200 + round, round)))
                encoder.end()
                let data = encoder.take(), pictures = encoder.takePictures()
                sent.add(pictures[0])
                XCTAssertTrue(LoomGPUIRenderer.succeeds(["submit", handle, data, pictures]), "round \(round)")
            }
        }
        let deadline = Date(timeIntervalSinceNow: 10)
        while waiting() > 0, Date() < deadline { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
        XCTAssertEqual(waiting(), 0)
        let last = GPUIMirror().frame(root: makeRoot(), size: size, scale: 1, time: 1)
        XCTAssertTrue(LoomGPUIRenderer.succeeds(["submit", handle, last.data, last.pictures]))
    }
}
#endif
