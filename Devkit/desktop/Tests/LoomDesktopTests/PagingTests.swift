@testable import LoomDesktop
import LoomCompiler
import LoomCore
import XCTest

final class PagingTests: XCTestCase {
    private let size = CGSize(width: 200, height: 100), point = CGPoint(x: 50, y: 50)

    private func open(_ source: String) throws -> (screen: Screen, loads: () -> Int) {
        let screen = try Screen(document: try LoomCompiler.compile(source), title: "", size: size, state: [:])
        var loads = 0
        screen.emitted = { name, _ in
            if name == "load" { loads += 1 }
            return true
        }
        screen.frame(size, scale: 1, time: 0)
        return (screen, { loads })
    }

    func testAShortListFillsWithoutAScroll() throws {
        let (screen, loads) = try open("""
        state rows = 1
        ScrollView { List(spacing: 0) { for row in range(rows) key row { Rect().frame(width: 200, height: 20) } } }
            .loadMore(id: "items", threshold: 10, hasMore: rows < 8, token: rows)
        on loadMore(id) { rows += 1; emit("load") }
        """)
        for frame in 1...12 { screen.frame(size, scale: 1, time: Double(frame)) }
        XCTAssertEqual(loads(), 5)
    }

    func testAListKeepsItsThresholdAndStopsWithoutMore() throws {
        let (screen, loads) = try open("""
        state more = true
        state rows = 1
        ScrollView { Rect().frame(width: 200, height: 1000) }.loadMore(id: "items", threshold: 50, hasMore: more, token: rows)
        on loadMore(id) { emit("load") }
        on land(next) { rows += 1; more = next }
        """)
        func scroll(_ dy: Double, _ time: Double) {
            screen.scroll(point, dx: 0, dy: dy, precise: true)
            screen.frame(size, scale: 1, time: time)
        }
        scroll(-600, 1)
        XCTAssertEqual(loads(), 0)
        scroll(-280, 2)
        XCTAssertEqual(loads(), 1)
        scroll(-10, 3)
        XCTAssertEqual(loads(), 1)
        screen.send("land", [.bool(true)])
        screen.frame(size, scale: 1, time: 4)
        XCTAssertEqual(loads(), 2)
        screen.send("land", [.bool(false)])
        screen.frame(size, scale: 1, time: 5)
        scroll(600, 6)
        scroll(-600, 7)
        XCTAssertEqual(loads(), 2)
    }
}
