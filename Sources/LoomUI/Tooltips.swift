import AppKit
import QuartzCore
import LoomCore

extension LoomView {
    public var tooltipRegions: [(rect: CGRect, text: String)] {
        zip(tooltipRects, tooltipTags).map { ($0, tooltipOwners[$1]?.description ?? "") }
    }

    func refreshTooltipDocument() {
        tooltipNodes = runtime.document.tooltipNodes
        if !tooltipTags.isEmpty { setTooltips([]) }
    }

    func deferTooltipSync() {
        tooltipSyncDue = CACurrentMediaTime() + 0.15
        guard !tooltipSyncScheduled else { return }
        tooltipSyncScheduled = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in self?.fireDeferredTooltipSync() }
    }

    private func fireDeferredTooltipSync() {
        let wait = tooltipSyncDue - CACurrentMediaTime()
        if wait > 0.005 {
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in self?.fireDeferredTooltipSync() }
            return
        }
        tooltipSyncScheduled = false
        if hasTooltips { syncTooltips() }
    }

    func syncTooltips(includingProjection: Bool = false) {
        guard renderLayerHost == nil || includingProjection else { return }
        guard runtime.realizedTooltipCount > 0 else {
            if !tooltipTags.isEmpty { setTooltips([]) }
            return
        }
        var found: [(CGRect, String)] = []
        collectTooltips(runtime.root, toRoot: .identity, clip: projectedRect(fromView: bounds), into: &found)
        if renderLayerHost != nil {
            found = found.map { (viewRect(fromProjection: $0.0), $0.1) }
        }
        setTooltips(found)
    }

    private func collectTooltips(_ e: Element, toRoot: CGAffineTransform, clip: CGRect, into found: inout [(CGRect, String)]) {
        guard tooltipNodes?.contains(e.node) == true else { return }
        if e.style.hidden || e.style.opacity <= 0 { return }
        if e.kind.isTransparent {
            if let rows = e.lazyRows {
                let pin = e.pinnedRow
                if let span = e.realizedSpan {
                    for index in span {
                        guard let row = rows[index], row !== pin?.row else { continue }
                        collectTooltips(row, toRoot: toRoot, clip: clip, into: &found)
                    }
                }
                if let pin { collectTooltips(pin.row, toRoot: CGAffineTransform(translationX: 0, y: pin.dy).concatenating(toRoot), clip: clip, into: &found) }
                return
            }
            for c in e.children { collectTooltips(c, toRoot: toRoot, clip: clip, into: &found) }
            return
        }
        let shown = LoomView.pose(e).map { $0.concatenating(toRoot) } ?? toRoot
        let frame = e.frame.applying(shown)
        let visible = frame.intersection(clip)
        let onScreen = !visible.isNull && visible.width > 0 && visible.height > 0
        guard onScreen || LoomView.escapesFrame(e) else { return }
        let text = e.style.tooltip
        if onScreen, !text.isEmpty { found.append((visible, text)) }
        guard !e.children.isEmpty else { return }
        var inner = CGPoint(x: e.frame.minX, y: e.frame.minY)
        var childClip = clip
        if e.kind.isScroll {
            inner.x -= e.scrollOffset.x
            inner.y -= e.scrollOffset.y
            childClip = visible
        } else if e.style.clip {
            childClip = visible
        }
        let childToRoot = CGAffineTransform(translationX: inner.x, y: inner.y).concatenating(shown)
        for c in e.children { collectTooltips(c, toRoot: childToRoot, clip: childClip, into: &found) }
    }

    private func setTooltips(_ found: [(CGRect, String)]) {
        var prefix = 0
        while prefix < found.count, prefix < tooltipRects.count, found[prefix].0 == tooltipRects[prefix] {
            if let owner = tooltipOwners[tooltipTags[prefix]], !owner.isEqual(to: found[prefix].1) {
                owner.setString(found[prefix].1)
            }
            prefix += 1
        }
        guard prefix != found.count || prefix != tooltipRects.count else { return }
        for tag in tooltipTags[prefix...] {
            removeToolTip(tag)
            tooltipOwners.removeValue(forKey: tag)
        }
        tooltipTags.removeSubrange(prefix...)
        tooltipRects.removeSubrange(prefix...)
        for (rect, text) in found[prefix...] {
            tooltipRects.append(rect)
            let owner = NSMutableString(string: text)
            let tag = addToolTip(rect, owner: owner, userData: nil)
            tooltipTags.append(tag)
            tooltipOwners[tag] = owner
        }
    }
}

final class LoomCaptureHintPill {
    static var visibleDuration: TimeInterval = 2.5
    let layer = CALayer()
    private let label = CALayer()
    private var hideWork: DispatchWorkItem?
    private var rendered: (text: String, scale: CGFloat, color: CGColor)?

    init() {
        layer.zPosition = 10_000
        layer.masksToBounds = true
        layer.actions = ["position": NSNull(), "bounds": NSNull(), "contents": NSNull()]
        label.actions = ["position": NSNull(), "bounds": NSNull(), "contents": NSNull()]
        layer.addSublayer(label)
    }

    var isShown: Bool { layer.superlayer != nil }

    func show(_ text: String, in host: CALayer, placedIn reference: CALayer, width: CGFloat, top: CGFloat, scale: CGFloat, fill: CGColor, ink: CGColor) {
        let layout = LoomCaptureHintLayout(text: render(text, scale: scale, ink: ink), width: width, top: top)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.backgroundColor = fill
        layer.cornerRadius = layout.pill.height / 2
        layer.frame = host.convert(layout.pill, from: reference)
        label.frame = layout.label
        if layer.superlayer !== host { host.addSublayer(layer) }
        CATransaction.commit()
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = layer.presentation()?.opacity ?? 0
        fade.toValue = 1
        fade.duration = 0.15
        layer.opacity = 1
        layer.add(fade, forKey: "fade")
        hideWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.fadeOut() }
        hideWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + LoomCaptureHintPill.visibleDuration, execute: work)
    }

    func hide() {
        hideWork?.cancel()
        hideWork = nil
        layer.removeAnimation(forKey: "fade")
        layer.removeFromSuperlayer()
    }

    private func fadeOut() {
        hideWork = nil
        CATransaction.begin()
        CATransaction.setCompletionBlock { [weak self] in
            guard let self, self.hideWork == nil, self.layer.opacity == 0 else { return }
            self.layer.removeFromSuperlayer()
        }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 1
        fade.toValue = 0
        fade.duration = 0.3
        layer.opacity = 0
        layer.add(fade, forKey: "fade")
        CATransaction.commit()
    }

    private func render(_ text: String, scale: CGFloat, ink: CGColor) -> CGSize {
        let font = LoomFont.systemFont(ofSize: 12, weight: .medium)
        let caption = LoomCoreTextBackend.Label(text, font: font, color: ink)
        let measured = caption.size
        let size = CGSize(width: ceil(measured.width), height: ceil(measured.height))
        if let rendered, rendered.text == text, rendered.scale == scale, rendered.color == ink { return size }
        let pixelWidth = max(1, Int(size.width * scale))
        let pixelHeight = max(1, Int(size.height * scale))
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: pixelWidth, height: pixelHeight, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return size }
        context.scaleBy(x: scale, y: scale)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
        caption.draw(at: .zero)
        NSGraphicsContext.restoreGraphicsState()
        label.contents = context.makeImage()
        label.contentsScale = scale
        rendered = (text, scale, ink)
        return size
    }
}

extension LoomView {
    public func showInputCaptureHint() {
        guard let text = inputCaptureHint, !text.isEmpty, window != nil, bounds.width > 40, let root = layer else { return }
        let pill = captureHintPill ?? LoomCaptureHintPill()
        captureHintPill = pill
        let scale = window?.backingScaleFactor ?? 2
        let fill = theme.color(nil, default: "text").copy(alpha: 0.86) ?? theme.color(nil, default: "text")
        pill.show(text, in: root, placedIn: content, width: bounds.width, top: max(0, visibleRect.minY), scale: scale, fill: fill, ink: theme.color(nil, default: "background"))
    }

    public var inputCaptureHintShown: Bool { captureHintPill?.isShown == true }

    public func hideInputCaptureHint() {
        captureHintPill?.hide()
    }
}
