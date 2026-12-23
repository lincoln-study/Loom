import AppKit
import LoomCore

public protocol LoomInteractionSnapshotSource: AnyObject {
    var interactionSnapshot: CGImage? { get }
}

public final class LoomInteractionView: NSView {
    weak var host: LoomView?
    let elementId: String
    var capturesSnapshot = true

    init(host: LoomView, elementId: String) {
        self.host = host
        self.elementId = elementId
        super.init(frame: .zero)
        wantsLayer = true
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    public override var isFlipped: Bool { true }

    public override var isHidden: Bool {
        didSet { if isHidden != oldValue { syncHold() } }
    }

    public override func makeBackingLayer() -> CALayer {
        let layer = LoomInteractionLayer()
        layer.onOpacity = { [weak self] in self?.syncHold() }
        return layer
    }

    fileprivate private(set) var isHeld = false

    private func syncHold() {
        let hold = isHidden || (layer?.opacity ?? 1) == 0
        guard hold != isHeld, let host else { return }
        isHeld = hold
        host.setInteractionHeld(hold, id: elementId)
    }

    public override func hitTest(_ point: NSPoint) -> NSView? { nil }

    public override func accessibilityIsIgnored() -> Bool { true }

    public var elementSnapshot: CGImage? {
        capturesSnapshot ? host?.snapshot(id: elementId) : nil
    }

    public override func copy() -> Any {
        let view = NSView(frame: bounds)
        view.wantsLayer = true
        view.layer?.contents = elementSnapshot
        view.layer?.contentsGravity = .resize
        view.layer?.masksToBounds = true
        if let host = host, let e = host.element(id: elementId), let layer = e.renderObject as? CALayer {
            view.layer?.cornerRadius = layer.cornerRadius
        }
        return view
    }
}

final class LoomInteractionLayer: CALayer {
    var onOpacity: (() -> Void)?

    override var opacity: Float {
        didSet { if opacity != oldValue { onOpacity?() } }
    }
}

public extension LoomView {
    func interactionView(id: String) -> NSView? {
        interactionView(id: id, capturesSnapshot: true)
    }

    func interactionView(id: String, capturesSnapshot: Bool) -> NSView? {
        guard let e = element(id: id) else {
            dropInteractionProxy(id: id)
            return nil
        }
        let frame = rect(of: e)
        guard frame.width > 0, frame.height > 0, frame.intersects(bounds) else {
            dropInteractionProxy(id: id)
            return nil
        }
        let proxy: LoomInteractionView
        if let current = interactionProxies[id] {
            proxy = current
        } else {
            pruneDetachedInteractionProxies()
            proxy = LoomInteractionView(host: self, elementId: id)
            interactionProxies[id] = proxy
        }
        proxy.capturesSnapshot = capturesSnapshot
        if proxy.frame != frame { proxy.frame = frame }
        let cornerRadius = Self.interactionCornerRadius(e, frame: frame)
        if proxy.layer?.cornerRadius != cornerRadius { proxy.layer?.cornerRadius = cornerRadius }
        if proxy.superview !== self { addSubview(proxy, positioned: .below, relativeTo: nil) }
        return proxy
    }

    internal static func interactionCornerRadius(_ e: Element, frame: CGRect) -> CGFloat {
        let layerRadius = (e.renderObject as? CALayer)?.cornerRadius ?? 0
        let declared = e.style.morphRadius
        guard declared != .null else { return layerRadius }
        if case let .double(fixed) = declared { return max(0, min(CGFloat(fixed), min(frame.width, frame.height) / 2)) }
        var radius = layerRadius
        if radius <= 0 { radius = e.style.cornerRadius }
        if radius <= 0, LoomSurfaceValues.field(e.style.backdrop, "material")?.text == "glass" {
            radius = LoomSurfaceValues.number(e.style.backdrop, "radius", "cornerRadius", default: 16)
        }
        return max(0, min(radius, min(frame.width, frame.height) / 2))
    }

    internal func dropInteractionProxy(id: String) {
        guard let proxy = interactionProxies[id], !proxy.isHeld, !interactionHidden.contains(id) else { return }
        proxy.host = nil
        proxy.removeFromSuperview()
        interactionProxies[id] = nil
    }

    internal func pruneDetachedInteractionProxies() {
        guard !interactionProxies.isEmpty else { return }
        var live: Set<String> = []
        func visit(_ e: Element) {
            let id = e.style.id
            if !id.isEmpty, interactionProxies[id] != nil { live.insert(id) }
            for c in e.children where e.hostsChosenAlternative(c) { visit(c) }
        }
        visit(runtime.root)
        for id in Array(interactionProxies.keys) where !live.contains(id) { dropInteractionProxy(id: id) }
    }

    func setInteractionHidden(_ hidden: Bool, id: String) {
        invalidateRenderedText()
        var ids: Set<String> = []
        swap(&ids, &interactionHidden)
        if hidden { ids.insert(id) } else { ids.remove(id) }
        swap(&ids, &interactionHidden)
        if !hidden, let proxy = interactionProxies[id] {
            proxy.host = nil
            proxy.removeFromSuperview()
            interactionProxies[id] = nil
        }
        guard let layer = element(id: id)?.renderObject as? CALayer, layer.isHidden != hidden else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.isHidden = hidden
        CATransaction.commit()
    }

    internal func setInteractionHeld(_ held: Bool, id: String) {
        invalidateRenderedText()
        var ids: Set<String> = []
        swap(&ids, &interactionHidden)
        if held { ids.insert(id) } else { ids.remove(id) }
        swap(&ids, &interactionHidden)
        guard let layer = element(id: id)?.renderObject as? CALayer, layer.isHidden != held else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.isHidden = held
        CATransaction.commit()
    }

    func snapshot(id: String) -> CGImage? {
        guard let e = element(id: id) else { return nil }
        if let source = (e.renderObject as? LoomLayer)?.hosted as? LoomInteractionSnapshotSource {
            return source.interactionSnapshot
        }
        if let layer = e.renderObject as? CALayer, layer.sublayers?.isEmpty ?? true, let contents = layer.contents, CFGetTypeID(contents as CFTypeRef) == CGImage.typeID {
            return (contents as! CGImage)
        }
        let frame = rect(of: e)
        guard frame.width > 0, frame.height > 0, let root = layer else { return nil }
        let scale = window?.loomRasterScale ?? 2
        let width = Int((frame.width * scale).rounded(.up)), height = Int((frame.height * scale).rounded(.up))
        guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: LoomBitmap.rowBytes(width), space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return nil }
        ctx.scaleBy(x: scale, y: scale)
        ctx.translateBy(x: 0, y: frame.height)
        ctx.scaleBy(x: 1, y: -1)
        ctx.translateBy(x: -frame.minX, y: -frame.minY)
        let hiddenLayer = e.renderObject as? CALayer
        let wasHidden = hiddenLayer?.isHidden ?? false
        if wasHidden { hiddenLayer?.isHidden = false }
        root.render(in: ctx)
        if wasHidden { hiddenLayer?.isHidden = true }
        return ctx.makeImage()
    }

    internal func applyInteractionHidden() {
        for id in interactionHidden {
            guard let layer = element(id: id)?.renderObject as? CALayer, !layer.isHidden else { continue }
            layer.isHidden = true
        }
    }
}

final class LoomRippleLayer: CALayer {
    static let growDuration: CFTimeInterval = LoomRippleMotion.growDuration

    let wave = CAShapeLayer()

    override func action(forKey event: String) -> CAAction? { nil }

    static func radius(from point: CGPoint, in bounds: CGRect) -> CGFloat { LoomRippleMotion.radius(from: point, in: bounds) }

    static func grow(in host: CALayer, at point: CGPoint, color: CGColor) -> LoomRippleLayer? {
        let bounds = host.bounds
        guard let frame = LoomRippleMotion.wave(from: point, in: bounds) else { return nil }
        let ripple = LoomRippleLayer()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        ripple.frame = bounds
        ripple.cornerRadius = host.cornerRadius
        ripple.maskedCorners = host.maskedCorners
        ripple.masksToBounds = true
        ripple.wave.frame = frame
        ripple.wave.path = CGPath(ellipseIn: ripple.wave.bounds, transform: nil)
        ripple.wave.fillColor = color
        ripple.addSublayer(ripple.wave)
        let layers = host.sublayers ?? []
        let index = layers.firstIndex { !Renderer.isUnderlay($0) } ?? layers.count
        host.insertSublayer(ripple, at: UInt32(index))
        let grow = CABasicAnimation(keyPath: "transform.scale")
        grow.fromValue = 0.0
        grow.toValue = 1.0
        grow.duration = growDuration
        grow.timingFunction = LoomCurve.timingFunction(LoomRippleMotion.growTiming)
        ripple.wave.add(grow, forKey: "grow")
        CATransaction.commit()
        return ripple
    }

    func fade() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock { [weak self] in self?.removeFromSuperlayer() }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = presentation()?.opacity ?? opacity
        fade.toValue = 0.0
        fade.duration = LoomRippleMotion.fadeDuration
        opacity = 0
        add(fade, forKey: "fade")
        CATransaction.commit()
    }
}

extension LoomView {
    func beginRipple(_ e: Element, at p: CGPoint) {
        endRipple()
        guard let host = e.renderObject as? CALayer, let color = renderer.theme.colorOrNil(e.rippleFill(feedback: e.defaultFeedback)) else { return }
        activeRipple = LoomRippleLayer.grow(in: host, at: host.convert(p, from: content), color: color)
    }

    func endRipple() {
        guard let ripple = activeRipple else { return }
        activeRipple = nil
        ripple.fade()
    }
}

extension Element {
    var defaultHoverFeedback: Bool { LoomView.buttonHoverFallback && defaultFeedback }

    var defaultFeedback: Bool { LoomView.buttonFeedback && takesButtonFeedback }
}

extension Renderer {
    func stateBackground(_ e: Element, pressed on: Bool, hovered: Bool) -> CGColor? {
        if on, let press = e.style.pressColor { return theme.color(press, default: "highlight") }
        if hovered, let color = theme.colorOrNil(e.hoverFill(feedback: e.defaultHoverFeedback)) { return color }
        if e.kind == .slider || e.kind == .progress || e.kind == .stepSlider { return nil }
        return theme.colorOrNil(e.style.background) ?? (e.renderObject as? LoomLayer)?.groupBackground
    }

    private func stateContent(_ e: Element) -> LoomStateContent? {
        guard e.style.hasStateContent, let owner = e.stateOwner else { return nil }
        statefulTargets.add(owner)
        return e.stateContent(of: owner, pressed: pressTarget === owner, hovered: hoverTarget === owner)
    }

    func prepareState(_ l: LoomLayer, _ e: Element) {
        guard e.style.hasStateContent || l.hasState else { return }
        let content = stateContent(e), tint = theme.colorOrNil(content?.tint)
        if let i = l as? ImageLayer {
            i.stateImage = content?.image
            i.stateTint = tint
        } else if let t = l as? TextLayer {
            t.stateColor = tint
        }
    }

    func applyStateContent(_ t: Element?) {
        guard let t = t else { return }
        func visit(_ e: Element) {
            if e.style.hasStateContent, e.stateOwner === t, let l = e.renderObject as? LoomLayer {
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                prepareState(l, e)
                l.configure(e, theme: theme)
                CATransaction.commit()
            }
            e.children.forEach(visit)
        }
        visit(t)
    }
}

extension LoomCursor {
    var shape: NSCursor? {
        switch self {
        case .arrow: return .arrow
        case .pointingHand: return .pointingHand
        case .iBeam: return .iBeam
        case .iBeamVertical: return .iBeamCursorForVerticalLayout
        case .crosshair: return .crosshair
        case .openHand: return .openHand
        case .closedHand: return .closedHand
        case .resizeLeft: return .resizeLeft
        case .resizeRight: return .resizeRight
        case .resizeLeftRight: return .resizeLeftRight
        case .resizeUp: return .resizeUp
        case .resizeDown: return .resizeDown
        case .resizeUpDown: return .resizeUpDown
        case .resizeNorthWestSouthEast: return LoomCursor.system("_windowResizeNorthWestSouthEastCursor")
        case .resizeNorthEastSouthWest: return LoomCursor.system("_windowResizeNorthEastSouthWestCursor")
        case .operationNotAllowed: return .operationNotAllowed
        case .dragCopy: return .dragCopy
        case .dragLink: return .dragLink
        case .contextualMenu: return .contextualMenu
        case .disappearingItem: return .disappearingItem
        }
    }

    private static func system(_ selector: String) -> NSCursor? {
        let sel = NSSelectorFromString(selector)
        guard NSCursor.responds(to: sel) else { return nil }
        return NSCursor.perform(sel)?.takeUnretainedValue() as? NSCursor
    }
}

extension LoomView {
    static func cursor(named name: String) -> NSCursor? { LoomCursor(name: name)?.shape }

    func elementCursor(at p: CGPoint) -> NSCursor? {
        guard Self.buttonPointer || pointerCensus.contains(.cursor), let (e, local) = hit(runtime.root, p, {
            !$0.style.cursor.isEmpty || ($0.kind == .stepSlider && isInteractive($0)) ||
                (Self.buttonPointer && !$0.style.disabled && ($0.kind == .button || $0.style.onTap != nil) && $0.style.accessibilityRole != "none")
        }) else { return nil }
        if e.style.cursor.isEmpty && e.kind != .stepSlider { return .pointingHand }
        if e.style.cursor.isEmpty {
            return (e.renderObject as? StepSliderLayer)?.stepRects.contains { $0.contains(local) } == true ? .pointingHand : nil
        }
        return LoomView.cursor(named: e.style.cursor)
    }
}
