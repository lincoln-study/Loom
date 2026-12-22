import Foundation
import LoomCompiler
import XCTest
@testable import LoomCore
@testable import LoomUI

private final class EmptyMeasurer: TextMeasurer {
    func measureText(_ element: Element, maxWidth: CGFloat) -> CGSize { .zero }
    func imageSize(_ element: Element) -> CGSize { .zero }
}

private final class ScrollSurface: LoomScrollHost {
    let session: LoomLayoutSession
    var scrollRequests: [LoomScrollRequest] = []
    var presentedOffset: CGPoint?
    var requestedFlushes = 0
    var heldLayouts = 0
    var cancelledReveals = 0
    var animations: [Bool] = []
    private let size: CGSize

    init(_ source: String, size: CGSize, rightToLeft: Bool = false) throws {
        self.size = size
        session = LoomLayoutSession(document: try LoomCompiler.compile(source), measurer: EmptyMeasurer(), trust: .app, visibleRowsOnly: true)
        session.engine.rightToLeft = rightToLeft
        session.engine.holdsHiddenPages = session.runtime.hasPagers
        LoomScrollRequest.installActions()
        session.runtime.delegate = self
        updateNow()
    }

    var runtime: LoomRuntime { session.runtime }
    var layoutEngine: LayoutEngine { session.engine }

    func loomRuntime(_ runtime: LoomRuntime, emitted name: String, args: [Value]) {}

    func loomRuntimeNeedsFlush(_ runtime: LoomRuntime) {
        requestedFlushes += 1
    }

    func loomRuntimeWillScheduleActions(_ runtime: LoomRuntime) {}

    func element(id: String) -> Element? {
        func find(_ e: Element) -> Element? {
            if e.style.id == id { return e }
            for child in e.children {
                if let found = find(child) { return found }
            }
            return nil
        }
        return find(runtime.root)
    }

    func absoluteFrame(_ e: Element) -> CGRect {
        var frame = e.frame
        var parent = e.layoutParent
        while let ancestor = parent {
            frame.origin.x += ancestor.frame.minX
            frame.origin.y += ancestor.frame.minY
            if ancestor.kind.isScroll {
                frame.origin.x -= ancestor.scrollOffset.x
                frame.origin.y -= ancestor.scrollOffset.y
            }
            parent = ancestor.layoutParent
        }
        return frame
    }

    func visualScrollOffset(of e: Element) -> CGPoint {
        presentedOffset ?? e.scrollOffset
    }

    func updateNow() {
        session.keptElements = runtime.lazyForEaches.flatMap(\.children)
        _ = session.layout(in: size)
    }

    func layOutHeldChanges() {
        heldLayouts += 1
        layoutEngine.holdsHiddenPages = false
        updateNow()
        layoutEngine.holdsHiddenPages = true
    }

    func cancelReveal(of scroll: Element) {
        cancelledReveals += 1
    }

    func scroll(_ e: Element, byX dx: CGFloat) {
        e.scrollOffset.x = min(max(0, e.scrollOffset.x + dx), max(0, e.contentSize.width - e.frame.width))
    }

    func scrollVertically(_ e: Element, to offset: CGFloat, animated: Bool) {
        animations.append(animated)
        e.scrollOffset.y = min(max(0, offset), e.maxScrollOffset)
    }

    func run(_ handler: String, _ arguments: Value...) {
        XCTAssertTrue(runtime.handle(handler, arguments), handler)
        updateNow()
        performScrollRequests()
        updateNow()
    }
}

final class ScrollRequestTests: XCTestCase {
    private func rows(insets: String = "") throws -> (ScrollSurface, Element) {
        let surface = try ScrollSurface("""
        import scroll
        state rows = range(0, 300)
        ScrollView {
            List(spacing: 0) { for r in rows key r { Rect().frame(height: 30).fillWidth().id("r-\\(r)") } }
        }\(insets).id("s")
        on row(id, anchor) { scroll.to("r-\\(id)", anchor, false) }
        on shifted(id, shift) { scroll.to("r-\\(id)", "top", false, shift) }
        on edge(anchor) { scroll.to("s", anchor, false) }
        on offset(y) { scroll.toOffset("s", y, false) }
        on by(delta) { scroll.by("s", delta) }
        on reveal(id) { scroll.reveal("r-\\(id)", 16, false) }
        on twice() { scroll.toOffset("s", 900, false); scroll.by("s", 30, false) }
        """, size: CGSize(width: 400, height: 600))
        return (surface, try XCTUnwrap(surface.element(id: "s")))
    }

    private func strip(rightToLeft: Bool = false) throws -> (ScrollSurface, Element) {
        let surface = try ScrollSurface("""
        import scroll
        ScrollView(.horizontal) {
            HList { for i in range(12) key i { Rect().frame(width: 90, height: 74).id("card-\\(i)") } }
        }.id("strip")
        on card(id, anchor, animated) { scroll.to("card-\\(id)", anchor, animated) }
        on offset(x, animated) { scroll.toOffset("strip", x, animated) }
        on by(delta) { scroll.by("strip", delta, false) }
        """, size: CGSize(width: 300, height: 90), rightToLeft: rightToLeft)
        return (surface, try XCTUnwrap(surface.element(id: "strip")))
    }

    func testARowLandsAtItsAnchorEvenWhenItWasNotRealized() throws {
        let (surface, scroll) = try rows()
        XCTAssertNil(surface.element(id: "r-200"))
        surface.run("row", 200, "top")
        XCTAssertEqual(scroll.scrollOffset.y, 6000)
        surface.run("row", 100, "center")
        XCTAssertEqual(scroll.scrollOffset.y, 2715)
        surface.run("row", 150, "bottom")
        XCTAssertEqual(scroll.scrollOffset.y, 3930)
        surface.run("row", 148, "")
        XCTAssertEqual(scroll.scrollOffset.y, 3930)
        surface.run("row", 160, "")
        XCTAssertEqual(scroll.scrollOffset.y, 4230)
        surface.run("row", 10, "")
        XCTAssertEqual(scroll.scrollOffset.y, 300)
        surface.run("row", 999, "top")
        XCTAssertEqual(scroll.scrollOffset.y, 300)
        XCTAssertEqual(surface.animations, Array(repeating: false, count: 5))
    }

    func testARowRestsBetweenTheContentInsets() throws {
        let (surface, scroll) = try rows(insets: ".contentInsets(top: 100, bottom: 50)")
        surface.run("row", 50, "top")
        XCTAssertEqual(scroll.scrollOffset.y, 1500)
        surface.run("row", 100, "bottom")
        XCTAssertEqual(scroll.scrollOffset.y, 2580)
        surface.run("shifted", 100, -10)
        XCTAssertEqual(scroll.scrollOffset.y, 2990)
    }

    func testRevealMovesOnlyARowThatIsPartlyHidden() throws {
        let (surface, scroll) = try rows(insets: ".contentInsets(top: 100, bottom: 50)")
        surface.run("reveal", 3)
        XCTAssertEqual(scroll.scrollOffset.y, 0)
        surface.run("reveal", 100)
        XCTAssertEqual(scroll.scrollOffset.y, 2984)
        surface.run("reveal", 102)
        XCTAssertEqual(scroll.scrollOffset.y, 2984)
        surface.run("reveal", 99)
        XCTAssertEqual(scroll.scrollOffset.y, 2954)
    }

    func testEdgesAndOffsetsReachTheScrollItself() throws {
        let (surface, scroll) = try rows()
        surface.run("edge", "bottom")
        XCTAssertEqual(scroll.scrollOffset.y, 8400)
        surface.run("edge", "top")
        XCTAssertEqual(scroll.scrollOffset.y, 0)
        surface.run("offset", 450)
        XCTAssertEqual(scroll.scrollOffset.y, 450)
        surface.run("by", 75)
        XCTAssertEqual(scroll.scrollOffset.y, 525)
        XCTAssertEqual(surface.animations, [false, false, false, true])
    }

    func testTheBottomEdgeKeepsAGrowingListAtItsEnd() throws {
        let surface = try ScrollSurface("""
        import scroll
        state count = 30
        ScrollView(anchor: .bottom) {
            VStack(spacing: 0) { for i in range(count) { Rect().frame(height: 40).fillWidth() } }
        }.id("s")
        on edge(anchor) { scroll.to("s", anchor, false) }
        """, size: CGSize(width: 400, height: 600))
        let scroll = try XCTUnwrap(surface.element(id: "s"))
        scroll.scrollOffset.y = 100
        scroll.sticksToBottom = false
        XCTAssertTrue(surface.runtime.handle("edge", ["bottom"]))
        surface.performScrollRequests()
        XCTAssertEqual(scroll.scrollOffset.y, 600)
        XCTAssertTrue(scroll.sticksToBottom)
        surface.runtime.set("count", 40)
        surface.updateNow()
        XCTAssertEqual(scroll.scrollOffset.y, 1000)
    }

    func testRequestsAskForAFlushAndRunInOrder() throws {
        let (surface, scroll) = try rows()
        let flushes = surface.requestedFlushes
        XCTAssertTrue(surface.runtime.handle("twice"))
        XCTAssertEqual(surface.scrollRequests.map(\.id), ["s", "s"])
        XCTAssertGreaterThan(surface.requestedFlushes, flushes)
        XCTAssertEqual(scroll.scrollOffset.y, 0)
        surface.performScrollRequests()
        XCTAssertEqual(scroll.scrollOffset.y, 930)
        XCTAssertTrue(surface.scrollRequests.isEmpty)
    }

    func testAStripAnimatesFromWhereItIsShown() throws {
        let (surface, strip) = try strip()
        surface.run("card", 4, "center", true)
        XCTAssertEqual(strip.scrollOffset.x, 255)
        XCTAssertEqual(strip.revealAnimationFrom, 0)
        surface.presentedOffset = CGPoint(x: 40, y: 0)
        surface.run("offset", 120, true)
        XCTAssertEqual(strip.scrollOffset.x, 120)
        XCTAssertEqual(strip.revealAnimationFrom, 40)
        XCTAssertEqual(surface.cancelledReveals, 0)
        surface.run("offset", 60, false)
        XCTAssertEqual(strip.scrollOffset.x, 60)
        XCTAssertEqual(surface.cancelledReveals, 1)
        surface.run("by", 5000)
        XCTAssertEqual(strip.scrollOffset.x, 780)
    }

    func testAMirroredStripCountsFromItsLeadingEdge() throws {
        let (surface, strip) = try strip(rightToLeft: true)
        surface.run("offset", 100, false)
        XCTAssertEqual(strip.scrollOffset.x, 680)
        surface.run("by", 50)
        XCTAssertEqual(strip.scrollOffset.x, 630)
        surface.run("card", 4, "leading", false)
        XCTAssertEqual(strip.scrollOffset.x, 420)
        surface.run("card", 4, "trailing", false)
        XCTAssertEqual(strip.scrollOffset.x, 630)
    }

    func testAHiddenPageIsLaidOutBeforeItScrolls() throws {
        let surface = try ScrollSurface("""
        import scroll
        state page = 0
        state bodyHeight = 700
        Pager(selection: $page) {
            Rect().fillWidth().fillHeight()
            VStack(spacing: 0) { ScrollView { Rect().frame(height: bodyHeight).fillWidth() }.fillWidth().fillHeight().id("s") }
        }.fillWidth().fillHeight().id("pager")
        on last() { scroll.to("s", "bottom", false) }
        """, size: CGSize(width: 400, height: 600))
        let pager = try XCTUnwrap(surface.element(id: "pager"))
        let scroll = try XCTUnwrap(surface.element(id: "s"))
        for page in [1, 0] {
            surface.runtime.set("page", .int(page))
            surface.updateNow()
            pager.pagerKeep = -1
            surface.updateNow()
        }
        surface.runtime.set("bodyHeight", 1500)
        surface.updateNow()
        XCTAssertEqual(scroll.contentSize.height, 700)
        XCTAssertTrue(surface.layoutEngine.holdsLayout(in: scroll))
        surface.run("last")
        XCTAssertEqual(surface.heldLayouts, 1)
        XCTAssertEqual(scroll.scrollOffset.y, 900)
    }
}
