public struct LoomBarButtonSpec: Equatable {
    public enum Kind: Equatable {
        case image(String)
        case text(String)

        public var isText: Bool {
            if case .text = self { return true }
            return false
        }
    }

    public let id: String
    public let kind: Kind
    public let label: String?
    public let hidden: Bool
    public let enabled: Bool
    public let menu: Bool

    public init(id: String, kind: Kind, label: String? = nil, hidden: Bool = false, enabled: Bool = true, menu: Bool = false) {
        self.id = id
        self.kind = kind
        self.label = label
        self.hidden = hidden
        self.enabled = enabled
        self.menu = menu
    }

    public static func parse(_ value: Value?) -> [LoomBarButtonSpec] {
        guard let value, var reader = loomPageAsk([.string("chrome"), .string("barButtons"), value]),
              let count = reader.count() else { return [] }
        return (0..<count).compactMap { _ in
            guard let id = reader.text(), let bits = reader.byte(), let content = reader.text() else { return nil }
            let label = bits & 16 != 0 ? reader.text() : nil
            return LoomBarButtonSpec(id: id, kind: bits & 1 != 0 ? .text(content) : .image(content), label: label,
                                     hidden: bits & 2 != 0, enabled: bits & 4 != 0, menu: bits & 8 != 0)
        }
    }
}

public struct LoomSectionsSpec: Equatable {
    public let titles: [String]
    public let selected: Int
    public let label: String?
    public let ids: [String]?

    public init(titles: [String], selected: Int = 0, label: String? = nil, ids: [String]? = nil) {
        self.titles = titles
        self.selected = titles.isEmpty ? 0 : max(0, min(selected, titles.count - 1))
        self.label = label
        self.ids = ids.flatMap { $0.count == titles.count ? $0 : nil }
    }

    public static func parse(_ value: Value?) -> LoomSectionsSpec? {
        guard let value, var reader = loomPageAsk([.string("chrome"), .string("sections"), value]),
              reader.byte() == 1, let titles = reader.items({ $0.text() }),
              let selected = reader.integer(8), let hasLabel = reader.byte() else { return nil }
        let label = hasLabel == 1 ? reader.text() : nil
        let ids = reader.byte() == 1 ? reader.items({ $0.text() }) : nil
        return LoomSectionsSpec(titles: titles, selected: Int(selected), label: label, ids: ids)
    }

    public static func reselect(previous: [String], selected: Int, in ids: [String]) -> Int {
        guard var reader = loomPageAsk([.string("chrome"), .string("reselect"), .list(previous.map(Value.string)), .int(selected), .list(ids.map(Value.string))]),
              let result = reader.integer(8) else { return 0 }
        return Int(result)
    }

    public static func selecting(_ index: Int, in value: Value?) -> Value {
        guard case var .record(record)? = value else { return .record(["selected": .int(index)]) }
        record["selected"] = .int(index)
        return .record(record)
    }
}
