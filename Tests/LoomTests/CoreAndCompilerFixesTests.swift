import Foundation
import LoomGeometry
import XCTest
@testable import LoomCompiler
@testable import LoomCore

final class CoreAndCompilerFixesTests: XCTestCase {
    func testGlyphCaretRules() {
        XCTAssertTrue(LoomGlyphCaretRules.isPlain(0x41))
        XCTAssertTrue(LoomGlyphCaretRules.isPlain(0x20))
        XCTAssertTrue(LoomGlyphCaretRules.isPlain(0x410))
        XCTAssertTrue(LoomGlyphCaretRules.isPlain(0x2014))
        XCTAssertFalse(LoomGlyphCaretRules.isPlain(0x0A))
        XCTAssertFalse(LoomGlyphCaretRules.isPlain(0xAD))
        XCTAssertFalse(LoomGlyphCaretRules.isPlain(0x0627))
        XCTAssertFalse(LoomGlyphCaretRules.isPlain(0xD83D))
    }
}
