import AppKit
import LoomCore
@_exported import struct LoomCore.LoomPointerCapture

extension LoomView: DocumentEventHost {
    var documentEventTime: Double { CACurrentMediaTime() }

    func removeWindowInputMonitor() {
        if let monitor = windowInputMonitor { NSEvent.removeMonitor(monitor) }
        windowInputMonitor = nil
    }

    func updateWindowInputMonitor() {
        let needed = window != nil && runtime.trust == .app && runtime.hasHandler(Self.windowInputHandler)
        if needed, windowInputMonitor == nil {
            windowInputMonitor = NSEvent.addLocalMonitorForEvents(matching: [.scrollWheel, .leftMouseDown, .rightMouseDown]) { [weak self] event in
                guard let self, let window = self.window, event.window === window, self.runtime.trust == .app else { return event }
                self.reportWindowInput(event, in: window)
                return event
            }
        } else if !needed {
            removeWindowInputMonitor()
        }
    }

    func reportWindowInput(_ event: NSEvent, in window: NSWindow) {
        let input: DocumentWindowInput
        switch event.type {
        case .scrollWheel:
            let phase: DocumentWindowInput.Phase = event.phase.contains(.began) ? .began : event.phase.contains(.ended) ? .ended
                : event.phase.contains(.cancelled) ? .cancelled : event.phase.isEmpty ? .none : .changed
            input = .scroll(dx: Double(event.scrollingDeltaX), dy: Double(event.scrollingDeltaY), phase: phase,
                            precise: event.hasPreciseScrollingDeltas, momentum: !event.momentumPhase.isEmpty)
        case .leftMouseDown: input = .primary(control: event.modifierFlags.contains(.control))
        default: input = .context
        }
        reportWindowInput(input, over: windowInputIsOver(event, in: window))
    }

    private func windowInputIsOver(_ event: NSEvent, in window: NSWindow) -> Bool {
        guard bounds.contains(convert(event.locationInWindow, from: nil)), let content = window.contentView,
              let hit = content.hitTest(content.convert(event.locationInWindow, from: nil)) else { return false }
        return hit.isDescendant(of: self)
    }
}

extension LoomEventPhase {
    init(_ phase: NSEvent.Phase) {
        self.init(rawValue: phase.rawValue)
    }
}

extension LoomModifierFlags {
    init(_ flags: NSEvent.ModifierFlags) {
        self.init(rawValue: flags.rawValue)
    }
}

extension LoomScrollEvent {
    init(_ event: NSEvent, at location: CGPoint) {
        self.init(location: location, phase: LoomEventPhase(event.phase), momentum: LoomEventPhase(event.momentumPhase), dx: event.scrollingDeltaX, dy: event.scrollingDeltaY,
                  timestamp: event.timestamp, precise: event.hasPreciseScrollingDeltas, modifiers: LoomModifierFlags(event.modifierFlags), inverted: event.isDirectionInvertedFromDevice)
    }
}

extension LoomInputEvent {
    init?(_ event: NSEvent, in view: LoomView) {
        switch event.type {
        case .keyDown:
            self = .keyDown(escape: event.keyCode == 53, modifiers: LoomModifierFlags(event.modifierFlags))
        case .leftMouseDown:
            self = .mouseDown(modifiers: LoomModifierFlags(event.modifierFlags), inWindow: event.window === view.window)
        case .rightMouseDown:
            self = .rightMouseDown
        case .mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged:
            self = .mouseMoved(dx: event.deltaX, dy: event.deltaY)
        case .scrollWheel:
            self = .scrollWheel(LoomScrollEvent(event, at: view.convert(event.locationInWindow, from: nil)))
        case .magnify, .rotate:
            let magnifies = event.type == .magnify
            self = .pinch(LoomPinchEvent(kind: magnifies ? .magnify : .rotate, location: view.convert(event.locationInWindow, from: nil),
                                         phase: LoomEventPhase(event.phase), amount: magnifies ? event.magnification : CGFloat(event.rotation)))
        case .swipe:
            self = .swipe
        default:
            return nil
        }
    }
}

final class LoomLocalEventMonitor: LoomEventMonitor {
    private var token: Any?

    init(matching mask: NSEvent.EventTypeMask, handler: @escaping (NSEvent) -> NSEvent?) {
        token = NSEvent.addLocalMonitorForEvents(matching: mask, handler: handler)
    }

    deinit {
        cancel()
    }

    func cancel() {
        guard let token else { return }
        self.token = nil
        NSEvent.removeMonitor(token)
    }
}

extension LoomView: LoomGestureHost {
    public var pointerGestureActive: Bool { gestures.isActive }
    package var heldModifiers: LoomModifierFlags { LoomModifierFlags(NSEvent.modifierFlags) }
    package var isInWindow: Bool { window != nil }
    package var tracksPointer: Bool {
        get { renderer.tracking }
        set { renderer.tracking = newValue }
    }

    public func beginDragGesture(at p: CGPoint) {
        gestureMouseDown(p)
    }

    package func dragDidEnd() {
        if !isLiveResizing { settleOffscreenRows() }
    }

    package func monitorPinches(_ handle: @escaping (LoomPinchEvent) -> Bool) -> LoomEventMonitor {
        LoomLocalEventMonitor(matching: [.magnify, .rotate]) { [weak self] event in
            guard let self, let window = self.window, event.window === window, case let .pinch(pinch)? = LoomInputEvent(event, in: self) else { return event }
            return handle(pinch) ? nil : event
        }
    }

    func gestureMagnify(_ event: NSEvent, at p: CGPoint) -> Bool {
        gestureMagnify(at: p, phase: LoomEventPhase(event.phase), magnification: event.magnification)
    }

    func gestureRotate(_ event: NSEvent, at p: CGPoint) -> Bool {
        gestureRotate(at: p, phase: LoomEventPhase(event.phase), degrees: CGFloat(event.rotation))
    }

    func gestureScroll(_ event: NSEvent, at p: CGPoint) -> Bool {
        gestureScroll(LoomScrollEvent(event, at: p), at: p)
    }

    func gestureSwipe(_ event: NSEvent, at p: CGPoint) -> Bool {
        gestureSwipe(at: p, phase: LoomEventPhase(event.phase), dx: event.scrollingDeltaX, dy: event.scrollingDeltaY)
    }
}

extension LoomPointerCapture {
    public static let system = LoomPointerCapture(lock: {
        NSCursor.hide()
        _ = CGAssociateMouseAndMouseCursorPosition(0)
    }, unlock: {
        _ = CGAssociateMouseAndMouseCursorPosition(1)
        NSCursor.unhide()
    })
}

private final class LoomPointerLockWatch: LoomEventMonitor {
    private let stop: () -> Void

    init(_ stop: @escaping () -> Void) {
        self.stop = stop
    }

    func cancel() {
        stop()
    }
}

extension LoomView: LoomPointerLockHost {
    @_spi(LoomTools) public static var pointerCapture = LoomPointerCapture.system
    @_spi(LoomTools) public static var appIsActive: () -> Bool = { NSApp?.isActive == true }

    public var pointerLocked: Bool { pointerLockState != nil }
    package var pointerCapture: LoomPointerCapture { LoomView.pointerCapture }
    package var pointerWindow: LoomHostWindow? { window }
    package var allowsPointerLock: Bool { LoomView.appIsActive() && window?.attachedSheet == nil && NSApp?.modalWindow == nil }

    public static func releaseActivePointerLock() {
        LoomPointerLock.owner?.endPointerLock()
    }

    public func releasePointerLock() {
        endPointerLock()
    }

    @_spi(LoomTools) public func flushPointerLook() {
        deliverPointerMoves()
    }

    package func takePointerFocus() {
        window?.makeFirstResponder(self)
    }

    package func watchPointerLock() -> LoomEventMonitor {
        let window = window
        let restoresMouseMoved = window?.acceptsMouseMovedEvents == false
        if restoresMouseMoved { window?.acceptsMouseMovedEvents = true }
        let center = NotificationCenter.default
        let release: (Notification) -> Void = { [weak self] _ in self?.releasePointerLock() }
        var observers: [NSObjectProtocol] = []
        for name in [NSWindow.didResignKeyNotification, NSWindow.willBeginSheetNotification, NSWindow.willCloseNotification, NSWindow.didMiniaturizeNotification] {
            observers.append(center.addObserver(forName: name, object: window, queue: .main, using: release))
        }
        observers.append(center.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: window, queue: .main) { [weak self, weak window] _ in
            if window?.occlusionState.contains(.visible) != true { self?.releasePointerLock() }
        })
        for name in [NSApplication.willResignActiveNotification, NSApplication.didResignActiveNotification, NSApplication.willTerminateNotification] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main, using: release))
        }
        let monitor = LoomLocalEventMonitor(matching: [.keyDown, .leftMouseDown, .rightMouseDown]) { [weak self] event in
            self?.pointerLockMonitor(event)
            return event
        }
        let stopFrames = loomFrames(maxFps: 0) { [weak self] _ in self?.flushPointerLook() }
        return LoomPointerLockWatch { [weak window] in
            for observer in observers { center.removeObserver(observer) }
            monitor.cancel()
            stopFrames()
            if restoresMouseMoved { window?.acceptsMouseMovedEvents = false }
        }
    }

    func pointerLockMouseDown(_ event: NSEvent, at p: CGPoint) {
        if let event = LoomInputEvent(event, in: self) { pointerLockMouseDown(event, at: p) }
    }

    func pointerLockMonitor(_ event: NSEvent) {
        if let event = LoomInputEvent(event, in: self) { pointerLockMonitor(event) }
    }

    public func routeCapturedPointer(_ event: NSEvent) -> Bool {
        guard pointerLocked, let event = LoomInputEvent(event, in: self) else { return false }
        return routeCapturedPointer(event)
    }

    public func capturesGesture(_ event: NSEvent) -> Bool {
        guard let event = LoomInputEvent(event, in: self) else { return pointerLocked }
        return capturesGesture(event)
    }

    public func deliverCapturedGesture(_ event: NSEvent) {
        if let event = LoomInputEvent(event, in: self) { deliverCapturedGesture(event) }
    }
}
