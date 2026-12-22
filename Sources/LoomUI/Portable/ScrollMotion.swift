import Foundation
import LoomCore

struct LoomScrollFlight: Equatable {
    let bottom: Bool
    let target: CGFloat
    let displacement: CGFloat
    let begin: TimeInterval
    let duration: TimeInterval
}

protocol LoomScrollPresentation: AnyObject {
    var localTime: TimeInterval { get }
    var pixelScale: CGFloat { get }
    var contentY: CGFloat { get }
    var shownOffset: CGPoint { get }
    var flightEnd: TimeInterval? { get }

    func residualOffsetY() -> CGFloat
    func extendTrail(_ a: CGFloat, _ b: CGFloat, until end: TimeInterval)
    func stopMotion()
}

protocol LoomScrollMotionHost: AnyObject {
    associatedtype Presentation: LoomScrollPresentation
    associatedtype Timing

    var runtime: LoomRuntime { get }
    var scrollObservers: [(id: Int, strips: Bool, observer: (Element) -> Void)] { get set }
    var nextScrollObserver: Int { get set }
    var scheduleScrollCompletion: (Double, @escaping () -> Void) -> Void { get }

    func scrollPresentation(of e: Element) -> Presentation?
    func willNavigate(_ e: Element)
    func navigate(_ e: Element, by dy: CGFloat)
    func moveScroll(_ e: Element, by dy: CGFloat)
    func scrollByUser(_ e: Element, by dy: CGFloat)
    func fly(_ flight: LoomScrollFlight, on presentation: Presentation, timing: Timing?)
}

extension LoomScrollMotionHost {
    func scroll(_ e: Element, toOffset y: CGFloat, animated: Bool, duration: Double, timing: Timing?, completion: ((Bool) -> Void)?) {
        let maxY = e.maxScrollOffset
        let target = min(max(0, y), maxY)
        let resting = min(max(0, e.scrollOffset.y), maxY)
        if !animated, e.scrollOffset.y != resting, abs(target - resting) <= 0.5 {
            completion?(true)
            return
        }
        willNavigate(e)
        let old = e.scrollOffset.y
        func finish(after interval: Double) {
            guard let completion else { return }
            scheduleScrollCompletion(interval) { [weak e] in
                completion(e.map { abs($0.scrollOffset.y - target) <= 0.5 } ?? false)
            }
        }
        if animated, duration > 0, target == old, let flight = runningFlight(of: e) {
            finish(after: flight.remaining)
            return
        }
        guard animated, duration > 0, let presentation = scrollPresentation(of: e), target != old else {
            if !animated || duration <= 0, let presentation = scrollPresentation(of: e), presentation.flightEnd != nil { presentation.stopMotion() }
            moveScroll(e, by: target - old)
            completion?(true)
            return
        }
        let viewport = e.frame.height
        let presented = old + presentation.residualOffsetY()
        let distance = abs(presented - target)
        let replacing = presentation.flightEnd != nil
        let origin = replacing ? presented : old
        var far = distance > viewport
        let settleMayNear = far && target >= maxY - 0.5 && distance <= 2 * viewport
        if replacing || (far && !settleMayNear) { presentation.stopMotion() }
        let farFrom = min(max(0, presented < target ? target - viewport : target + viewport), maxY)
        presentation.extendTrail(far && !settleMayNear ? farFrom : origin, target, until: presentation.localTime + duration + 0.05)
        let nearP0 = replacing ? -presented : presentation.contentY
        navigate(e, by: target - old)
        if settleMayNear {
            far = abs(presented - e.scrollOffset.y) > viewport
            if far {
                presentation.stopMotion()
                presentation.extendTrail(farFrom, target, until: presentation.localTime + duration + 0.05)
            }
        }
        installScrollFlight(presentation, bottom: target >= maxY - 0.5, target: e.scrollOffset.y, from: far ? -farFrom : nearP0,
                            to: -target, duration: duration, timing: timing)
        finish(after: duration)
    }

    func installScrollFlight(_ presentation: Presentation, bottom: Bool, target: CGFloat, from: CGFloat, to: CGFloat,
                             duration: Double, timing: Timing?, deadline: TimeInterval? = nil) {
        let scale = max(1, presentation.pixelScale)
        let displacement = ((from * scale).rounded() - (to * scale).rounded()) / scale
        let now = presentation.localTime
        let remaining = deadline.map { $0 - now } ?? duration
        guard displacement != 0, remaining > 0 else { return }
        fly(LoomScrollFlight(bottom: bottom, target: target, displacement: displacement, begin: now, duration: remaining), on: presentation, timing: timing)
    }

    func runningFlight(of e: Element) -> (from: CGFloat, remaining: Double)? {
        guard let presentation = scrollPresentation(of: e), let end = presentation.flightEnd else { return nil }
        return (e.scrollOffset.y + presentation.residualOffsetY(), max(0, end - presentation.localTime))
    }

    func catchNavigation(_ e: Element) {
        guard scrollPresentation(of: e)?.flightEnd != nil else { return }
        scrollByUser(e, by: 0)
    }

    func visibleOffsetY(_ e: Element) -> CGFloat {
        guard let presentation = scrollPresentation(of: e), presentation.flightEnd != nil else { return e.scrollOffset.y }
        return e.scrollOffset.y + presentation.residualOffsetY()
    }

    func shownScrollOffset(of e: Element) -> CGPoint {
        guard let presentation = scrollPresentation(of: e) else { return e.scrollOffset }
        guard presentation.flightEnd != nil else { return presentation.shownOffset }
        return CGPoint(x: e.scrollOffset.x, y: e.scrollOffset.y + presentation.residualOffsetY())
    }

    func observeScrolls(strips: Bool, _ observer: @escaping (Element) -> Void) -> Int {
        nextScrollObserver += 1
        var list: [(id: Int, strips: Bool, observer: (Element) -> Void)] = []
        swap(&list, &scrollObservers)
        list.append((nextScrollObserver, strips, observer))
        swap(&list, &scrollObservers)
        return nextScrollObserver
    }

    func stopObservingScrolls(_ id: Int) {
        var list: [(id: Int, strips: Bool, observer: (Element) -> Void)] = []
        swap(&list, &scrollObservers)
        list.removeAll { $0.id == id }
        swap(&list, &scrollObservers)
    }

    func notifyScrollObservers(_ e: Element, runtime: LoomRuntime?) {
        let observers = scrollObservers
        for (_, strips, observer) in observers {
            if let runtime, self.runtime !== runtime { break }
            if e.kind == .hscroll, !strips { continue }
            observer(e)
        }
    }
}
