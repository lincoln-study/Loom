import Foundation
import LoomUI
import LoomWireBytes
import XCTest
@testable import LoomGLTF

extension GLTFPNG.Image {
    func fitted(_ limit: Int) -> Self {
        Self.render(width: width, height: height, maxDimension: limit) { y, buffer, start in
            let count = width * 4
            buffer.replaceSubrange(start..<(start + count), with: pixels[(y * count)..<((y + 1) * count)])
        }
    }

    func checkTextureSizes(_ bytes: [UInt8], named name: String) throws {
        for limit in [1, 3, 7, 32] {
            let expected = fitted(limit)
            let texture = try XCTUnwrap(GLTFTextureDecoder.rgba(Data(bytes), maxDimension: limit, maxSourcePixels: width * height), name)
            XCTAssertEqual([texture.width, texture.height], [expected.width, expected.height], "\(name) at \(limit)")
            XCTAssertEqual(Array(texture.pixels), expected.pixels, "\(name) at \(limit)")
        }
    }
}

final class GLTFPNGTests: XCTestCase {
    private struct Sample {
        let name: String
        let width: Int
        let height: Int
        let checksum: UInt32
        let png: String
    }

    private let samples = [
        Sample(name: "grayWithAlpha", width: 5, height: 5, checksum: 0x1A2A0F66, png: "iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAQAAAAnZu5uAAAAI0lEQVR4XgE3AMj/BCgg+G2CDH6HAIQANLBZWSCNoa4gcgGNcuzn+Uwat8sAAAAfSURBVMYbf3z7AcsQRGx+ESDlrMwEV2JK9vz2/QDH4ns0Gb3aEJYUAAAAAElFTkSuQmCC"),
        Sample(name: "deepColor", width: 6, height: 5, checksum: 0xC5FC33C0, png: "iVBORw0KGgoAAAANSUhEUgAAAAYAAAAFEAIAAAC5qtbyAAAABnRSTlPCPpR5j1J86y+5AAAAN0lEQVR4XgG5AEb/AsI+lHmPUiSzS92nNbTIUu60yGWTtMgEFMI++xa0yLTIwj5QgQSDr5eHwS9QDjZBdEQsiwAAAI1JREFULvDXTO/H0rkvMpwATG2OQ+Bjt5dkAH8gACIDQBx/eShBkFhIpVvd08gLGjnfmPbeBAsaEuk3LNEVQJqv+WgwAx84BkXlqh3vq8HW8+wl7DU1Zhsqcr2JXY9VoEeEf+ccqXaDBgJyvd4BN09tK+w6V/IcB3K9nLnTnz3nh8ufc22E8opTcugeEARTx1V5K+JVRgAAAABJRU5ErkJggg=="),
        Sample(name: "blackAndWhite", width: 9, height: 7, checksum: 0x4CBB1D53, png: "iVBORw0KGgoAAAANSUhEUgAAAAkAAAAHAQAAAADy4FrNAAAAGUlEQVR4XmNcepvhawPTfgYW1TMMGQwMmg1Mlg0AQ9DdQAAAAARJREFUUOgGeflcB6MAAAAASUVORK5CYII="),
        Sample(name: "interlacedColor", width: 5, height: 5, checksum: 0x46DF3865, png: "iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAYAAAH6aBZzAAAAd0lEQVR4XgFvAJD/AZxdPj4DGfdMTANMa0w+a/UmaATfXTQ+BF/v1w4BPkA1XR8d/67h7xgzA0ycPrLlDz5EAEw6E9tXTIELAr8i+GPnJstBA8ALmV3ODhHd5QIeBs4Galg3OfY8AUwLwQO/QZxaiuDh0fExAFbG782H4tOPOTIAAAADSURBVNgsHSBnLV0AAAAASUVORK5CYII="),
        Sample(name: "interlacedPalette", width: 5, height: 17, checksum: 0xED5CC4A8, png: "iVBORw0KGgoAAAANSUhEUgAAAAUAAAARBAMAAAGQAUvNAAAADFBMVEVu4XVpmNRvXufFNkubJ+20AAAAAnRSTlOTDCVJWMoAAAAYSURBVHheDcuxDYAwDATA99sFZYAFIhbAivcfAZqLzeQAAAA+SURBVCkdXVYgiIIycP0pxHWyxK7OYFOYWxUX2DxEdkjiliVQ2OyxDEXAWRGLWwOkjKGvnliTs9//xsF6pQ+gnRNiSltwkgAAAABJRU5ErkJggg=="),
    ]

    private func bytes(_ sample: Sample) throws -> [UInt8] { [UInt8](try XCTUnwrap(Data(base64Encoded: sample.png))) }

    func testReadsEveryColorKindDepthAndInterlacing() throws {
        for sample in samples {
            let image = try XCTUnwrap(GLTFPNG.rgba(bytes(sample), maxSourcePixels: 1024), sample.name)
            try image.checkTextureSizes(bytes(sample), named: sample.name)
            XCTAssertEqual([image.width, image.height], [sample.width, sample.height], sample.name)
            XCTAssertEqual(LoomInflater.crc32(image.pixels[...]), sample.checksum, sample.name)
        }
    }

    private func png(width: Int, depth: Int, kind: Int, rows: [[UInt8]]) -> [UInt8] {
        func number(_ value: UInt32) -> [UInt8] { [24, 16, 8, 0].map { UInt8(truncatingIfNeeded: value >> $0) } }
        func chunk(_ name: String, _ body: [UInt8]) -> [UInt8] {
            let content = Array(name.utf8) + body
            return number(UInt32(body.count)) + content + number(LoomInflater.crc32(content[...]))
        }
        let raw = rows.flatMap { $0 }
        let sizes = [raw.count, ~raw.count].flatMap { [UInt8(truncatingIfNeeded: $0), UInt8(truncatingIfNeeded: $0 >> 8)] }
        return [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
            + chunk("IHDR", number(UInt32(width)) + number(UInt32(rows.count)) + [UInt8(depth), UInt8(kind), 0, 0, 0])
            + chunk("IDAT", [0x78, 0x01, 0x01] + sizes + raw + number(LoomInflater.adler32(raw)))
            + chunk("IEND", [])
    }

    private func filtered(_ rows: [[UInt8]], _ filters: [Int], distance: Int) -> [[UInt8]] {
        var result = [[UInt8]]()
        for y in rows.indices {
            let filter = filters[y % filters.count]
            var row = [UInt8(filter)]
            for x in rows[y].indices {
                let left = x < distance ? 0 : Int(rows[y][x - distance])
                let above = y == 0 ? 0 : Int(rows[y - 1][x])
                let corner = y == 0 || x < distance ? 0 : Int(rows[y - 1][x - distance])
                let estimate = left + above - corner
                var nearest = left
                for candidate in [above, corner] where abs(estimate - candidate) < abs(estimate - nearest) { nearest = candidate }
                let guesses: [Int] = [0, left, above, (left + above) / 2, nearest]
                row.append(rows[y][x] &- UInt8(guesses[filter]))
            }
            result.append(row)
        }
        return result
    }

    func testEveryRowFilterGivesTheSamePixels() throws {
        for (kind, channels) in [(0, 1), (2, 3), (4, 2), (6, 4)] {
            for depth in [8, 16] {
                let distance = channels * depth / 8
                var rows = [[UInt8]](repeating: [UInt8](repeating: 0, count: 17 * distance), count: 12)
                for y in rows.indices {
                    for x in rows[y].indices {
                        let noise = (x * x * 59 + y * y * 83 + x * y * 7) >> 2
                        rows[y][x] = UInt8(noise & (y % 3 == 0 ? 3 : 255))
                    }
                }
                let plain = try XCTUnwrap(GLTFPNG.rgba(png(width: 17, depth: depth, kind: kind, rows: rows.map { [0] + $0 }), maxSourcePixels: 1024))
                for filters in [[1], [2], [3], [4], [4, 3, 2, 1, 0]] {
                    let bytes = png(width: 17, depth: depth, kind: kind, rows: filtered(rows, filters, distance: distance))
                    XCTAssertEqual(GLTFPNG.rgba(bytes, maxSourcePixels: 1024)?.pixels, plain.pixels, "kind \(kind) depth \(depth) filters \(filters)")
                }
                guard depth == 8, channels > 2 else { continue }
                var expected = [UInt8]()
                for row in rows {
                    for x in 0..<17 {
                        let alpha = channels == 4 ? Int(row[x * 4 + 3]) : 255
                        for channel in 0..<3 { expected.append(UInt8((Int(row[x * channels + channel]) * alpha + 127) / 255)) }
                        expected.append(UInt8(alpha))
                    }
                }
                XCTAssertEqual(plain.pixels, expected, "kind \(kind)")
            }
        }
    }

    func testBadPaletteIndexDoesNotInheritThePreviousRowsColor() throws {
        let bytes = try XCTUnwrap(Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAACCAMAAACuX0YVAAAAA1BMVEX/AAAZ4gk3AAAADElEQVR4nGNgYGAEAAAFAAL1TUHOAAAAAElFTkSuQmCC"))
        let fitted = try XCTUnwrap(GLTFTextureDecoder.rgba(bytes, maxDimension: 1, maxSourcePixels: 2))
        XCTAssertEqual(Array(fitted.pixels), [128, 0, 0, 255])
    }

    func testResamplingOnlyNeedsOneVisitPerRow() {
        var seen = [Int]()
        let fitted = GLTFPNG.Image.render(width: 19, height: 23, maxDimension: 7) { y, output, start in
            XCTAssertEqual(start, 0)
            XCTAssertEqual(output.count, 19 * 4)
            seen.append(y)
        }
        XCTAssertEqual(seen, Array(0..<23))
        XCTAssertEqual([fitted.width, fitted.height], [6, 7])
    }

    func testStoresPremultipliedColor() throws {
        let png = try XCTUnwrap(LoomPortablePNG.encodeRGBA(width: 2, height: 1, pixels: [255, 128, 0, 128, 10, 20, 30, 0]))
        XCTAssertEqual(GLTFPNG.rgba(png, maxSourcePixels: 2)?.pixels, [128, 64, 0, 128, 0, 0, 0, 0])
    }

    func testRejectsImagesOverThePixelLimitAndCutFiles() throws {
        for sample in samples {
            let png = try bytes(sample)
            XCTAssertNil(GLTFPNG.rgba(png, maxSourcePixels: sample.width * sample.height - 1), sample.name)
            XCTAssertNil(GLTFPNG.rgba(png, maxSourcePixels: sample.width * sample.height - 1, maxDimension: 1), sample.name)
            for length in 0..<png.count { XCTAssertNil(GLTFPNG.rgba(Array(png.prefix(length)), maxSourcePixels: 1024), sample.name) }
        }
    }

    func testRejectsDamagedImportantChunks() throws {
        for sample in samples {
            let png = try bytes(sample)
            for index in 16..<33 {
                var damaged = png
                damaged[index] ^= 1
                XCTAssertNil(GLTFPNG.rgba(damaged, maxSourcePixels: 1024), "\(sample.name) byte \(index)")
            }
        }
    }

    func testLargeImagesShrinkToTheAverageOfTheirPixels() throws {
        let pixels = (0..<16).flatMap { index -> [UInt8] in [index % 4 < 2 ? 200 : 40, index < 8 ? 100 : 0, UInt8(index % 2) * 100, 255] }
        let image = GLTFPNG.Image(width: 4, height: 4, pixels: pixels)
        XCTAssertEqual(image.fitted(2).pixels, [200, 100, 50, 255, 40, 100, 50, 255, 200, 0, 50, 255, 40, 0, 50, 255])
        XCTAssertEqual(image.fitted(4).pixels, pixels)
        let wide = GLTFPNG.Image(width: 9, height: 2, pixels: [UInt8](repeating: 77, count: 72)).fitted(4)
        XCTAssertEqual([wide.width, wide.height], [4, 1])
        XCTAssertEqual(wide.pixels, [UInt8](repeating: 77, count: 16))
    }
}
