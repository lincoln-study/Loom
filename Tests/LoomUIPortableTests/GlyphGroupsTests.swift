import Foundation
import XCTest
@testable import LoomCore

final class GlyphGroupsTests: XCTestCase {
    private func groups(_ indices: [Int], _ text: String) -> [LoomGlyphGroup] {
        Array(LoomGlyphGroups(indices, in: text as NSString))
    }

    func testGlyphsOfOneCharacterStayTogether() {
        let text = "ae\u{301}b"
        XCTAssertEqual(groups([0, 1, 2, 3], text), [
            LoomGlyphGroup(location: 0, glyphs: 0 ..< 1),
            LoomGlyphGroup(location: 1, glyphs: 1 ..< 3),
            LoomGlyphGroup(location: 3, glyphs: 3 ..< 4),
        ])
    }

    func testMarkBeforeItsBaseInRightToLeftRunStartsAtTheBase() {
        let text = "\u{5D0}\u{5B8}\u{5D1}"
        XCTAssertEqual(groups([2, 1, 0], text), [
            LoomGlyphGroup(location: 2, glyphs: 0 ..< 1),
            LoomGlyphGroup(location: 0, glyphs: 1 ..< 3),
        ])
    }

    func testIndicesOutsideTheTextStandAlone() {
        XCTAssertEqual(groups([-1, 0, 5], "a"), [
            LoomGlyphGroup(location: -1, glyphs: 0 ..< 1),
            LoomGlyphGroup(location: 0, glyphs: 1 ..< 2),
            LoomGlyphGroup(location: 5, glyphs: 2 ..< 3),
        ])
        XCTAssertEqual(groups([], "a"), [])
    }

    func testExtentCoversGlyphsInAnyOrder() {
        let glyphs = [LoomRunGlyph(index: 0, x: 0, advance: 12), LoomRunGlyph(index: 2, x: 20, advance: 5), LoomRunGlyph(index: 1, x: 12, advance: 8)]
        XCTAssertEqual(LoomLineExtent(of: glyphs[1 ..< 3]), LoomLineExtent(minX: 12, maxX: 25))
        XCTAssertEqual(LoomLineExtent(of: glyphs[0 ..< 1]), LoomLineExtent(minX: 0, maxX: 12))
    }
}
