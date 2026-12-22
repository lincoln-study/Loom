import Foundation
import LoomCore

extension LoomGestureHost {
    func activePointerTarget(_ handles: (Element) -> Bool) -> Element? {
        var dragged: Element?
        if var drag = gestures.drag { dragged = currentDragElement(&drag) }
        for candidate in [dragged, currentPressElement()] {
            if let e = candidate, !e.style.disabled, handles(e) { return e }
        }
        return nil
    }

    func updatePinchRouting() {
        let needed = runtime.pinchHandlers && isInWindow
            && (activePointerTarget { $0.style.onMagnify != nil || $0.style.onRotate != nil } != nil || gestures.magnifyTarget != nil || gestures.rotateTarget != nil)
        if needed, gestures.pinchMonitor == nil {
            gestures.pinchMonitor = monitorPinches { [weak self] in self?.routePinch($0) == true }
        } else if !needed, let monitor = gestures.pinchMonitor {
            monitor.cancel()
            gestures.pinchMonitor = nil
        }
    }

    func endPinchRouting() {
        endDrag()
        updatePinchRouting()
    }

    func routePinch(_ event: LoomPinchEvent) -> Bool {
        let handled: Bool
        switch event.kind {
        case .magnify: handled = gestureMagnify(at: event.location, phase: event.phase, magnification: event.amount)
        case .rotate: handled = gestureRotate(at: event.location, phase: event.phase, degrees: event.amount)
        }
        updatePinchRouting()
        return handled
    }
}
