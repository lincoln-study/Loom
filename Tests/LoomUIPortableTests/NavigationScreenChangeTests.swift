@testable import LoomUI
import XCTest

final class NavigationScreenChangeTests: XCTestCase {
    private final class Screen: NavigationScreenEvents {
        let name: String
        let report: (String) -> Void

        init(_ name: String, report: @escaping (String) -> Void) {
            self.name = name
            self.report = report
        }

        func viewWillAppear(_ animated: Bool) { report("\(name) will appear \(animated)") }
        func viewDidAppear(_ animated: Bool) { report("\(name) did appear \(animated)") }
        func viewWillDisappear(_ animated: Bool) { report("\(name) will disappear \(animated)") }
        func viewDidDisappear(_ animated: Bool) { report("\(name) did disappear \(animated)") }
    }

    private var log: [String] = []

    private func change(_ style: ViewControllerStyle, again: Bool = false, leavesStack: Bool = false) -> NavigationScreenChange<Screen> {
        let chat = Screen("chat") { self.log.append($0) }
        let next = again ? chat : Screen("info") { self.log.append($0) }
        return NavigationScreenChange(previous: chat, next: next, transition: NavigationTransition(style, attached: true, swiping: false, leavesStack: leavesStack, keepLeft: 0))
    }

    private func leave(_ change: NavigationScreenChange<Screen>) {
        change.leave(takeOut: { log.append("take out") }, removeFromStack: { log.append("remove") })
    }

    private func finish(_ change: NavigationScreenChange<Screen>, _ departure: NavigationDeparture) {
        func decide() -> NavigationDeparture {
            log.append("decide")
            return departure
        }
        change.finish(decide(), release: { log.append("release") }, detach: { log.append("detach") })
    }

    func testAScreenShownAgainLeavesBeforeItReturns() {
        XCTAssertTrue(change(.push, again: true).showAgain())
        XCTAssertEqual(log, ["chat will disappear false", "chat did disappear false", "chat will appear false", "chat did appear false"])
        log = []
        XCTAssertFalse(change(.push).showAgain())
        XCTAssertEqual(log, [])
    }

    func testBothScreensMoveDuringAnAnimatedChange() {
        let change = change(.push)
        leave(change)
        XCTAssertEqual(log, ["chat will disappear true", "info will appear true"])
        log = []
        finish(change, .detach)
        XCTAssertEqual(log, ["decide", "detach", "chat did disappear true"])
    }

    func testAnImmediateChangeTakesTheOldPageOutFirst() {
        let change = change(.none)
        leave(change)
        XCTAssertEqual(log, ["chat will disappear false", "take out"])
        log = []
        finish(change, .release)
        XCTAssertEqual(log, ["info will appear false", "decide", "release", "chat did disappear false"])
    }

    func testAScreenShownOnceLeavesTheStackBeforeTheNextOneAppears() {
        leave(change(.pop, leavesStack: true))
        XCTAssertEqual(log, ["chat will disappear true", "remove", "info will appear true"])
        log = []
        leave(change(.none, leavesStack: true))
        XCTAssertEqual(log, ["chat will disappear false", "take out", "remove"])
    }

    func testAScreenThatStaysBesideTheNewOneDoesNotDisappear() {
        finish(change(.push), .stay)
        XCTAssertEqual(log, ["decide"])
    }
}
