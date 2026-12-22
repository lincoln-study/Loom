import Foundation

public struct LoomPointerCapture {
    public var lock: () -> Void
    public var unlock: () -> Void

    public init(lock: @escaping () -> Void, unlock: @escaping () -> Void) {
        self.lock = lock
        self.unlock = unlock
    }
}

package final class LoomPointerLock {
    package static weak var owner: LoomPointerLockHost?

    weak var element: Element?
    weak var window: LoomHostWindow?
    let point: CGPoint
    var dx: CGFloat = 0
    var dy: CGFloat = 0
    var watch: LoomEventMonitor?
    private let capture: LoomPointerCapture
    private var captured = true

    package init(element: Element, point: CGPoint, window: LoomHostWindow, capture: LoomPointerCapture) {
        self.element = element
        self.point = point
        self.window = window
        self.capture = capture
        capture.lock()
    }

    func end() {
        guard captured else { return }
        captured = false
        watch?.cancel()
        watch = nil
        capture.unlock()
    }

    deinit {
        guard captured else { return }
        if Thread.isMainThread {
            end()
            return
        }
        let watch = watch
        let capture = capture
        DispatchQueue.main.async {
            watch?.cancel()
            capture.unlock()
        }
    }
}

package struct LoomCaptureHintLayout {
    package let pill: CGRect
    package let label: CGRect

    package init(text: CGSize, width: CGFloat, top: CGFloat) {
        let height = ceil(text.height) + 10
        let pillWidth = min(width - 16, ceil(text.width) + 24)
        pill = CGRect(x: floor((width - pillWidth) / 2), y: top + 10, width: pillWidth, height: height)
        label = CGRect(x: floor((pillWidth - text.width) / 2), y: floor((height - text.height) / 2), width: text.width, height: text.height)
    }
}

package enum LoomCapturedGesture {
    case scrollWheel
    case magnify
    case rotate
}

package protocol LoomPointerLockHost: LoomGestureHost {
    var pointerLockState: LoomPointerLock? { get set }
    var pointerCapture: LoomPointerCapture { get }
    var pointerWindow: LoomHostWindow? { get }
    var allowsPointerLock: Bool { get }
    var inputCaptureHint: String? { get }
    var playbackActive: Bool { get }
    var acceptsFocus: Bool { get }
    var isHiddenOrHasHiddenAncestor: Bool { get }
    var visibleRect: CGRect { get }

    func takePointerFocus()
    func watchPointerLock() -> LoomEventMonitor
    func showInputCaptureHint()
}

package extension LoomPointerLockHost {
    private func lookTarget(at p: CGPoint) -> Element? {
        guard runtime.lookHandlers, let e = hit(runtime.root, p, { $0.style.onLook != nil && !$0.style.disabled })?.0 else { return nil }
        if controlAbove(e, at: p, scrollOnly: false) { return nil }
        return e
    }

    func pointerLockMouseDown(_ event: LoomInputEvent, at p: CGPoint) {
        guard runtime.lookHandlers, pointerLockState == nil, case let .mouseDown(modifiers, inWindow) = event, inputCaptureHint?.isEmpty == false,
              modifiers.intersection([.control, .command, .option]).isEmpty,
              let window = pointerWindow, inWindow, window.isKeyWindow, allowsPointerLock, playbackActive,
              !isHiddenOrHasHiddenAncestor, visibleRect.contains(p), let e = lookTarget(at: p) else { return }
        if window.focusTarget !== self, acceptsFocus { takePointerFocus() }
        guard window.focusTarget === self else { return }
        beginPointerLock(e, at: p, in: window)
    }

    private func beginPointerLock(_ e: Element, at p: CGPoint, in window: LoomHostWindow) {
        LoomPointerLock.owner?.endPointerLock()
        let lock = LoomPointerLock(element: e, point: p, window: window, capture: pointerCapture)
        pointerLockState = lock
        LoomPointerLock.owner = self
        lock.watch = watchPointerLock()
        deliverLook(e, dx: 0, dy: 0, locked: true)
        showInputCaptureHint()
    }

    func endPointerLock() {
        guard let lock = pointerLockState else { return }
        pointerLockState = nil
        if LoomPointerLock.owner === self { LoomPointerLock.owner = nil }
        lock.end()
        if let e = lock.element, e.style.onLook != nil, LoomLazyAnchor.isAttached(e, in: runtime) {
            deliverLook(e, dx: lock.dx, dy: lock.dy, locked: false)
        }
    }

    func pointerLockMonitor(_ event: LoomInputEvent) {
        guard pointerLockState != nil else { return }
        switch event {
        case let .keyDown(escape, modifiers):
            if escape || modifiers.contains(.command) { endPointerLock() }
        case .rightMouseDown:
            endPointerLock()
        case let .mouseDown(modifiers, inWindow):
            if modifiers.contains(.control) || !inWindow { endPointerLock() }
        case .mouseMoved, .scrollWheel, .pinch, .swipe:
            break
        }
    }

    private func validLookElement() -> Element? {
        guard let lock = pointerLockState, let e = lock.element, e.style.onLook != nil, !e.style.disabled, !e.style.hidden, LoomLazyAnchor.isAttached(e, in: runtime),
              let window = pointerWindow, window === lock.window, window.isKeyWindow, window.focusTarget === self,
              playbackActive, !isHiddenOrHasHiddenAncestor, visibleRect.contains(lock.point) else { return nil }
        return e
    }

    func routeCapturedPointer(_ event: LoomInputEvent) -> Bool {
        guard let lock = pointerLockState else { return false }
        switch event {
        case let .mouseMoved(dx, dy):
            guard validLookElement() != nil else {
                endPointerLock()
                return false
            }
            lock.dx += dx
            lock.dy += dy
            return true
        case .scrollWheel, .pinch, .swipe:
            deliverCapturedGesture(event)
            return true
        case .keyDown, .mouseDown, .rightMouseDown:
            return false
        }
    }

    func deliverPointerMoves() {
        guard let lock = pointerLockState, lock.dx != 0 || lock.dy != 0 else { return }
        guard let e = validLookElement() else {
            endPointerLock()
            return
        }
        let dx = lock.dx
        let dy = lock.dy
        lock.dx = 0
        lock.dy = 0
        deliverLook(e, dx: dx, dy: dy, locked: true)
    }

    private func deliverLook(_ e: Element, dx: CGFloat, dy: CGFloat, locked: Bool) {
        guard let action = e.style.onLook else { return }
        tracksPointer = true
        runtime.perform(action: action, on: e, arguments: [.double(Double(dx)), .double(Double(dy)), .bool(locked)])
        updateNow()
        tracksPointer = false
    }

    func capturesGesture(_ event: LoomInputEvent) -> Bool {
        if pointerLockState != nil { return true }
        switch event {
        case let .scrollWheel(scroll):
            return capturesGesture(.scrollWheel, at: scroll.location)
        case let .pinch(pinch):
            return capturesGesture(pinch.kind == .magnify ? .magnify : .rotate, at: pinch.location)
        case .keyDown, .mouseDown, .rightMouseDown, .mouseMoved, .swipe:
            return false
        }
    }

    func capturesGesture(_ gesture: LoomCapturedGesture, at p: CGPoint) -> Bool {
        guard visibleRect.contains(p) else { return false }
        switch gesture {
        case .scrollWheel:
            if runtime.scrollHandlers, scrollHandler(at: p) != nil { return true }
            return hit(runtime.root, p, { $0.style.onSwipe != nil && !$0.style.disabled }) != nil
        case .magnify:
            return runtime.pinchHandlers && hit(runtime.root, p, { $0.style.onMagnify != nil && !$0.style.disabled }) != nil
        case .rotate:
            return runtime.pinchHandlers && hit(runtime.root, p, { $0.style.onRotate != nil && !$0.style.disabled }) != nil
        }
    }

    func deliverCapturedGesture(_ event: LoomInputEvent) {
        switch event {
        case let .scrollWheel(scroll):
            let p = pointerLockState?.point ?? scroll.location
            if runtime.scrollHandlers, gestureScroll(scroll, at: p) { return }
            _ = gestureSwipe(at: p, phase: scroll.phase, dx: scroll.dx, dy: scroll.dy)
        case let .pinch(pinch):
            let p = pointerLockState?.point ?? pinch.location
            switch pinch.kind {
            case .magnify: _ = gestureMagnify(at: p, phase: pinch.phase, magnification: pinch.amount)
            case .rotate: _ = gestureRotate(at: p, phase: pinch.phase, degrees: pinch.amount)
            }
        case .keyDown, .mouseDown, .rightMouseDown, .mouseMoved, .swipe:
            break
        }
    }
}
