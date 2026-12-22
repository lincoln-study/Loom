import Foundation
import LoomCompiler
import XCTest
@testable import LoomCore
@testable import LoomUI

private final class EmptyMeasurer: TextMeasurer {
    func measureText(_ element: Element, maxWidth: CGFloat) -> CGSize { .zero }
    func imageSize(_ element: Element) -> CGSize { .zero }
}

private final class ShownList: LoomScrollPresentation {
    unowned let list: Element
    var localTime: TimeInterval = 10
    var pixelScale: CGFloat = 1
    var flight: LoomScrollFlight?
    var trails: [ClosedRange<CGFloat>] = []
    var trailEnd: TimeInterval = 0
    var stops = 0

    init(_ list: Element) { self.list = list }

    var contentY: CGFloat { -list.scrollOffset.y }
    var shownOffset: CGPoint { CGPoint(x: 0, y: -contentY) }
    var flightEnd: TimeInterval? {
        guard let flight, localTime < flight.begin + flight.duration else { return nil }
        return flight.begin + flight.duration
    }

    func residualOffsetY() -> CGFloat {
        guard let flight, flightEnd != nil else { return 0 }
        return -flight.displacement * CGFloat(1 - (localTime - flight.begin) / flight.duration)
    }

    func extendTrail(_ a: CGFloat, _ b: CGFloat, until end: TimeInterval) {
        trails.append(min(a, b)...max(a, b))
        trailEnd = end
    }

    func stopMotion() {
        stops += 1
        flight = nil
    }
}

private final class Screen: LoomScrollMotionHost {
    typealias Timing = String

    let session: LoomLayoutSession
    let list: Element
    let shown: ShownList
    var runtime: LoomRuntime
    var scrollObservers: [(id: Int, strips: Bool, observer: (Element) -> Void)] = []
    var nextScrollObserver = 0
    var waits: [(delay: Double, work: () -> Void)] = []
    var flights: [LoomScrollFlight] = []
    var timings: [String?] = []
    var released = 0
    var laidOut: (() -> Void)?

    init(_ source: String = "ScrollView { Rect().frame(height: 5000).fillWidth() }") throws {
        func firstScroll(_ e: Element) -> Element? {
            if e.kind.isScroll { return e }
            for child in e.children {
                if let found = firstScroll(child) { return found }
            }
            return nil
        }
        let session = LoomLayoutSession(document: try LoomCompiler.compile(source), measurer: EmptyMeasurer())
        let list = try XCTUnwrap(firstScroll(session.layout(in: CGSize(width: 400, height: 600))))
        self.session = session
        self.list = list
        shown = ShownList(list)
        runtime = session.runtime
    }

    var scheduleScrollCompletion: (Double, @escaping () -> Void) -> Void {
        { [unowned self] delay, work in self.waits.append((delay, work)) }
    }

    func scrollPresentation(of e: Element) -> ShownList? { e === list ? shown : nil }

    func willNavigate(_ e: Element) { released += 1 }

    func navigate(_ e: Element, by dy: CGFloat) {
        moveScroll(e, by: dy)
        laidOut?()
    }

    func moveScroll(_ e: Element, by dy: CGFloat) {
        e.scrollOffset.y = min(max(0, e.scrollOffset.y + dy), e.maxScrollOffset)
    }

    func scrollByUser(_ e: Element, by dy: CGFloat) {
        let y = visibleOffsetY(e)
        shown.stopMotion()
        e.scrollOffset.y = y
        moveScroll(e, by: dy)
    }

    func fly(_ flight: LoomScrollFlight, on shown: ShownList, timing: String?) {
        flights.append(flight)
        timings.append(timing)
        shown.flight = flight
    }

    func go(_ y: CGFloat, animated: Bool = true, duration: Double = 1, timing: String? = nil, completion: ((Bool) -> Void)? = nil) {
        scroll(list, toOffset: y, animated: animated, duration: duration, timing: timing, completion: completion)
    }
}

final class ScrollMotionTests: XCTestCase {
    func testAShortScrollMovesAtOnceAndIsShownFlyingThere() throws {
        let screen = try Screen()
        var landed: Bool?
        screen.go(300, duration: 0.5, timing: "easeOut") { landed = $0 }
        XCTAssertEqual(screen.list.scrollOffset.y, 300)
        XCTAssertEqual(screen.flights, [LoomScrollFlight(bottom: false, target: 300, displacement: 300, begin: 10, duration: 0.5)])
        XCTAssertEqual(screen.timings, ["easeOut"])
        XCTAssertEqual(screen.shown.trails, [0...300])
        XCTAssertEqual(screen.shown.trailEnd, 10.55, accuracy: 1e-9)
        XCTAssertEqual(screen.shown.stops, 0)
        XCTAssertEqual(screen.visibleOffsetY(screen.list), 0)
        XCTAssertNil(landed)
        XCTAssertEqual(screen.waits.map(\.delay), [0.5])
        screen.waits[0].work()
        XCTAssertEqual(landed, true)
    }

    func testAFarScrollFliesOnlyTheLastViewport() throws {
        let screen = try Screen()
        screen.go(3000)
        XCTAssertEqual(screen.list.scrollOffset.y, 3000)
        XCTAssertEqual(screen.flights.last?.displacement, 600)
        XCTAssertEqual(screen.shown.trails, [2400...3000])
        XCTAssertEqual(screen.shown.stops, 1)
        screen.shown.localTime = 20
        screen.go(500)
        XCTAssertEqual(screen.flights.last?.displacement, -600)
        XCTAssertEqual(screen.shown.trails.last, 500...1100)
    }

    func testANewTargetContinuesFromTheShownPosition() throws {
        let screen = try Screen()
        screen.go(400)
        screen.shown.localTime = 10.5
        XCTAssertEqual(screen.visibleOffsetY(screen.list), 200)
        screen.go(100)
        XCTAssertEqual(screen.flights.last, LoomScrollFlight(bottom: false, target: 100, displacement: -100, begin: 10.5, duration: 1))
        XCTAssertEqual(screen.shown.trails.last, 100...200)
        XCTAssertEqual(screen.shown.stops, 1)
        XCTAssertEqual(screen.visibleOffsetY(screen.list), 200)
    }

    func testAskingForTheTargetOfARunningFlightWaitsForIt() throws {
        let screen = try Screen()
        screen.go(400)
        screen.shown.localTime = 10.25
        let flight = try XCTUnwrap(screen.runningFlight(of: screen.list))
        XCTAssertEqual(flight.from, 100)
        XCTAssertEqual(flight.remaining, 0.75)
        var landed: Bool?
        screen.go(400) { landed = $0 }
        XCTAssertEqual(screen.flights.count, 1)
        XCTAssertEqual(screen.waits.map(\.delay), [0.75])
        screen.list.scrollOffset.y = 390
        screen.waits[0].work()
        XCTAssertEqual(landed, false)
    }

    func testAScrollWithoutAnimationEndsTheFlight() throws {
        let screen = try Screen()
        screen.go(400)
        var landed: Bool?
        screen.go(250, animated: false) { landed = $0 }
        XCTAssertEqual(landed, true)
        XCTAssertEqual(screen.list.scrollOffset.y, 250)
        XCTAssertEqual(screen.shown.stops, 1)
        XCTAssertNil(screen.runningFlight(of: screen.list))
        XCTAssertEqual(screen.flights.count, 1)
        XCTAssertTrue(screen.waits.isEmpty)
    }

    func testAShortJumpToTheEndIsMeasuredAgainAfterTheLayout() throws {
        let far = try Screen()
        far.go(3500, animated: false)
        far.go(9000)
        XCTAssertEqual(far.flights, [LoomScrollFlight(bottom: true, target: 4400, displacement: 600, begin: 10, duration: 1)])
        XCTAssertEqual(far.shown.trails, [3500...4400, 3800...4400])
        XCTAssertEqual(far.shown.stops, 1)

        let near = try Screen()
        near.go(3500, animated: false)
        near.laidOut = { near.list.scrollOffset.y = 4000 }
        near.go(9000)
        XCTAssertEqual(near.flights, [LoomScrollFlight(bottom: true, target: 4000, displacement: 900, begin: 10, duration: 1)])
        XCTAssertEqual(near.shown.trails, [3500...4400])
        XCTAssertEqual(near.shown.stops, 0)
    }

    func testAFlightCoversWholePixels() throws {
        let screen = try Screen()
        screen.shown.pixelScale = 2
        screen.installScrollFlight(screen.shown, bottom: false, target: 0, from: -100.3, to: -400.2, duration: 1, timing: nil)
        screen.shown.pixelScale = 0.5
        screen.installScrollFlight(screen.shown, bottom: false, target: 0, from: -100.3, to: -400.2, duration: 1, timing: nil)
        XCTAssertEqual(screen.flights.map(\.displacement), [299.5, 300])
    }

    func testAFlightNeedsADistanceAndTimeBeforeItsDeadline() throws {
        let screen = try Screen()
        screen.installScrollFlight(screen.shown, bottom: false, target: 0, from: -100.1, to: -100.4, duration: 1, timing: nil)
        screen.installScrollFlight(screen.shown, bottom: false, target: 0, from: -100, to: -400, duration: 1, timing: nil, deadline: 10)
        XCTAssertTrue(screen.flights.isEmpty)
        screen.installScrollFlight(screen.shown, bottom: false, target: 0, from: -100, to: -400, duration: 1, timing: nil, deadline: 10.25)
        XCTAssertEqual(screen.flights.map(\.duration), [0.25])
    }

    func testCatchingAFlightKeepsTheShownPosition() throws {
        let screen = try Screen()
        screen.go(400)
        screen.shown.localTime = 10.75
        screen.catchNavigation(screen.list)
        XCTAssertEqual(screen.list.scrollOffset.y, 300)
        XCTAssertEqual(screen.shown.stops, 1)
        screen.catchNavigation(screen.list)
        XCTAssertEqual(screen.shown.stops, 1)
    }

    func testTheShownOffsetFollowsAFlight() throws {
        let screen = try Screen()
        screen.go(400)
        screen.shown.localTime = 10.5
        XCTAssertEqual(screen.shownScrollOffset(of: screen.list), CGPoint(x: 0, y: 200))
        screen.shown.localTime = 12
        XCTAssertEqual(screen.shownScrollOffset(of: screen.list), CGPoint(x: 0, y: 400))
        XCTAssertEqual(screen.visibleOffsetY(screen.list), 400)
        let other = try Screen()
        other.list.scrollOffset.y = 70
        XCTAssertEqual(screen.shownScrollOffset(of: other.list), CGPoint(x: 0, y: 70))
    }

    func testAnOverscrolledListIsLeftToSettleAtTheEdgeItWasSentTo() throws {
        let screen = try Screen()
        for (shown, edge) in [(-40, 0), (4430, 4400)] as [(CGFloat, CGFloat)] {
            var landed: Bool?
            screen.list.scrollOffset.y = shown
            screen.go(edge, animated: false) { landed = $0 }
            XCTAssertEqual(landed, true)
            XCTAssertEqual(screen.list.scrollOffset.y, shown)
            XCTAssertEqual(screen.released, 0)
        }
        screen.go(500, animated: false)
        XCTAssertEqual(screen.list.scrollOffset.y, 500)
        XCTAssertEqual(screen.released, 1)
    }

    func testObserversHearTheScrollsTheyAskedFor() throws {
        let screen = try Screen()
        let strips = try Screen("ScrollView(.horizontal) { Rect().frame(width: 900, height: 40) }")
        XCTAssertEqual(strips.list.kind, .hscroll)
        var heard: [String] = []
        let lists = screen.observeScrolls(strips: false) { _ in heard.append("lists") }
        let all = screen.observeScrolls(strips: true) { _ in heard.append("all") }
        XCTAssertNotEqual(lists, all)
        screen.notifyScrollObservers(screen.list, runtime: nil)
        screen.notifyScrollObservers(strips.list, runtime: nil)
        XCTAssertEqual(heard, ["lists", "all", "all"])
        screen.stopObservingScrolls(lists)
        screen.notifyScrollObservers(screen.list, runtime: screen.runtime)
        XCTAssertEqual(heard, ["lists", "all", "all", "all"])
    }

    func testObserversOfAReplacedDocumentAreNotCalled() throws {
        let screen = try Screen()
        let old = screen.runtime
        let next = try Screen().runtime
        var heard = 0
        _ = screen.observeScrolls(strips: false) { _ in
            heard += 1
            screen.runtime = next
        }
        _ = screen.observeScrolls(strips: false) { _ in heard += 1 }
        screen.notifyScrollObservers(screen.list, runtime: old)
        XCTAssertEqual(heard, 1)
    }
}
