@testable import LoomDesktop
@testable import LoomRenderer
import CLoomHost
import LoomCompiler
import LoomCore
import XCTest

final class DragTests: ScreenTestCase {
    func testADragThatLostItsReleaseEndsAtTheNextPress() throws {
        let screen = try open("""
        Rect().frame(width: 200, height: 200).onDrag { emit("drag", dx, ended, began) }
        """)
        Desktop.screen = screen
        addTeardownBlock { Desktop.screen = nil }
        let page = try XCTUnwrap(screen.leadPage())
        loom_host_open_window(0, "Loom", Float(size.width), Float(size.height), false, false, page)
        let steps: [(UInt32, Float)] = [(1, 100), (3, 120), (0, 100), (1, 100), (3, 120), (2, 120)]
        var next = 0
        _ = try captureData(size, step: { _ in
            guard next < steps.count else { return false }
            loom_host_send_mouse(steps[next].0, steps[next].1, 100, false, 1)
            next += 1
            return true
        })
        XCTAssertEqual(events, ["drag 20 false true", "drag 20 true false", "drag 20 false true", "drag 20 true false"])
    }

    func testAHeldRowOfALedWindowHearsItsLongPress() throws {
        let screen = try open("""
        VStack(spacing: 0) {
            for row in ["a", "b"] key row {
                Rect().frame(width: 200, height: 40).id(row).onLongPress { emit("hold") }
            }.onMove(hold: true) { emit("move", from, to) }
        }
        """)
        try lead(screen) { if $0 == 1 { loom_host_send_mouse(1, 100, 20, false, 1) } }
        XCTAssertEqual(events, ["hold"])
    }

    func testAPageThatLeftALedWindowHearsThatThePointerIsGone() throws {
        let window = try open("""
        state shown = true
        VStack(spacing: 0) { if shown { Media("screen:child").frame(width: 200, height: 120) } }
        """)
        var child: Screen? = try open("Rect().fillWidth().fillHeight().onHover { emit(\"over\", hovering) }")
        weak var left = child
        window.embedded = { $0 == "screen:child" ? child : nil }
        events = []
        try lead(window) { step in
            if step == 2 { loom_host_send_mouse(0, 100, 60, false, 0) }
            if step == 6 { window.runtime.set("shown", .bool(false)) }
            if step == 8 { child = nil }
        }
        XCTAssertEqual(events, ["over true", "over false"])
        XCTAssertNil(left)
    }

    func testALedWindowThatIsLeftClosesItsEditMenu() throws {
        let screen = try open("TextField(\"Name\").frame(width: 200, height: 40)")
        var active = true, opened = false
        hold(Screen.isWindowActive, { active }) { Screen.isWindowActive = $0 }
        try lead(screen) { step in
            if step == 1 { loom_host_send_mouse(1, 100, 100, true, 1) }
            if step == 4 { (opened, active) = (screen.showsMenu, false) }
        }
        XCTAssertTrue(opened)
        XCTAssertFalse(screen.showsMenu)
    }

    func testALedWindowHoversARowOnceWhenAScrollBringsItUnderThePointer() throws {
        let screen = try open("""
        ScrollView { VStack(spacing: 0) { for i in [0, 1, 2, 3, 4, 5] key i { Rect().frame(width: 200, height: 60).onHover { emit("over", i, hovering) } } } }.frame(width: 200, height: 200)
        """)
        try lead(screen) { step in
            if step == 1 { loom_host_send_mouse(0, 100, 30, false, 0) }
            if step == 4 { loom_host_send_scroll(100, 30, 0, -60) }
        }
        XCTAssertEqual(events, ["over 0 true", "over 0 false", "over 1 true"])
    }

    private func lead(_ screen: Screen, step: @escaping (Int) -> Void) throws {
        Desktop.screen = screen
        addTeardownBlock { Desktop.screen = nil }
        loom_host_open_window(0, "Loom", Float(size.width), Float(size.height), false, false, try XCTUnwrap(screen.leadPage()))
        _ = try captureData(size, wait: 0.1, frame: { _ in }, step: { step($0); return $0 < 12 })
    }
}
