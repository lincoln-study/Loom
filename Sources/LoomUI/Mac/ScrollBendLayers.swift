import LoomGeometry
import QuartzCore

final class LoomScrollBend {
    let clip = CALayer()
    let viewport = CALayer()
    let edge = CALayer()
    private let edgeMask = CAGradientLayer()
    private var parts: [(strip: CALayer, portal: CALayer)] = []
    private var size = CGSize.zero

    init?() {
        guard let type = LoomLensRuntime.portalType else { return nil }
        clip.masksToBounds = true
        clip.addSublayer(viewport)
        for _ in 0 ..< LoomScrollBendLayout.stripCount {
            let strip = CALayer()
            strip.anchorPoint = CGPoint(x: 0.5, y: 0)
            strip.masksToBounds = true
            strip.edgeAntialiasingMask = []
            let portal = type.init()
            portal.setValue(viewport, forKey: "sourceLayer")
            portal.setValue(false, forKey: "hidesSourceLayer")
            portal.setValue(false, forKey: "matchesPosition")
            portal.setValue(false, forKey: "matchesTransform")
            strip.addSublayer(portal)
            edge.addSublayer(strip)
            parts.append((strip, portal))
        }
        let stops = LoomScrollBendLayout.fadeStops
        edgeMask.locations = stops.map { NSNumber(value: Double($0)) }
        edgeMask.colors = stops.map { CGColor(gray: 0, alpha: LoomScrollBendLayout.fadeAlpha(at: $0)) }
        edgeMask.startPoint = CGPoint(x: 0, y: 1 - LoomScrollBendLayout.fade / LoomScrollBendLayout.depth)
        edgeMask.endPoint = CGPoint(x: 0, y: 1)
        edge.mask = edgeMask
    }

    func remove() {
        for part in parts { part.portal.setValue(nil, forKey: "sourceLayer") }
        clip.removeFromSuperlayer()
        edge.removeFromSuperlayer()
    }

    func layout(_ size: CGSize) {
        guard self.size != size else { return }
        self.size = size
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let layout = LoomScrollBendLayout(size)
        viewport.frame = layout.viewport
        clip.frame = layout.clip
        edge.frame = layout.edge
        edgeMask.frame = edge.bounds
        for (part, strip) in zip(parts, layout.strips) {
            part.strip.bounds = strip.bounds
            part.strip.position = strip.position
            part.strip.transform = CATransform3D(strip.transform)
            part.portal.frame = strip.portal
        }
    }
}
