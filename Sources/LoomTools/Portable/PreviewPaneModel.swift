import Foundation
import LoomCore

public struct LoomPreviewStateSlot: Equatable {
    public let name: String
    public let value: String
}

public struct LoomPreviewEvent: Equatable {
    public let time: Date
    public let name: String
    public let arguments: String
}

public struct LoomPreviewTreeRow: Equatable {
    public let index: Int
    public let depth: Int
    public let kind: String
    public let identifier: String
    public let frame: CGRect
    public let flags: String
}

public enum LoomEditorConsentState: Equatable {
    case allowed
    case blocked(title: String, detail: String)
}

struct LoomPreviewSymbol {
    let name: String
    let size: Double
    let color: String

    static func parse(_ key: String) -> LoomPreviewSymbol? {
        guard key.hasPrefix("symbol:") else { return nil }
        guard key.utf8.count <= 128 else { return nil }
        let parts = key.split(separator: ":")
        guard parts.count == 4 else { return nil }
        guard let size = Double(parts[2]), (1...128).contains(size) else { return nil }
        let color = parts[3] == "gray" ? "secondary" : String(parts[3])
        return LoomPreviewSymbol(name: String(parts[1]), size: size, color: color)
    }
}
