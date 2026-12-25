import Foundation

public enum LoomTextFilter {
    private static let lock = NSLock()
    private static var compiled: [[UInt8]: LoomRegex.Program?] = [:]
    private static let capacity = 32
    private static let marks: [Character: Character] = ["\u{66B}": ".", "\u{FF0E}": ".", "\u{60C}": ",", "\u{FF0C}": ","]

    public static func allows(_ pattern: String, _ replacement: String) -> Bool {
        guard !pattern.isEmpty, !replacement.isEmpty else { return true }
        guard let program = expression(pattern) else { return true }
        guard program.admits(inputBytes: replacement.utf8.count) else { return false }
        if LoomRegex.matches(replacement, program: program) { return true }
        guard let last = replacement.last, ["\n", "\r", "\r\n", "\u{85}", "\u{2028}", "\u{2029}"].contains(last) else { return false }
        return LoomRegex.matches(String(replacement.dropLast()), program: program)
    }

    public static func admitted(_ replacement: String, by pattern: String) -> String? {
        if allows(pattern, replacement) { return replacement }
        let latin = replacement.map { LoomCodeEntry.digits(in: String($0)).first.map(String.init) ?? String($0) }.joined()
        if allows(pattern, latin) { return latin }
        let marked = String(latin.map { marks[$0] ?? $0 })
        return allows(pattern, marked) ? marked : nil
    }

    private static func expression(_ pattern: String) -> LoomRegex.Program? {
        guard pattern.utf8.count <= LoomRegex.patternLimit else { return nil }
        let key = Array(pattern.utf8)
        lock.lock()
        defer { lock.unlock() }
        if let cached = compiled[key] { return cached }
        if compiled.count >= capacity { compiled.removeAll(keepingCapacity: true) }
        let program = LoomRegex.filter(pattern)
        compiled[key] = program
        return program
    }
}
