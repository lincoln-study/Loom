public struct LoomStrokeDash: Equatable {
    public let pattern: [Double]
    public let phase: Double

    public init(pattern: [Double], phase: Double) {
        self.pattern = pattern
        self.phase = phase
    }

    public init?(_ value: Value) {
        let list: [Value]?
        switch value {
        case let .list(lengths):
            list = lengths
            phase = 0
        case let .record(fields):
            list = (fields["pattern"] ?? fields["value"])?.asList
            phase = fields["phase"]?.asDouble ?? 0
        default: return nil
        }
        guard let list, !list.isEmpty else { return nil }
        pattern = list.map { max(0, $0.asDouble ?? 0) }
    }
}

public struct LoomStrokeOverride: Equatable {
    public let trim: StrokeTrim
    public let dash: LoomStrokeDash?
    public let cap: String
    public let join: String

    public init?(_ style: ElementStyle) {
        guard style.stroke != .null || style.dash != .null || !style.lineCap.isEmpty || !style.lineJoin.isEmpty else { return nil }
        trim = StrokeTrim(style.stroke)
        dash = LoomStrokeDash(style.dash)
        cap = style.lineCap
        join = style.lineJoin
    }

    public var look: String { "\(cap)|\(join)|\(dash?.pattern ?? [])|\(dash?.phase ?? 0)" }
}
