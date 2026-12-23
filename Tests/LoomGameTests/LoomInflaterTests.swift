import Foundation
import LoomWireBytes
import XCTest
@testable import LoomTiledImport

final class LoomInflaterTests: XCTestCase {
    private let cells: [UInt8] = (0..<96).map { (index: Int) -> UInt8 in index % 4 == 0 ? UInt8(truncatingIfNeeded: index * index / 16) : 0 }
    private let stored = "eAEBYACf/wAAAAABAAAABAAAAAkAAAAQAAAAGQAAACQAAAAxAAAAQAAAAFEAAABkAAAAeQAAAJAAAACpAAAAxAAAAOEAAAAAAAAAIQAAAEQAAABpAAAAkAAAALkAAADkAAAAEQAAABuvB+U="
    private let fixed = "eAFjYGBgYARiFiDmBGIBIJYEYhUgNgRiByAOBOIUIK4E4glAvBKIjwDxQwYIUARiFyDOhMrvBOInQCwIxAAbrwfl"
    private let dynamic = "eAEFwTERgCAAAMD3jsVNR0fuLEADBgvQgcUItqAGEdwp4p1B+IcFASs2HDiRkFFQ8aChY+ADRFy40fDix44JG68H5Q=="
    private let zeros = "eNpjYBgFo2AUDHcAAAPoAAE="

    private func bytes(_ text: String) throws -> [UInt8] { [UInt8](try XCTUnwrap(Data(base64Encoded: text))) }

    func testReadsStoredFixedAndDynamicBlocks() throws {
        for text in [stored, fixed, dynamic] {
            XCTAssertEqual(LoomInflater.zlib(try bytes(text), expected: 96), cells)
        }
    }

    func testRepeatsThatOverlapTheirSource() throws {
        XCTAssertEqual(LoomInflater.zlib(try bytes(zeros), expected: 1000), [UInt8](repeating: 0, count: 1000))
    }

    func testCopiesFromEveryDistance() {
        for distance in 1...300 {
            var body = [UInt8](), held = 3, heldCount = 3
            func write(_ value: Int, _ count: Int) {
                for bit in (0..<count).reversed() {
                    held |= (value >> bit & 1) << heldCount
                    heldCount += 1
                    guard heldCount == 8 else { continue }
                    body.append(UInt8(held))
                    (held, heldCount) = (0, 0)
                }
            }
            func copy(_ distance: Int) {
                write(0b1100_0101, 8)
                guard distance > 4 else { return write(distance - 1, 5) }
                let extra = (distance - 1).bitWidth - (distance - 1).leadingZeroBitCount - 2
                write(extra * 2 + ((distance - 1) >> extra), 5)
                for bit in 0..<extra { write((distance - 1) >> bit & 1, 1) }
            }
            var expected = (0..<distance).map { UInt8(truncatingIfNeeded: $0 * 37 % 143) }
            for byte in expected { write(0x30 + Int(byte), 8) }
            for _ in 0..<2 {
                copy(distance)
                for _ in 0..<258 { expected.append(expected[expected.count - distance]) }
            }
            let start = (body, held, heldCount)
            write(0, 14)
            XCTAssertEqual(LoomInflater.raw(body[...], expected: expected.count), expected, "distance \(distance)")
            (body, held, heldCount) = start
            copy(expected.count + 1)
            write(0, 14)
            XCTAssertNil(LoomInflater.raw(body[...], expected: expected.count + 258), "distance \(distance)")
        }
    }

    func testReadsTheHighestGrowth() {
        let start: [UInt8] = [0x78, 0xDA, 0xED, 0xC1, 0x01, 0x01, 0, 0, 0, 0x82, 0x20, 0xFF, 0xAF, 0x6E, 0x48, 0x40, 0x01]
        let stream = start + [UInt8](repeating: 0, count: 1499) + [0xF7, 0x06, 0xA0, 0x3A, 0, 0x01]
        XCTAssertEqual(LoomInflater.zlib(stream, expected: 1_548_001), [UInt8](repeating: 0, count: 1_548_001))
    }

    func testRejectsOtherSizesTruncationAndTrailingBytes() throws {
        for text in [stored, fixed, dynamic] {
            let stream = try bytes(text)
            for expected in [-1, 0, 95, 97, Int.max] { XCTAssertNil(LoomInflater.zlib(stream, expected: expected)) }
            for length in 0..<stream.count { XCTAssertNil(LoomInflater.zlib([UInt8](stream.prefix(length)), expected: 96)) }
            XCTAssertNil(LoomInflater.zlib(stream + [0], expected: 96))
        }
    }

    func testRejectsBrokenCodesAndDistances() {
        for body: [UInt8] in [[0x07], [0x01, 1, 0, 0, 0, 7], [0x03, 0x02, 0x00, 0x00], [0xFD, 0xFF, 0xFF, 0xFF], [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0]] {
            XCTAssertNil(LoomInflater.raw(body[...], expected: 4), "\(body)")
        }
    }

    func testDamagedStreamsGetTheSameAnswerFromTheSystemLibrary() throws {
        for text in [stored, fixed, dynamic, zeros] {
            let stream = try bytes(text)
            let expected = text == zeros ? 1000 : 96
            for index in stream.indices {
                for bit in 0..<8 {
                    var damaged = stream
                    damaged[index] ^= 1 << bit
                    XCTAssertEqual(LoomInflater.zlib(damaged, expected: expected), TiledCompression.inflate(Data(damaged), expected: expected), "byte \(index) bit \(bit)")
                }
            }
        }
    }

    func testReadsEmptyStreamsAndRejectsDamagedEmptyStreams() {
        let emptyFixed: [UInt8] = [0x03, 0x00]
        let emptyStored: [UInt8] = [0x01, 0x00, 0x00, 0xff, 0xff]
        for body in [emptyFixed, emptyStored] {
            XCTAssertEqual(LoomInflater.raw(body[...], expected: 0), [])
            XCTAssertNil(LoomInflater.raw(body[...], expected: 1))
            XCTAssertNil(LoomInflater.raw(body[...], expected: -1))
            XCTAssertNil(LoomInflater.raw((body + [0])[...], expected: 0))
            XCTAssertNil(LoomInflater.raw(body.dropLast(), expected: 0))
        }
        XCTAssertNil(LoomInflater.raw([UInt8]()[...], expected: 0))
        let emptyZlib: [UInt8] = [0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01]
        XCTAssertEqual(LoomInflater.zlib(emptyZlib, expected: 0), [])
        XCTAssertNil(LoomInflater.zlib(emptyZlib, expected: 1))
        XCTAssertNil(LoomInflater.zlib(emptyZlib, expected: -1))
        XCTAssertNil(LoomInflater.zlib([0x78, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x02], expected: 0))
        XCTAssertNil(LoomInflater.zlib(emptyZlib + [0], expected: 0))
        XCTAssertNil(TiledCompression.inflate(Data(emptyZlib), expected: 0))
    }

    func testChecksums() {
        let digits = Array("123456789".utf8)
        XCTAssertEqual(LoomInflater.crc32(digits[...]), 0xCBF4_3926)
        XCTAssertEqual(LoomInflater.adler32(digits), 0x091E_01DE)
        XCTAssertEqual(LoomInflater.adler32([]), 1)
        XCTAssertEqual(LoomInflater.adler32([UInt8](repeating: 255, count: 5552)), 0xF18F_9B8C)
        XCTAssertEqual(LoomInflater.adler32([UInt8](repeating: 255, count: 16657)), 0xFD50_D3B0)
    }
}
