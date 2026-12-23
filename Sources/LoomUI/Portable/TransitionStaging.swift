import Foundation

struct LoomTransitionStaging: Equatable {
    private(set) var offset: CGPoint?
    private(set) var sinksBelowSiblings = false

    init(_ side: Substring) {
        guard let plus = side.firstIndex(of: "+") else { return }
        for part in side[side.index(after: plus)...].split(separator: "+") {
            if part == "below" {
                sinksBelowSiblings = true
            } else if let axis = part.first, axis == "x" || axis == "y", let value = Double(part.dropFirst()), value.isFinite {
                let distance = CGFloat(max(-100_000, min(100_000, value)))
                var shift = offset ?? .zero
                if axis == "x" { shift.x = distance } else { shift.y = distance }
                offset = shift
            }
        }
    }

    static func idPrefix(_ id: String) -> String {
        guard let cut = id.lastIndex(where: { $0 == "_" || $0 == "-" }) else { return id }
        return String(id[..<cut])
    }

    static func sunkIndex(from index: Int, siblings: [String?], prefix: String) -> Int? {
        siblings.prefix(index).firstIndex { id in
            guard let id else { return false }
            return prefix.isEmpty || id.hasPrefix(prefix)
        }
    }
}
