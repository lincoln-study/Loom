import Foundation
import LoomGeometry

struct LoomScrollBendLayout: Equatable {
    struct Strip: Equatable {
        let bounds: CGRect
        let position: CGPoint
        let transform: LoomTransform3D
        let portal: CGRect
    }

    static let depth: CGFloat = 25
    static let lead: CGFloat = 4
    static let fade: CGFloat = 6
    static let stripCount = 8
    static let fadeStops = (0 ... 5).map { CGFloat($0) / 5 }

    static func fadeAlpha(at stop: CGFloat) -> CGFloat { 1 - stop * stop }

    let viewport: CGRect
    let clip: CGRect
    let edge: CGRect
    let strips: [Strip]

    init(_ size: CGSize) {
        let depth = Self.depth
        let start = max(0, size.height - depth + Self.lead)
        let full = CGRect(origin: .zero, size: size)
        viewport = full
        clip = CGRect(x: 0, y: 0, width: size.width, height: start)
        edge = CGRect(x: 0, y: size.height - depth, width: size.width, height: depth)
        let step = CGFloat.pi / 2 / CGFloat(Self.stripCount)
        let length = 2 * sin(step / 2) * depth
        strips = (0 ..< Self.stripCount).map { index in
            let angle = CGFloat(index) * step
            var transform = LoomTransform3D.identity
            transform.m34 = 1 / 240
            transform = transform.translatedBy(x: 0, y: sin(angle) * depth, z: (1 - cos(angle)) * depth)
            transform = transform.rotatedBy(angle: angle + step / 2, x: 1, y: 0, z: 0)
            return Strip(bounds: CGRect(x: 0, y: 0, width: size.width, height: length),
                         position: CGPoint(x: size.width / 2, y: Self.lead),
                         transform: transform,
                         portal: full.offsetBy(dx: 0, dy: -start - CGFloat(index) * length))
        }
    }
}
