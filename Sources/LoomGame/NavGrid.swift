import CLoomBridge
import LoomBridge

public struct LoomNavShape: Hashable {
    public enum Kind: UInt8 { case circle, box }

    public static let coordinateLimit: Float = 1e6
    public static let sizeLimit: Float = 1e5

    public let kind: Kind
    public let x: Float
    public let z: Float
    public let halfWidth: Float
    public let halfDepth: Float
    public let degrees: Float

    public init?(circleX x: Float, z: Float, radius: Float) {
        guard Self.valid(x, z), radius.isFinite, radius > 0, radius <= Self.sizeLimit else { return nil }
        kind = .circle
        self.x = x
        self.z = z
        halfWidth = radius
        halfDepth = radius
        degrees = 0
    }

    public init?(boxX x: Float, z: Float, width: Float, depth: Float, degrees turn: Float = 0) {
        guard Self.valid(x, z), width.isFinite, depth.isFinite, width > 0, depth > 0, width <= 2 * Self.sizeLimit, depth <= 2 * Self.sizeLimit,
              turn.isFinite, abs(turn) <= 1e6 else { return nil }
        var angle = turn.truncatingRemainder(dividingBy: 360)
        if angle < 0 { angle += 360 }
        kind = .box
        self.x = x
        self.z = z
        halfWidth = width * 0.5
        halfDepth = depth * 0.5
        degrees = angle
    }

    static func valid(_ x: Float, _ z: Float) -> Bool {
        x.isFinite && z.isFinite && abs(x) <= coordinateLimit && abs(z) <= coordinateLimit
    }
}

public struct LoomNavPath: Equatable {
    public var points: [SIMD2<Float>]
    public var reached: Bool
}

public final class LoomNavGrid {
    public let originX: Float
    public let originZ: Float
    public let sizeX: Float
    public let sizeZ: Float
    public let cell: Float
    private let object: LoomBridgeObject

    public private(set) var work = 0

    public init?(originX: Float, originZ: Float, sizeX: Float, sizeZ: Float, cell: Float, maxCells: Int = 1 << 20, shapeCellBudget: Int? = nil) {
        guard maxCells > 0 else { return nil }
        let budget = max(0, shapeCellBudget ?? min(maxCells, .max / 16) * 16)
        let wanted = LoomNavFrame(origin_x: originX, origin_z: originZ, size_x: sizeX, size_z: sizeZ, cell: cell,
                                  max_cells: Int64(maxCells), shape_cells: Int64(budget))
        guard let object = try? LoomBridgeObject(loom_nav_grid_new(wanted)) else { return nil }
        self.object = object
        self.originX = originX
        self.originZ = originZ
        self.sizeX = sizeX
        self.sizeZ = sizeZ
        self.cell = cell
    }

    @discardableResult
    public func update(blocked: [LoomNavShape], open: [LoomNavShape]) -> Int {
        var numbers: [Float] = []
        numbers.reserveCapacity((blocked.count + open.count) * 6)
        for shapes in [blocked, open] {
            for shape in shapes {
                numbers.append(Float(shape.kind.rawValue))
                numbers.append(shape.x)
                numbers.append(shape.z)
                numbers.append(shape.halfWidth)
                numbers.append(shape.halfDepth)
                numbers.append(shape.degrees)
            }
        }
        let answer = ask { loom_nav_grid_update($0, numbers, numbers.count, blocked.count) }
        return answer.state == LOOM_BRIDGE_DONE ? Int(answer.updated) : 0
    }

    public func path(from: SIMD2<Float>, to: SIMD2<Float>, radius: Float, maxExpanded: Int = 20_000, smoothingWork: Int = 50_000) -> LoomNavPath? {
        let answer = ask { loom_nav_grid_path($0, Self.segment(from, to, radius), Int64(maxExpanded), Int64(smoothingWork)) }
        guard answer.state == LOOM_BRIDGE_DONE else { return nil }
        let start = SIMD2(answer.x, answer.z), end = SIMD2(answer.to_x, answer.to_z)
        guard answer.count > 2 else { return LoomNavPath(points: answer.count == 1 ? [start] : [start, end], reached: answer.is_true) }
        var numbers = [Float](repeating: 0, count: answer.count * 2)
        guard object.use({ loom_nav_grid_points($0, &numbers, numbers.count) }) == LOOM_BRIDGE_DONE else { return nil }
        let points = stride(from: 0, to: numbers.count, by: 2).map { SIMD2(numbers[$0], numbers[$0 + 1]) }
        return LoomNavPath(points: points, reached: answer.is_true)
    }

    public func reachable(from: SIMD2<Float>, to: SIMD2<Float>, radius: Float) -> Bool {
        ask { loom_nav_grid_reachable($0, Self.segment(from, to, radius)) }.is_true
    }

    public func nearestFree(_ point: SIMD2<Float>, radius: Float) -> SIMD2<Float>? {
        let answer = ask { loom_nav_grid_nearest_free($0, point.x, point.y, radius) }
        return answer.is_true ? SIMD2(answer.x, answer.z) : nil
    }

    private static func segment(_ a: SIMD2<Float>, _ b: SIMD2<Float>, _ radius: Float) -> LoomNavSegment {
        LoomNavSegment(from_x: a.x, from_z: a.y, to_x: b.x, to_z: b.y, radius: radius)
    }

    private func ask(_ call: (UInt64) -> LoomNavAnswer) -> LoomNavAnswer {
        let answer = object.use(call)
        if answer.state != LOOM_BRIDGE_FAILED { work = Int(answer.work) }
        return answer
    }
}
