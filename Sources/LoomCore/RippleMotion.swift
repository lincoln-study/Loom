import Foundation

package enum LoomRippleMotion {
    package static let growDuration = 0.65
    package static let fadeDuration = 0.2
    package static let growTiming = LoomTiming.bezier(0.22, 1, 0.36, 1)

    package static func radius(from point: CGPoint, in bounds: CGRect) -> CGFloat {
        let corners = [CGPoint(x: bounds.minX, y: bounds.minY), CGPoint(x: bounds.maxX, y: bounds.minY),
                       CGPoint(x: bounds.minX, y: bounds.maxY), CGPoint(x: bounds.maxX, y: bounds.maxY)]
        return corners.map { hypot($0.x - point.x, $0.y - point.y) }.max() ?? 0
    }

    package static func wave(from point: CGPoint, in bounds: CGRect) -> CGRect? {
        guard bounds.width > 0, bounds.height > 0 else { return nil }
        let reach = max(1, radius(from: point, in: bounds))
        return CGRect(x: point.x - reach, y: point.y - reach, width: reach * 2, height: reach * 2)
    }
}

package extension Element {
    func rippleFill(feedback: Bool) -> ColorRef? {
        guard !style.disabled else { return nil }
        return style.ripple ?? (feedback ? .token("track") : nil)
    }
}
