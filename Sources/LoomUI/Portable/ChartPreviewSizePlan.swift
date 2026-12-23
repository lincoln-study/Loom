import Foundation
import LoomGeometry

enum LoomChartPreviewSizePlan {
    static let maxSide: CGFloat = 16_384

    static func pixelSize(size: CGSize, scale: CGFloat) -> CGSize {
        CGSize(width: size.width * scale, height: size.height * scale)
    }

    static func isValidPreviewSize(width: CGFloat, height: CGFloat) -> Bool {
        width.isFinite && height.isFinite && width > 0 && height > 0 && width <= maxSide && height <= maxSide
    }

    static func bitmapDimensions(width: CGFloat, height: CGFloat) -> (width: Int, height: Int) {
        (Int(ceil(width)), Int(ceil(height)))
    }
}
