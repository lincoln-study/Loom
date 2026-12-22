import Foundation
import XCTest
@testable import LoomCore

private final class LockWindow: LoomHostWindow {
    var frame = CGRect(x: 0, y: 0, width: 400, height: 300)
    var windowNumber = 1
    var backingScaleFactor: CGFloat = 2
    var isKeyWindow = true
    weak var focusTarget: LoomFocusTarget?

    func makeKeyAndOrderFront(_ sender: Any?) {}
}

private final class LockWatch: LoomEventMonitor {
    private let stop: () -> Void

    init(_ stop: @escaping () -> Void) {
        self.stop = stop
    }

    func cancel() {
        stop()
    }
}

private final class LockSurface: GestureSurface, LoomPointerLockHost, LoomFocusTarget {
    var pointerLockState: LoomPointerLock?
    var windows = [LockWindow()]
    var allowsPointerLock = true
    var inputCaptureHint: String? = "Press Esc to exit"
    var playbackActive = true
    var acceptsFocus = true
    var isHiddenOrHasHiddenAncestor = false
    var visibleRect = CGRect(x: 0, y: 0, width: 400, height: 300)
    var events: [String] = []

    var pointerWindow: LoomHostWindow? { windows.last }
    var pointerCapture: LoomPointerCapture {
        LoomPointerCapture(lock: { [weak self] in self?.events.append("lock") }, unlock: { [weak self] in self?.events.append("unlock") })
    }

    func takePointerFocus() {
        events.append("focus")
        windows.last?.focusTarget = self
    }

    func watchPointerLock() -> LoomEventMonitor {
        events.append("watch")
        return LockWatch { [weak self] in self?.events.append("stop") }
    }

    func showInputCaptureHint() {
        events.append("hint")
    }

    func press(_ p: CGPoint, modifiers: LoomModifierFlags = [], inWindow: Bool = true) {
        pointerLockMouseDown(.mouseDown(modifiers: modifiers, inWindow: inWindow), at: p)
    }

    func set(_ name: String) {
        runtime.set(name, .bool(true))
        updateNow()
    }
}

final class PointerLockRoutingTests: XCTestCase {
    private let inside = CGPoint(x: 150, y: 120)
    private let control = CGPoint(x: 80, y: 60)
    private let outside = CGPoint(x: 350, y: 250)

    private func surface() throws -> LockSurface {
        try LockSurface("""
        state looks = []
        state log = []
        state off = false
        state unseen = false
        state gone = false
        ZStack(alignment: .topLeading) {
            if !gone {
                Rect().frame(width: 200, height: 150).margin(leading: 50, top: 40)
                    .onLook { looks = looks + [[dx, dy, locked]] }
                    .onScroll { log = log + [[dy, x, y]] }
                    .onMagnify { log = log + [[magnification, x, y]] }
                    .onRotate { log = log + [[degrees, x, y]] }
                    .disabled(off)
                    .hidden(unseen)
            }
            Rect().frame(width: 60, height: 40).margin(leading: 50, top: 40).onTap { }
        }
        """)
    }

    private func lockedSurface() throws -> LockSurface {
        let host = try surface()
        host.press(inside)
        XCTAssertNotNil(host.pointerLockState)
        return host
    }

    private func look(_ dx: Double, _ dy: Double, _ locked: Bool) -> Value {
        .list([.double(dx), .double(dy), .bool(locked)])
    }

    private func row(_ amount: Double, _ x: Double, _ y: Double) -> Value {
        .list([.double(amount), .double(x), .double(y)])
    }

    private func wheel(_ p: CGPoint, _ phase: LoomEventPhase = [], dx: CGFloat = 0, dy: CGFloat = 0) -> LoomInputEvent {
        .scrollWheel(LoomScrollEvent(location: p, phase: phase, momentum: [], dx: dx, dy: dy, timestamp: 1, precise: true, modifiers: [], inverted: false))
    }

    private func pinch(_ kind: LoomPinchEvent.Kind, _ p: CGPoint, _ amount: CGFloat, _ phase: LoomEventPhase = .changed) -> LoomInputEvent {
        .pinch(LoomPinchEvent(kind: kind, location: p, phase: phase, amount: amount))
    }

    func testAClickLocksThePointerAndMovesArriveOncePerFrame() throws {
        let host = try surface()
        host.press(inside)
        XCTAssertEqual(host.events, ["focus", "lock", "watch", "hint"])
        XCTAssertEqual(host.list("looks"), [look(0, 0, true)])
        XCTAssertTrue(host.routeCapturedPointer(.mouseMoved(dx: 3, dy: -2)))
        XCTAssertTrue(host.routeCapturedPointer(.mouseMoved(dx: 4, dy: 1)))
        XCTAssertEqual(host.list("looks").count, 1)
        host.deliverPointerMoves()
        host.deliverPointerMoves()
        XCTAssertEqual(host.list("looks"), [look(0, 0, true), look(7, -1, true)])
        XCTAssertFalse(host.tracksPointer)

        host.press(CGPoint(x: 200, y: 150))
        XCTAssertEqual(host.pointerLockState?.point, inside)
        XCTAssertTrue(host.routeCapturedPointer(.mouseMoved(dx: 1, dy: 2)))
        host.endPointerLock()
        host.endPointerLock()
        XCTAssertEqual(host.list("looks").dropFirst(2), [look(1, 2, false)])
        XCTAssertEqual(host.events, ["focus", "lock", "watch", "hint", "stop", "unlock"])
        XCTAssertFalse(host.routeCapturedPointer(.mouseMoved(dx: 5, dy: 5)))
        host.deliverPointerMoves()
        XCTAssertEqual(host.list("looks").count, 3)
    }

    func testAClickLocksOnlyWhenTheViewAndTheAppAllowIt() throws {
        let refusals: [(String, (LockSurface) -> Void)] = [
            ("no hint", { $0.inputCaptureHint = nil }),
            ("empty hint", { $0.inputCaptureHint = "" }),
            ("no window", { $0.windows = [] }),
            ("another key window", { $0.windows[0].isKeyWindow = false }),
            ("inactive app or a sheet", { $0.allowsPointerLock = false }),
            ("paused", { $0.playbackActive = false }),
            ("hidden view", { $0.isHiddenOrHasHiddenAncestor = true }),
            ("point scrolled out", { $0.visibleRect.size.height = 100 }),
            ("focus refused", { $0.acceptsFocus = false }),
            ("disabled element", { $0.set("off") }),
            ("removed element", { $0.set("gone") }),
        ]
        for (reason, refuse) in refusals {
            let host = try surface()
            refuse(host)
            host.press(inside)
            XCTAssertNil(host.pointerLockState, reason)
            XCTAssertEqual(host.events, [], reason)
        }

        let host = try surface()
        for modifiers in [.control, .command, .option] as [LoomModifierFlags] { host.press(inside, modifiers: modifiers) }
        host.press(inside, inWindow: false)
        host.press(control)
        host.press(outside)
        host.pointerLockMouseDown(.rightMouseDown, at: inside)
        XCTAssertNil(host.pointerLockState)
        XCTAssertEqual(host.events, [])

        host.acceptsFocus = false
        host.windows[0].focusTarget = host
        host.press(inside, modifiers: .shift)
        XCTAssertNotNil(host.pointerLockState)
        XCTAssertEqual(host.events, ["lock", "watch", "hint"])
    }

    func testEscapeShortcutsAndOtherClicksReleaseTheLock() throws {
        let releasing: [LoomInputEvent] = [
            .keyDown(escape: true, modifiers: []), .keyDown(escape: false, modifiers: .command), .rightMouseDown,
            .mouseDown(modifiers: .control, inWindow: true), .mouseDown(modifiers: [], inWindow: false),
        ]
        for event in releasing {
            let host = try lockedSurface()
            host.pointerLockMonitor(event)
            XCTAssertNil(host.pointerLockState, "\(event)")
            XCTAssertEqual(host.events.suffix(2), ["stop", "unlock"], "\(event)")
        }
        let host = try lockedSurface()
        let harmless: [LoomInputEvent] = [
            .keyDown(escape: false, modifiers: [.shift, .option, .control]), .mouseDown(modifiers: .shift, inWindow: true),
            .mouseMoved(dx: 1, dy: 1), wheel(inside, dy: 1), pinch(.magnify, inside, 1), .swipe,
        ]
        for event in harmless { host.pointerLockMonitor(event) }
        XCTAssertNotNil(host.pointerLockState)
        XCTAssertFalse(host.routeCapturedPointer(.keyDown(escape: false, modifiers: [])))
        XCTAssertFalse(host.routeCapturedPointer(.mouseDown(modifiers: [], inWindow: true)))
        XCTAssertFalse(host.routeCapturedPointer(.rightMouseDown))
        XCTAssertNotNil(host.pointerLockState)
        XCTAssertEqual(host.list("log"), [])
    }

    func testTheLockEndsWhenItsElementOrItsViewCannotUseIt() throws {
        let losses: [(String, (LockSurface) -> Void)] = [
            ("disabled element", { $0.set("off") }),
            ("hidden element", { $0.set("unseen") }),
            ("another window", { host in
                host.windows.append(LockWindow())
                host.takePointerFocus()
            }),
            ("no longer the key window", { $0.windows[0].isKeyWindow = false }),
            ("focus went elsewhere", { $0.windows[0].focusTarget = nil }),
            ("paused", { $0.playbackActive = false }),
            ("hidden view", { $0.isHiddenOrHasHiddenAncestor = true }),
            ("lock point scrolled out", { $0.visibleRect.size.height = 100 }),
        ]
        for (reason, lose) in losses {
            for moves in [true, false] {
                let host = try lockedSurface()
                XCTAssertTrue(host.routeCapturedPointer(.mouseMoved(dx: 4, dy: 2)), reason)
                lose(host)
                if moves {
                    XCTAssertFalse(host.routeCapturedPointer(.mouseMoved(dx: 1, dy: 1)), reason)
                } else {
                    host.deliverPointerMoves()
                }
                XCTAssertNil(host.pointerLockState, reason)
                XCTAssertEqual(host.list("looks"), [look(0, 0, true), look(4, 2, false)], reason)
            }
        }
        let host = try lockedSurface()
        XCTAssertTrue(host.routeCapturedPointer(.mouseMoved(dx: 4, dy: 2)))
        host.set("gone")
        host.deliverPointerMoves()
        XCTAssertNil(host.pointerLockState)
        XCTAssertEqual(host.events.last, "unlock")
        XCTAssertEqual(host.list("looks"), [look(0, 0, true)])
    }

    func testGesturesGoToTheLockPointWhileThePointerIsLocked() throws {
        let host = try lockedSurface()
        XCTAssertTrue(host.routeCapturedPointer(wheel(outside, dy: -4)))
        XCTAssertTrue(host.routeCapturedPointer(pinch(.magnify, outside, 0.5)))
        XCTAssertTrue(host.routeCapturedPointer(pinch(.rotate, outside, 30)))
        XCTAssertTrue(host.routeCapturedPointer(.swipe))
        XCTAssertEqual(host.list("log"), [row(-4, 100, 80), row(0.5, 100, 80), row(30, 100, 80)])

        XCTAssertTrue(host.routeCapturedPointer(pinch(.magnify, outside, 0, .ended)))
        XCTAssertTrue(host.routeCapturedPointer(pinch(.rotate, outside, 0, .ended)))
        host.endPointerLock()
        host.runtime.set("log", .list([]))
        XCTAssertFalse(host.routeCapturedPointer(wheel(inside, dy: 1)))
        host.deliverCapturedGesture(wheel(outside, dy: 1))
        host.deliverCapturedGesture(pinch(.rotate, outside, 5, .began))
        XCTAssertEqual(host.list("log"), [])
        host.deliverCapturedGesture(wheel(CGPoint(x: 60, y: 170), dy: 2))
        host.deliverCapturedGesture(pinch(.magnify, CGPoint(x: 70, y: 180), 1, .began))
        host.deliverCapturedGesture(pinch(.rotate, CGPoint(x: 80, y: 185), 3, .began))
        XCTAssertEqual(host.list("log"), [row(2, 10, 130), row(1, 20, 140), row(3, 30, 145)])
    }

    func testAGestureIsCapturedOnlyWhereItHasAHandler() throws {
        let host = try surface()
        XCTAssertTrue(host.capturesGesture(wheel(inside)))
        XCTAssertTrue(host.capturesGesture(pinch(.magnify, inside, 1)))
        XCTAssertTrue(host.capturesGesture(pinch(.rotate, inside, 1)))
        XCTAssertFalse(host.capturesGesture(wheel(outside)))
        XCTAssertFalse(host.capturesGesture(.swipe))
        XCTAssertFalse(host.capturesGesture(.mouseMoved(dx: 1, dy: 1)))
        host.visibleRect.size.height = 100
        XCTAssertFalse(host.capturesGesture(wheel(inside)))
        host.visibleRect.size.height = 300
        host.press(inside)
        XCTAssertTrue(host.capturesGesture(wheel(outside)))
        XCTAssertTrue(host.capturesGesture(.mouseMoved(dx: 1, dy: 1)))

        let kinds: [LoomCapturedGesture] = [.scrollWheel, .magnify, .rotate]
        for (handler, expected) in [("onSwipe", [true, false, false]), ("onMagnify", [false, true, false]), ("onRotate", [false, false, true])] {
            for off in [false, true] {
                let host = try LockSurface("Rect().frame(width: 300, height: 200).\(handler) { }.disabled(\(off))")
                XCTAssertEqual(kinds.map { host.capturesGesture($0, at: inside) }, off ? [false, false, false] : expected, handler)
            }
        }
    }

    func testAWheelGestureThatNobodyScrollsCanBeASwipe() throws {
        func turns(_ steps: [(LoomEventPhase, CGFloat, CGFloat)], rightToLeft: Bool = false, off: Bool = false) throws -> [Value] {
            let host = try LockSurface("""
            state turns = []
            Rect().frame(width: 300, height: 200).onSwipe { turns = turns + [direction] }.disabled(\(off))
            """, rightToLeft: rightToLeft)
            for (phase, dx, dy) in steps { host.deliverCapturedGesture(wheel(inside, phase, dx: dx, dy: dy)) }
            return host.list("turns")
        }
        XCTAssertEqual(try turns([(.began, -1, 0), (.changed, -30, 1), (.changed, -21, 60), (.ended, 0, 0)]), [.int(1)])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 51, 0), (.ended, 0, 0), (.ended, 0, 0)]), [.int(-1)])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 51, 0), (.ended, 0, 0)], rightToLeft: true), [.int(1)])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 50, 0), (.ended, 0, 0)]), [])
        XCTAssertEqual(try turns([(.began, 1, 2), (.changed, 80, 0), (.ended, 0, 0)]), [])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 1, 2), (.changed, 80, 0), (.ended, 0, 0)]), [])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 80, 0), (.cancelled, 0, 0), (.ended, 0, 0)]), [])
        XCTAssertEqual(try turns([(.began, 1, 0), (.changed, 80, 0), (.ended, 0, 0)], off: true), [])

        let host = try LockSurface("ZStack(alignment: .topLeading) { Rect().frame(width: 300, height: 200).onSwipe { } }")
        XCTAssertFalse(host.gestureSwipe(at: outside, phase: .began, dx: 1, dy: 0))
        XCTAssertFalse(host.gestureSwipe(at: inside, phase: .changed, dx: 1, dy: 0))
        XCTAssertFalse(host.gestureSwipe(at: inside, phase: .began, dx: 2, dy: 1))
        XCTAssertTrue(host.gestureSwipe(at: inside, phase: .began, dx: 1, dy: 0))
        XCTAssertFalse(host.gestureSwipe(at: inside, phase: .changed, dx: 0, dy: 0))
        XCTAssertTrue(host.gestureSwipe(at: outside, phase: .changed, dx: 1, dy: 0))
        XCTAssertTrue(host.gestureSwipe(at: outside, phase: .ended, dx: 0, dy: 0))
        XCTAssertFalse(host.gestureSwipe(at: outside, phase: .ended, dx: 0, dy: 0))
    }

    func testOnlyOneHostHoldsTheLock() throws {
        let first = try lockedSurface()
        let second = try lockedSurface()
        XCTAssertNil(first.pointerLockState)
        XCTAssertEqual(first.events.last, "unlock")
        XCTAssertEqual(first.list("looks"), [look(0, 0, true), look(0, 0, false)])
        XCTAssertTrue(LoomPointerLock.owner === second)
        first.endPointerLock()
        XCTAssertTrue(LoomPointerLock.owner === second)
        second.endPointerLock()
        XCTAssertNil(LoomPointerLock.owner)
    }

    func testADroppedLockFreesThePointerOnTheMainThread() throws {
        final class Holder {
            var lock: LoomPointerLock?
        }
        let host = try surface()
        let holder = Holder()
        for background in [false, true] {
            var calls: [String] = []
            let unlocked = expectation(description: "The pointer is free")
            holder.lock = LoomPointerLock(element: host.runtime.root, point: .zero, window: LockWindow(), capture: LoomPointerCapture(lock: { calls.append("lock") }, unlock: {
                XCTAssertTrue(Thread.isMainThread)
                calls.append("unlock")
                unlocked.fulfill()
            }))
            holder.lock?.watch = LockWatch {
                XCTAssertTrue(Thread.isMainThread)
                calls.append("stop")
            }
            if background {
                DispatchQueue.global().async { holder.lock = nil }
            } else {
                holder.lock = nil
                XCTAssertEqual(calls, ["lock", "stop", "unlock"])
            }
            wait(for: [unlocked], timeout: 10)
            XCTAssertEqual(calls, ["lock", "stop", "unlock"])
        }
    }

    func testTheHintIsCentredAtTheTopAndNeverWiderThanTheView() {
        let wide = LoomCaptureHintLayout(text: CGSize(width: 101, height: 15), width: 300, top: 40)
        XCTAssertEqual(wide.pill, CGRect(x: 87, y: 50, width: 125, height: 25))
        XCTAssertEqual(wide.label, CGRect(x: 12, y: 5, width: 101, height: 15))
        let narrow = LoomCaptureHintLayout(text: CGSize(width: 101, height: 15), width: 100, top: 0)
        XCTAssertEqual(narrow.pill, CGRect(x: 8, y: 10, width: 84, height: 25))
        XCTAssertEqual(narrow.label, CGRect(x: -9, y: 5, width: 101, height: 15))
    }
}
