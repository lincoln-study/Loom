import Foundation
import LoomCore

struct LoomGestureState {
    var drag: LoomDragGesture?
    weak var pressElement: Element?
    var pressAnchor: LoomLazyAnchor?
    var pressedPoint: CGPoint = .zero
    weak var magnifyTarget: Element?
    var magnifyResolved = false
    weak var rotateTarget: Element?
    var rotateResolved = false
    var pinchMonitor: LoomEventMonitor?
    weak var scrollTarget: Element?
    var scrollResolved = false
    weak var scrollMomentumTarget: Element?
    var scrollMomentumClaimed = false
    var scrollPoint: CGPoint = .zero

    var isActive: Bool { drag?.active == true || magnifyTarget != nil || rotateTarget != nil }
}

protocol LoomGestureHost: AnyObject {
    var runtime: LoomRuntime { get }
    var gestures: LoomGestureState { get set }
    var dragThreshold: CGFloat { get }
    var heldModifiers: LoomModifierFlags { get }
    var isInWindow: Bool { get }
    var tracksPointer: Bool { get set }

    func hit(_ e: Element, _ p: CGPoint, _ match: (Element) -> Bool) -> (Element, CGPoint)?
    func isInteractive(_ e: Element) -> Bool
    func rect(of e: Element) -> CGRect
    func deferOffscreenRows()
    func dragDidEnd()
    func updateIfPending()
    func updateNow()
    func monitorPinches(_ handle: @escaping (LoomPinchEvent) -> Bool) -> LoomEventMonitor
}
