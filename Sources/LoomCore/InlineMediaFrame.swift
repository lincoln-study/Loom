import Foundation

public enum LoomInlineMediaFrame {
    public static func rect(from left: CGFloat, to right: CGFloat, ascent: CGFloat, descent: CGFloat) -> CGRect {
        let width = right.rounded(.up) - left.rounded(.down)
        return CGRect(x: left.rounded(.down) - 1, y: (-ascent).rounded(.down) - 2, width: width + width.truncatingRemainder(dividingBy: 2) + 4, height: (ascent + descent).rounded(.up) + 4)
    }
}

extension LoomShapedLine {
    package func mediaFrame(of range: NSRange, at spot: Spot, metrics: LoomLineMetrics, truncated: Bool = true) -> CGRect? {
        let start = spot.start, ink = spot.ink
        if characterRange.location != range.location, start.primary == 0, truncated || (ink?.minX ?? 0) <= 0 { return nil }
        let left = floor(ink?.minX ?? start.secondary), right = ceil(ink?.maxX ?? spot.end.secondary)
        guard abs(right - left) < 200 else { return nil }
        return LoomInlineMediaFrame.rect(from: min(left, right), to: max(left, right), ascent: metrics.ascent, descent: metrics.descent)
    }
}
