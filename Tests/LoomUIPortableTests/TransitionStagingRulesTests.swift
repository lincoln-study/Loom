import XCTest
@testable import LoomUI

final class TransitionStagingRulesTests: XCTestCase {
    func testOffsetsComeOnlyFromTheSuffixesOfASide() {
        let moved: [(side: Substring, offset: CGPoint)] = [
            ("springGrow@0.01+x-120+y8", CGPoint(x: -120, y: 8)), ("fade/0.2/easeOut+blur6+y-4", CGPoint(x: 0, y: -4)),
            ("fade+x20", CGPoint(x: 20, y: 0)), ("fade+x1.5+x2.5", CGPoint(x: 2.5, y: 0)), ("fade+x0", CGPoint(x: 0, y: 0)),
        ]
        for (side, offset) in moved { XCTAssertEqual(LoomTransitionStaging(side).offset, offset, String(side)) }
        let still: [Substring] = ["", "fade", "fade+", "fade+blur6", "fade+below", "x20|fade", "fade+x", "fade+z5"]
        for side in still { XCTAssertNil(LoomTransitionStaging(side).offset, String(side)) }
    }

    func testAnOffsetStaysFiniteAndBounded() {
        XCTAssertEqual(LoomTransitionStaging("fade+x1e9+y-1e9").offset, CGPoint(x: 100_000, y: -100_000))
        XCTAssertNil(LoomTransitionStaging("fade+xinf").offset)
        XCTAssertNil(LoomTransitionStaging("fade+ynan").offset)
        XCTAssertEqual(LoomTransitionStaging("fade+xinf+y3").offset, CGPoint(x: 0, y: 3))
    }

    func testOnlyAWholeBelowSuffixSinks() {
        let sinking: [Substring] = ["fade+below", "fade/0.2/easeOut+below", "fade+blur4+below", "fade+below+x10"]
        for side in sinking { XCTAssertTrue(LoomTransitionStaging(side).sinksBelowSiblings, String(side)) }
        let staying: [Substring] = ["fade", "below", "fade/0.2/easeOut+blur4", "fade+belowish", "fade+x10"]
        for side in staying { XCTAssertFalse(LoomTransitionStaging(side).sinksBelowSiblings, String(side)) }
        XCTAssertEqual(LoomTransitionStaging("fade+below+x10").offset, CGPoint(x: 10, y: 0))
    }

    func testThePrefixEndsAtTheLastSeparator() {
        let prefixes = ["tooltip_3": "tooltip", "chat-row-12": "chat-row", "a_b-c": "a_b", "plain": "plain", "_3": "", "": ""]
        for (id, prefix) in prefixes { XCTAssertEqual(LoomTransitionStaging.idPrefix(id), prefix, id) }
    }

    func testALeavingViewSinksUnderTheLowestLiveSiblingOfItsKind() {
        let siblings: [String?] = [nil, "title", "tooltip_4", "tooltip_5", nil]
        XCTAssertEqual(LoomTransitionStaging.sunkIndex(from: 4, siblings: siblings, prefix: "tooltip"), 2)
        XCTAssertEqual(LoomTransitionStaging.sunkIndex(from: 4, siblings: siblings, prefix: ""), 1)
        XCTAssertNil(LoomTransitionStaging.sunkIndex(from: 4, siblings: siblings, prefix: "menu"))
        XCTAssertNil(LoomTransitionStaging.sunkIndex(from: 0, siblings: siblings, prefix: "tooltip"))
        XCTAssertNil(LoomTransitionStaging.sunkIndex(from: 2, siblings: ["title", nil, "tooltip_3", "tooltip_4"], prefix: "tooltip"))
    }
}
