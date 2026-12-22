import AppKit
import LoomCore

extension ScrollLayer: LoomScrollPresentation {
    var pixelScale: CGFloat { contentsScale }
    var contentY: CGFloat { content.position.y }
    var shownOffset: CGPoint {
        let position = content.presentation()?.position ?? content.position
        return CGPoint(x: -position.x, y: -position.y)
    }
    var flightEnd: TimeInterval? { activeNavigation?.end }

    func stopMotion() {
        cancelReveal()
        dropResiduals()
    }
}

extension LoomView: LoomScrollMotionHost {
    public static let scrollTimingFunction = CAMediaTimingFunction(controlPoints: 0.5, 1.0 + 0.4 / 3.0, 1.0, 1.0)

    public func scroll(_ e: Element, toOffset y: CGFloat, animated: Bool, duration: Double = 0.35, timingFunction: CAMediaTimingFunction? = nil, completion: ((Bool) -> Void)? = nil) {
        scroll(e, toOffset: y, animated: animated, duration: duration, timing: timingFunction, completion: completion)
    }

    public func scrollFlight(of e: Element) -> (from: CGFloat, remaining: Double)? {
        runningFlight(of: e)
    }

    public func visualScrollOffset(of e: Element) -> CGPoint {
        shownScrollOffset(of: e)
    }

    public func scrollContentLayers(of e: Element) -> [CALayer] {
        guard let s = e.renderObject as? ScrollLayer else { return [] }
        return [s.content] + (s.mirror.map { [$0] } ?? [])
    }

    @discardableResult
    public func addScrollObserver(strips: Bool = false, _ observer: @escaping (Element) -> Void) -> Int {
        observeScrolls(strips: strips, observer)
    }

    public func removeScrollObserver(_ id: Int) {
        stopObservingScrolls(id)
    }

    func scrollPresentation(of e: Element) -> ScrollLayer? {
        e.renderObject as? ScrollLayer
    }

    func willNavigate(_ e: Element) {
        releaseHeldPositionForNavigation(e)
        layerScroll?.reset(e)
    }

    func navigate(_ e: Element, by dy: CGFloat) {
        navigateScroll(e, by: dy)
    }

    func fly(_ flight: LoomScrollFlight, on layer: ScrollLayer, timing: CAMediaTimingFunction?) {
        let a = timing == nil ? LoomLayerScrolling.scrollAnimation(duration: flight.duration) : CABasicAnimation(keyPath: "position")
        a.fromValue = NSValue(point: CGPoint(x: 0, y: flight.displacement))
        a.toValue = NSValue(point: .zero)
        a.isAdditive = true
        a.beginTime = flight.begin
        a.duration = flight.duration
        if let timing { a.timingFunction = timing }
        if #available(macOS 12.0, *), let range = LoomFrameClock.fastRange(screenRate: Float(window?.screen?.maximumFramesPerSecond ?? 60), lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled) { a.preferredFrameRateRange = range }
        layer.installNavigation(a, bottom: flight.bottom, target: flight.target)
    }
}
