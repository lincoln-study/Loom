import AppKit
@testable import LoomUI
import XCTest

final class KitLinesRecorderTests: XCTestCase {
    private static let rules = LoomEditorLineRules(
        line: { rect, _ in CGRect(x: rect.minX + 9, y: rect.minY, width: rect.width - 24, height: rect.height) },
        before: { $0 % 3 == 0 ? 4 : 0 }, after: { $0 % 3 == 1 ? 7 : 0 }
    )

    private var laid = TextEditorTypesetterLayout()

    private func mine(_ change: KitChange) -> String {
        if change.isFirst {
            laid = TextEditorTypesetterLayout(width: change.width, padding: change.padding)
            laid.rules = change.isRuled ? Self.rules : nil
            laid.setText(change.text)
        } else {
            laid.replace(change.range, with: change.text)
            if change.isRuled { laid.invalidate() }
        }
        var lines: [String] = [], character = 0
        while character < laid.text.length {
            let line = laid.line(at: character)
            lines.append(KitJSON.list([KitJSON.range(line.range), KitJSON.rect(line.rect), KitJSON.rect(line.used)]))
            guard NSMaxRange(line.range) > character else { break }
            character = NSMaxRange(line.range)
        }
        let places = (0..<laid.text.length).map { laid.glyphOrigin(at: $0) }
        var row = KitRow("mine")
        row["text"] = KitJSON.text(laid.text.string)
        row["lines"] = KitJSON.list(lines)
        row["x"] = KitJSON.numbers(places.map { $0.x })
        row["y"] = KitJSON.numbers(places.map { $0.y })
        row["extra"] = KitJSON.rect(laid.lastEmptyLine)
        row["used"] = KitJSON.rect(laid.used)
        row["size"] = KitJSON.numbers([laid.containerSize.width, laid.containerSize.height])
        return row.written
    }

    func testRecordLines() throws {
        let shaper = KitShaper(), lines = KitLines(shaper) { [unowned self] in self.mine($0) }
        lines.writeLines()
        lines.writeNarrow()
        lines.writeWords()
        try shaper.write(to: KitJSON.folder.appendingPathComponent("lines-full.jsonl"))
    }
}
