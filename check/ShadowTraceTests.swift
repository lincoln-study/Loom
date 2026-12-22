import Foundation
import LoomCore
import XCTest

final class ShadowTraceTests: XCTestCase {
    struct Dice: RandomNumberGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state &+= 0x9E37_79B9_7F4A_7C15
            var z = state
            z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
            z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
            return z ^ (z >> 31)
        }
    }

    func testWriteTrace() throws {
        guard let path = ProcessInfo.processInfo.environment["TRACE_OUT"] else { throw XCTSkip("no path") }
        var dice = Dice(state: 1217)
        let pieces = ["", "a", "zh", "zhong", "\u{4e2d}", "\u{4e2d}\u{6587}", "\u{306b}", "x y", "\u{43c}\u{43e}\u{432}\u{430}", "\u{1f600}", "a\u{1f600}b"]
        var lines: [String] = []
        for _ in 0..<1_500 {
            let limit = [0, 1, 2, 3, 5, 8].randomElement(using: &dice)!
            let multiline = Bool.random(using: &dice)
            var start = ""
            while start.count < Int.random(in: 0...4, using: &dice) { start += ["a", "b", "\u{4e2d}", "\u{1f600}"].randomElement(using: &dice)! }
            if limit > 0 { start = String(start.prefix(limit)) }
            var editor = LoomFieldEditor(text: start, multiline: multiline, limit: limit, sessionID: 1)
            lines.append("N\t\(limit)\t\(multiline ? 1 : 0)\t\(start)")
            for _ in 0..<20 {
                let top = editor.utf16Count + 2
                let a = Int.random(in: 0...top, using: &dice), b = Int.random(in: 0...top, using: &dice)
                let piece = pieces.randomElement(using: &dice)!, cursor = [1, 1, 1, 0, -1, 2, 3].randomElement(using: &dice)!
                switch Int.random(in: 0..<12, using: &dice) {
                case 0...3:
                    editor.setComposingText(piece, newCursorPosition: cursor, session: 1)
                    lines.append("C\t\(cursor)\t\(piece)")
                case 4, 5:
                    editor.commitText(piece, newCursorPosition: cursor, session: 1)
                    lines.append("K\t\(cursor)\t\(piece)")
                case 6:
                    editor.finishComposingText(session: 1)
                    lines.append("F")
                case 7, 8:
                    editor.setComposingRegion(utf16Start: a, utf16End: b, session: 1)
                    lines.append("R\t\(a)\t\(b)")
                case 9:
                    editor.setSelection(utf16Start: a, utf16End: b, session: 1)
                    lines.append("S\t\(a)\t\(b)")
                case 10:
                    editor.replaceText(utf16Start: a, utf16End: b, text: piece, newCursorPosition: cursor, session: 1)
                    lines.append("P\t\(a)\t\(b)\t\(cursor)\t\(piece)")
                default:
                    guard multiline else { continue }
                    editor.finishComposingText(session: 1)
                    editor.commitText("\n", newCursorPosition: 1, session: 1)
                    lines.append("E")
                }
                let selection = editor.utf16Selection, marked = editor.utf16Marked
                let inside = editor.marked?.count ?? 0
                if limit > 0 { XCTAssertLessThanOrEqual(editor.text.count - inside, limit, lines.suffix(22).joined(separator: "\n")) }
                lines.append("=\t\(selection.start)\t\(selection.end)\t\(marked?.start ?? -1)\t\(marked?.end ?? -1)\t\(editor.text.replacingOccurrences(of: "\n", with: "\\n"))")
            }
        }
        try lines.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }
}
