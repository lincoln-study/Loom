import XCTest
@testable import LoomCompiler
@testable import LoomCore

final class PageLoaderTests: XCTestCase {
    private final class Host {
        let session: LoomLayoutSession
        let loader = LoomPageLoader()

        init(_ source: String, rightToLeft: Bool = false) throws {
            session = LoomLayoutSession(document: try LoomCompiler.compile(source), measurer: FixedMeasurer())
            session.engine.rightToLeft = rightToLeft
            update()
        }

        var loads: [String] { (session.runtime.value(of: "loads")?.asList ?? []).compactMap(\.asString) }

        func update() {
            _ = session.layout(in: CGSize(width: 100, height: 60))
            loader.check(session.runtime)
        }

        func set(_ name: String, _ value: Value) {
            session.runtime.set(name, value)
            update()
        }

        func element(_ id: String) throws -> Element {
            var found: Element?
            session.runtime.root.forEachDescendant { if $0.style.id == id { found = $0 } }
            return try XCTUnwrap(found)
        }
    }

    private static let counts = "state loads = []\non loadMore(id) { loads.append(id) }\n"

    func testAListAsksOnceUntilItsPageLands() throws {
        let host = try Host(Self.counts + """
        state rows = 1
        state loading = false
        state more = true
        VStack { ScrollView { Text("Short") }.frame(height: 40).loadMore(id: "items", hasMore: more, loading: loading, token: rows) }
        """)
        XCTAssertEqual(host.loads, ["items"])
        host.update()
        XCTAssertEqual(host.loads, ["items"])
        host.set("rows", .int(2))
        XCTAssertEqual(host.loads, ["items", "items"])
        host.set("loading", .bool(true))
        XCTAssertEqual(host.loads.count, 2)
        host.set("loading", .bool(false))
        XCTAssertEqual(host.loads.count, 3)
        host.set("more", .bool(false))
        host.set("rows", .int(3))
        XCTAssertEqual(host.loads.count, 3)
    }

    func testAListAsksWithinItsThreshold() throws {
        let host = try Host(Self.counts + """
        VStack { ScrollView { Rect().frame(width: 100, height: 1000) }.frame(height: 40).loadMore(id: "items", threshold: 50).id("page") }
        """)
        let page = try host.element("page")
        XCTAssertEqual(host.loads, [])
        page.scrollOffset.y = 900
        host.loader.check(host.session.runtime, scrolled: page)
        XCTAssertEqual(host.loads, [])
        page.scrollOffset.y = 920
        host.loader.check(host.session.runtime, scrolled: page)
        XCTAssertEqual(host.loads, ["items"])
    }

    func testAHiddenListWaitsUntilItIsShown() throws {
        let host = try Host(Self.counts + """
        state hidden = true
        VStack { VStack { ScrollView { Text("Short") }.frame(height: 40).loadMore(id: "items") }.hidden(hidden) }
        """)
        XCTAssertEqual(host.loads, [])
        host.set("hidden", .bool(false))
        XCTAssertEqual(host.loads, ["items"])
    }

    func testListsWithoutIdsInOneScrollViewAskTogether() throws {
        let host = try Host(Self.counts + """
        state rows = 1
        ScrollView { VStack {
            VStack { Text("First") }.loadMore(token: rows)
            VStack { Text("Second") }.loadMore(token: rows + 100)
        } }
        """)
        host.update()
        XCTAssertEqual(host.loads, ["list"])
        host.set("rows", .int(2))
        XCTAssertEqual(host.loads, ["list", "list"])
    }

    func testAHorizontalListPagesAtItsTrailingEnd() throws {
        for rightToLeft in [false, true] {
            let host = try Host(Self.counts + """
            ScrollView { VStack(spacing: 0) {
                ScrollView(.horizontal) {
                    HStack(spacing: 0) { Rect().frame(width: 1000, height: 10) }.loadMore(id: "strip", threshold: 50)
                }.frame(width: 100, height: 10).id("strip")
                Rect().frame(width: 100, height: 1000)
            } }.id("page")
            """, rightToLeft: rightToLeft)
            let strip = try host.element("strip"), start: CGFloat = rightToLeft ? 900 : 0
            strip.scrollOffset.x = start
            host.update()
            XCTAssertEqual(host.loads, [], "rightToLeft \(rightToLeft)")
            host.session.runtime.root.scrollOffset.y = 950
            host.update()
            XCTAssertEqual(host.loads, [], "rightToLeft \(rightToLeft)")
            strip.scrollOffset.x = 900 - start
            host.update()
            XCTAssertEqual(host.loads, ["strip"], "rightToLeft \(rightToLeft)")
        }
    }
}
