import CLoomBridge
import Foundation
import LoomBridge

struct LoomPicturePacket {
    var bytes: [UInt8] = []

    init(_ tag: UInt8, _ op: UInt8) {
        bytes = [tag, op]
    }

    mutating func u8(_ v: UInt8) { bytes.append(v) }
    mutating func bool(_ v: Bool) { bytes.append(v ? 1 : 0) }
    mutating func f64(_ v: Double) { withLittleEndian(v.bitPattern, count: 8) }
    mutating func f64(_ v: CGFloat) { f64(Double(v)) }
    mutating func size(_ s: CGSize) { f64(s.width); f64(s.height) }
    mutating func rect(_ r: CGRect) { f64(r.origin.x); f64(r.origin.y); f64(r.size.width); f64(r.size.height) }
    mutating func text(_ s: String) {
        let utf8 = Array(s.utf8)
        withLittleEndian(UInt64(utf8.count), count: 4)
        bytes.append(contentsOf: utf8)
    }

    private mutating func withLittleEndian(_ v: UInt64, count: Int) {
        for shift in 0 ..< count { bytes.append(UInt8(truncatingIfNeeded: v >> (shift * 8))) }
    }

    func call() -> LoomRustReader? {
        guard let data = try? loom_picture_context_render(bytes, bytes.count).bytes() else { return nil }
        return LoomRustReader(data)
    }
}

public enum LoomImagePlacement: Equatable {
    case fit, fill, stretch, center
    case slice(Insets), nine(Insets)
    case viewport(CGRect)

    public init?(_ mode: String) {
        var packet = LoomPicturePacket(5, 0)
        packet.text(mode)
        guard var reader = packet.call(), let kind = reader.byte() else { return nil }
        switch kind {
        case 0: self = .fit
        case 1: self = .fill
        case 2: self = .stretch
        case 3: self = .center
        case 4, 5:
            guard let t = reader.double(), let l = reader.double(), let b = reader.double(), let r = reader.double() else { return nil }
            let insets = Insets(top: CGFloat(t), leading: CGFloat(l), bottom: CGFloat(b), trailing: CGFloat(r))
            self = kind == 5 ? .nine(insets) : .slice(insets)
        case 6:
            guard let x = reader.double(), let y = reader.double(), let w = reader.double(), let h = reader.double() else { return nil }
            self = .viewport(CGRect(x: x, y: y, width: w, height: h))
        default: return nil
        }
    }

    package static func viewportRect(_ mode: String) -> CGRect? {
        guard case let .viewport(rect) = Self(mode) else { return nil }
        return rect
    }

    public var insets: Insets? {
        switch self {
        case let .slice(insets), let .nine(insets): return insets
        default: return nil
        }
    }

    public var clips: Bool { self == .fill || self == .center }

    private var tag: UInt8 {
        switch self {
        case .fit: return 0
        case .fill: return 1
        case .stretch: return 2
        case .center: return 3
        case .slice: return 4
        case .nine: return 5
        case .viewport: return 6
        }
    }

    public func rect(of size: CGSize, in frame: CGRect) -> CGRect {
        var packet = LoomPicturePacket(5, 1)
        packet.u8(tag)
        packet.size(size)
        packet.rect(frame)
        guard var reader = packet.call(),
              let x = reader.double(), let y = reader.double(), let w = reader.double(), let h = reader.double() else { return frame }
        return CGRect(x: x, y: y, width: w, height: h)
    }

    public func parts(of size: CGSize, in frame: CGRect, snapped: (CGPoint) -> CGPoint = { $0 }) -> [(target: CGRect, picture: CGRect)] {
        guard size.width > 0, size.height > 0, let insets else { return [(frame, rect(of: size, in: frame))] }
        let left = min(insets.leading, size.width), right = min(insets.trailing, size.width - left)
        let top = min(insets.top, size.height), bottom = min(insets.bottom, size.height - top)
        let near = snapped(CGPoint(x: frame.minX + left, y: frame.minY + top))
        let far = snapped(CGPoint(x: frame.maxX - right, y: frame.maxY - bottom))
        var packet = LoomPicturePacket(5, 2)
        packet.f64(insets.top); packet.f64(insets.leading); packet.f64(insets.bottom); packet.f64(insets.trailing)
        packet.size(size)
        packet.rect(frame)
        packet.bool(true)
        packet.f64(near.x); packet.f64(near.y); packet.f64(far.x); packet.f64(far.y)
        guard var reader = packet.call(), let count = reader.count() else { return [] }
        var out: [(target: CGRect, picture: CGRect)] = []
        out.reserveCapacity(count)
        for _ in 0 ..< count {
            guard let tx = reader.double(), let ty = reader.double(), let tw = reader.double(), let th = reader.double(),
                  let px = reader.double(), let py = reader.double(), let pw = reader.double(), let ph = reader.double() else { break }
            out.append((CGRect(x: tx, y: ty, width: tw, height: th), CGRect(x: px, y: py, width: pw, height: ph)))
        }
        return out
    }
}
