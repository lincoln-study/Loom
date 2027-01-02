import Foundation

public struct LoomSymbolStyle: Hashable {
    public let size: CGFloat
    public let weight: String?
    public let fallback: String?

    public init?(_ value: Value) {
        guard case let .record(r) = value else { return nil }
        var packet = LoomPicturePacket(7, 0)
        packet.f64(r["size"]?.asDouble ?? 0)
        var reader = packet.call()
        size = CGFloat(reader?.double() ?? 0)
        weight = r["weight"]?.asString.flatMap { $0.isEmpty ? nil : $0 }
        fallback = r["fallback"]?.asString.flatMap { $0.isEmpty ? nil : $0 }
    }

    public static func style(from value: Value, isSymbol: Bool) -> LoomSymbolStyle? {
        guard case .record = value, isSymbol else { return nil }
        return LoomSymbolStyle(value)
    }

    public static func fallback(from value: Value, isSymbol: Bool, available: () -> Bool) -> String? {
        guard let style = style(from: value, isSymbol: isSymbol), let fallback = style.fallback, !available() else { return nil }
        return fallback
    }

    public static func isAvailable(_ name: String) -> Bool { LoomSymbolAvailability.isAvailable(name) }

    public static func rasterSize(natural: CGSize, mode: String, hasSliceOrNine: Bool, scale: CGFloat) -> CGSize? {
        var packet = LoomPicturePacket(7, 1)
        packet.size(natural)
        packet.text(mode)
        packet.bool(hasSliceOrNine)
        packet.f64(scale)
        guard var reader = packet.call(), let w = reader.double(), let h = reader.double() else { return nil }
        return CGSize(width: w, height: h)
    }

    public func natural(_ art: CGSize) -> CGSize? {
        var packet = LoomPicturePacket(7, 2)
        packet.f64(size)
        packet.size(art)
        guard var reader = packet.call(), let w = reader.double(), let h = reader.double() else { return nil }
        return CGSize(width: w, height: h)
    }

    public static func drawRect(natural: CGSize, in size: CGSize, shrinkOnly: Bool) -> CGRect {
        var packet = LoomPicturePacket(7, 3)
        packet.size(natural)
        packet.size(size)
        packet.bool(shrinkOnly)
        guard var reader = packet.call(),
              let x = reader.double(), let y = reader.double(), let w = reader.double(), let h = reader.double() else { return .zero }
        return CGRect(x: x, y: y, width: w, height: h)
    }
}
