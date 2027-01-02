import Foundation

public struct LoomRasterPlan: Equatable {
    public struct Pixels: Equatable {
        public let x: Int
        public let y: Int
        public let width: Int
        public let height: Int

        public init(x: Int, y: Int, width: Int, height: Int) {
            self.x = x
            self.y = y
            self.width = width
            self.height = height
        }
    }

    public let rect: CGRect
    public let scale: CGFloat
    public let flipped: Bool
    public let width: Int
    public let height: Int

    public init?(_ rect: CGRect, scale: CGFloat, flipped: Bool) {
        var packet = LoomPicturePacket(6, 0)
        packet.rect(rect)
        packet.f64(scale)
        guard var reader = packet.call(), let w = reader.count(), let h = reader.count() else { return nil }
        self.rect = rect
        self.scale = scale
        self.flipped = flipped
        width = w
        height = h
    }

    public static func cut(_ rect: CGRect, from canvas: CGSize, scale: CGFloat) -> Pixels? {
        var packet = LoomPicturePacket(6, 1)
        packet.rect(rect)
        packet.size(canvas)
        packet.f64(scale)
        guard var reader = packet.call(), let x = reader.count(), let y = reader.count(), let w = reader.count(), let h = reader.count() else { return nil }
        return Pixels(x: x, y: y, width: w, height: h)
    }

    public func place(scaleBy: (CGFloat, CGFloat) -> Void, translateBy: (CGFloat, CGFloat) -> Void) {
        scaleBy(scale, scale)
        if flipped {
            translateBy(0, rect.height)
            scaleBy(1, -1)
        }
        translateBy(-rect.minX, -rect.minY)
    }
}
