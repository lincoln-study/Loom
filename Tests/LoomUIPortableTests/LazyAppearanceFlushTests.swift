import Foundation
import LoomCompiler
import XCTest
@testable import LoomCore
@testable import LoomUI

private final class EmptyMeasurer: TextMeasurer {
    func measureText(_ element: Element, maxWidth: CGFloat) -> CGSize { .zero }
    func imageSize(_ element: Element) -> CGSize { .zero }
}

private final class AppearanceSurface: LoomLazyAppearanceHost {
    var session: LoomLayoutSession
    var lazyAppearances: LoomLazyAppearances?
    var updating = false
    var updates = 0

    init(_ source: String) throws {
        session = try AppearanceSurface.session(source)
    }

    static func session(_ source: String) throws -> LoomLayoutSession {
        let session = LoomLayoutSession(document: try LoomCompiler.compile(source), measurer: EmptyMeasurer(), visibleRowsOnly: true)
        _ = session.layout(in: CGSize(width: 300, height: 300))
        return session
    }

    var runtime: LoomRuntime { session.runtime }
    var layoutEngine: LayoutEngine { session.engine }

    func applyPendingChanges() {
        updates += 1
        _ = session.layout(in: CGSize(width: 300, height: 300))
    }

    func list(_ name: String) -> [Int] {
        if case let .list(items)? = runtime.value(of: name) { return items.compactMap(\.asInt) }
        return []
    }
}

final class LazyAppearanceFlushTests: XCTestCase {
    private let grid = """
    state items = range(0, 300)
    state appeared = []
    state disappeared = []
    ScrollView {
        LazyGrid(columns: 3, spacing: 0, cellHeight: 60) {
            for it in items key it {
                Rect().fillWidth().frame(height: 60)
                    .onAppear { appeared = appeared + [it] }
                    .onDisappear { disappeared = disappeared + [it] }
            }
        }
    }
    """

    func testRowsAppearOnceAndDisappearWithTheirData() throws {
        let surface = try AppearanceSurface(grid)
        surface.flushLazyAppearances()
        let shown = surface.list("appeared")
        XCTAssertTrue(shown.contains(0))
        XCTAssertFalse(shown.contains(299))
        XCTAssertEqual(shown.count, Set(shown).count)
        surface.flushLazyAppearances()
        XCTAssertEqual(surface.list("appeared"), shown)
        surface.runtime.set("items", .list((2..<300).map { .int($0) }))
        surface.applyPendingChanges()
        surface.flushLazyAppearances()
        XCTAssertEqual(Set(surface.list("disappeared")), [0, 1])
    }

    func testHandlersThatAddRowsSettleInALimitedNumberOfPasses() throws {
        let surface = try AppearanceSurface("""
        state items = [0]
        ScrollView {
            LazyGrid(columns: 1, spacing: 0, cellHeight: 10) {
                for it in items key it { Rect().fillWidth().frame(height: 10).onAppear { items = items + [count(items)] } }
            }
        }
        """)
        surface.flushLazyAppearances()
        XCTAssertEqual(surface.updates, 4)
        XCTAssertEqual(surface.list("items"), [0, 1, 2, 3, 4])
        surface.flushLazyAppearances()
        XCTAssertEqual(surface.list("items").count, 9)
    }

    func testNothingRunsInsideAnUpdate() throws {
        let surface = try AppearanceSurface(grid)
        surface.updating = true
        surface.flushLazyAppearances()
        XCTAssertEqual(surface.list("appeared"), [])
        surface.updating = false
        surface.flushLazyAppearances()
        XCTAssertFalse(surface.list("appeared").isEmpty)
    }

    func testSchedulingTwiceFlushesOnce() throws {
        let surface = try AppearanceSurface(grid)
        surface.scheduleLazyAppearances()
        surface.scheduleLazyAppearances()
        XCTAssertEqual(surface.lazyAppearances?.scheduled, true)
        XCTAssertEqual(surface.list("appeared"), [])
        let flushed = expectation(description: "flushed")
        DispatchQueue.main.async { flushed.fulfill() }
        wait(for: [flushed], timeout: 5)
        XCTAssertEqual(surface.lazyAppearances?.scheduled, false)
        XCTAssertFalse(surface.list("appeared").isEmpty)
        XCTAssertEqual(surface.updates, 1)
    }

    func testOnlyADocumentWithHandlersIsTracked() throws {
        let surface = try AppearanceSurface("ScrollView { Rect().frame(height: 60) }")
        XCTAssertNil(surface.activeLazyAppearances)
        surface.scheduleLazyAppearances()
        XCTAssertEqual(surface.lazyAppearances?.scheduled, false)
        surface.session = try AppearanceSurface.session(grid)
        let tracker = try XCTUnwrap(surface.activeLazyAppearances)
        XCTAssertTrue(tracker.runtime === surface.runtime)
        XCTAssertTrue(surface.activeLazyAppearances === tracker)
    }
}
