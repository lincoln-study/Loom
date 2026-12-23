import LoomCompiler
import LoomCore
import XCTest

final class SegmentOptionTests: XCTestCase {
    private func options(_ titles: String) throws -> [LoomSegmentOption] {
        let runtime = LoomRuntime(document: try LoomCompiler.compile("""
        VStack {
            Segments(titles: \(titles), selected: 0).id("tabs")
        }
        """))
        _ = runtime.flush()
        var found: [LoomSegmentOption] = []
        runtime.root.forEachDescendant { e in
            if e.style.id == "tabs" { found = LoomSegmentOption.read(e.style.steps) }
        }
        return found
    }

    func testPlainTitlesTakeTheirIndexAsKey() throws {
        let read = try options(#"["All", "Missed"]"#)
        XCTAssertEqual(read.map(\.id), ["0", "1"])
        XCTAssertEqual(read.map(\.title), ["All", "Missed"])
        XCTAssertEqual(read.map(\.icons), [[], []])
    }

    func testRecordsCarryTheirKeyTitleAndIcons() throws {
        let read = try options(#"[["id": "a", "title": "All"], ["id": "b", "title": "Gifts", "icon": "star"], ["id": "c", "title": "Both", "icons": ["one", "two"]], "Plain"]"#)
        XCTAssertEqual(read.map(\.id), ["a", "b", "c", "3"])
        XCTAssertEqual(read.map(\.title), ["All", "Gifts", "Both", "Plain"])
        XCTAssertEqual(read.map(\.icons), [[], ["star"], ["one", "two"], []])
    }

    func testAListOfIconsWinsOverOneIconAndEmptyNamesAreDropped() {
        func icons(_ fields: [String: Value]) -> [String] {
            var fields = fields
            fields["id"] = .string("a")
            fields["title"] = .string("All")
            return LoomSegmentOption.read(.list([.record(LoomRecord(fields))])).flatMap(\.icons)
        }
        XCTAssertEqual(icons(["icon": .string("star")]), ["star"])
        XCTAssertEqual(icons(["icon": .string("star"), "icons": .list([.string("one"), .string(""), .int(2), .string("two")])]), ["one", "two"])
        XCTAssertEqual(icons(["icon": .string("star"), "icons": .list([])]), [])
        XCTAssertEqual(icons(["icon": .string("")]), [])
        XCTAssertEqual(icons([:]), [])
    }

    func testAValueThatIsNoListHasNoOptions() {
        XCTAssertEqual(LoomSegmentOption.read(.null), [])
        XCTAssertEqual(LoomSegmentOption.read(.string("All")), [])
        XCTAssertEqual(LoomSegmentOption.read(.list([.int(3)])).map(\.title), ["3"])
    }
}
