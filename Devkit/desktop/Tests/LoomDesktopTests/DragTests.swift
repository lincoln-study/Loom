@testable import LoomDesktop
@testable import LoomRenderer
@testable import LoomUI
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

final class LedDutyTests: WindowStageTestCase {
    private var heard: [String] = []

    private func page(_ source: String) throws -> LoomView {
        let view = LoomView(document: try LoomCompiler.compile(source), context: LoomUIContext(theme: .light, localize: { $0 }), frame: window.root.bounds, trust: .app)
        view.onEmit = { [weak self] event, values in self?.heard.append(([event] + values.map(\.text)).joined(separator: " ")) }
        return view
    }

    private func lead(step: @escaping (Int) -> Void) throws {
        loom_host_open_window(0, "Loom", Float(size.width), Float(size.height), false, false, try XCTUnwrap(Desktop.main.lead()))
        _ = try captureData(size, wait: 0.1, step: { step($0); return $0 < 14 })
    }

    func testAHeldRowOfALedWindowHearsItsLongPress() throws {
        window.root.addSubview(try page("""
        VStack(spacing: 0) {
            for row in ["a", "b"] key row {
                Rect().frame(width: 400, height: 40).id(row).onLongPress { emit("hold") }
            }.onMove { emit("move", from, to) }
        }.frame(width: 400, height: 300, alignment: .top)
        """))
        try lead { if $0 == 2 { loom_host_send_mouse(1, 100, 20, false, 1) } }
        XCTAssertEqual(heard, ["hold"])
    }

    func testAPageThatLeftALedWindowHearsThatThePointerIsGone() throws {
        let outer = try page("""
        state shown = true
        VStack(spacing: 0) { if shown { Media("inner").frame(width: 400, height: 300) } }.frame(width: 400, height: 300)
        """)
        let inner = try page("Rect().fillWidth().fillHeight().onHover { emit(\"over\", hovering) }")
        outer.media = { _, _ in inner }
        window.root.addSubview(outer)
        try lead { step in
            if step == 3 { loom_host_send_mouse(0, 100, 60, false, 0) }
            if step == 7 { outer.runtime.set("shown", .bool(false)) }
        }
        XCTAssertEqual(heard, ["over true", "over false"])
        XCTAssertEqual((outer.surface as? Screen)?.shownDocuments.count, 0)
    }

    func testALedWindowThatIsLeftClosesItsEditMenu() throws {
        window.root.addSubview(try page("TextField(\"Name\").frame(width: 400, height: 40).frame(width: 400, height: 300, alignment: .top)"))
        let known = Screen.isWindowActive
        defer { Screen.isWindowActive = known }
        var active = true, opened = false
        Screen.isWindowActive = { active }
        try lead { [stage] step in
            if step == 2 { loom_host_send_mouse(1, 100, 20, true, 1) }
            if step == 7 { (opened, active) = (stage?.screen.showsMenu == true, false) }
        }
        XCTAssertTrue(opened)
        XCTAssertEqual(stage.screen.showsMenu, false)
    }
}
