import AppKit
import LoomCore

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
    var heldModifiers: LoomModifierFlags { LoomModifierFlags(NSEvent.modifierFlags) }
    var isInWindow: Bool { window != nil }
    var tracksPointer: Bool {
        get { renderer.tracking }
        set { renderer.tracking = newValue }
    }

    public func beginDragGesture(at p: CGPoint) {
        gestureMouseDown(p)
    }

    func dragDidEnd() {
        if !isLiveResizing { settleOffscreenRows() }
    }

    func monitorPinches(_ handle: @escaping (LoomPinchEvent) -> Bool) -> LoomEventMonitor {
        LoomLocalEventMonitor(matching: [.magnify, .rotate]) { [weak self] event in
            guard let self, let window = self.window, event.window === window else { return event }
            let magnifies = event.type == .magnify
            let pinch = LoomPinchEvent(kind: magnifies ? .magnify : .rotate, location: self.convert(event.locationInWindow, from: nil),
                                       phase: LoomEventPhase(event.phase), amount: magnifies ? event.magnification : CGFloat(event.rotation))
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
        gestureScroll(at: p, phase: LoomEventPhase(event.phase), momentum: LoomEventPhase(event.momentumPhase), dx: event.scrollingDeltaX, dy: event.scrollingDeltaY,
                      timestamp: event.timestamp, precise: event.hasPreciseScrollingDeltas, modifiers: LoomModifierFlags(event.modifierFlags), inverted: event.isDirectionInvertedFromDevice)
    }
}
