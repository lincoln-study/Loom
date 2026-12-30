import AppKit
import LoomCore
@testable import LoomUI
import XCTest

final class KitEditsRecorderTests: XCTestCase {
    private final class Editor: LoomTextEditor {
        let size: CGSize

        static let font = NSFont.systemFont(ofSize: 13)

        init(_ layout: TextEditorLayout, size: CGSize) {
            self.size = size
            super.init(layout, history: TextEditorUndoStack(), attributes: [.font: Self.font], substitutions: .init(quote: false, dash: false, correction: false, replacement: false))
            caretBlinkInterval = 0
            scrollsWithinBounds = true
            textInset = CGSize(width: 4, height: 3)
            layout.width = size.width - 8
            self.layout()
        }

        override var viewport: CGSize? { size }
        override func writeCopy(_ text: NSAttributedString) -> Bool { true }
    }

    private final class StorageEdits: NSObject, NSTextStorageDelegate {
        weak var editor: LoomTextEditor?
        var changes: [String] = []

        func textStorage(_ storage: NSTextStorage, didProcessEditing mask: NSTextStorageEditActions, range: NSRange, changeInLength delta: Int) {
            if mask.contains(.editedCharacters) {
                changes.append(KitJSON.list([String(range.location), String(range.length - delta), KitJSON.text((storage.string as NSString).substring(with: range))]))
            }
            editor?.processEdit(range: range, delta: delta, characters: mask.contains(.editedCharacters), attributes: mask.contains(.editedAttributes))
        }
    }

    private enum Step {
        case type(String)
        case command(String)
        case press(CGPoint, clicks: Int, dragged: CGPoint?)
        case mark(String)
        case select(Int, Int)
        case attachment

        var isPress: Bool {
            guard case .press = self else { return false }
            return true
        }

        var movesByCaret: Bool {
            guard case let .command(name) = self else { return false }
            return ["moveUp", "moveDown", "moveLeft", "moveRight"].contains { name.hasPrefix($0) }
        }

        var written: String {
            switch self {
            case let .type(text): return KitJSON.list(["\"type\"", KitJSON.text(text)])
            case let .command(name): return KitJSON.list(["\"command\"", KitJSON.text(name)])
            case let .press(point, clicks, dragged):
                var drag = "null"
                if let dragged { drag = KitJSON.numbers([dragged.x, dragged.y]) }
                return KitJSON.list(["\"press\"", KitJSON.numbers([point.x, point.y]), String(clicks), drag])
            case let .mark(text): return KitJSON.list(["\"mark\"", KitJSON.text(text)])
            case let .select(location, length): return KitJSON.list(["\"select\"", String(location), String(length)])
            case .attachment: return KitJSON.list(["\"attachment\""])
            }
        }
    }

    private static let latin = ["the ", "quick", " ", "one, two ", "well-known ", "\n", "Съешь ", "ещё", "👍🏽", "👨‍👩‍👧 ", "e\u{301}", "天气很好，", "我们"]
    private static let bidi = ["مرحبا ", "لا", "العربية ", " שלום", "עולם", "(123) ", "123", " abc", "\n"]
    private static let commands = ["moveLeft:", "moveRight:", "moveUp:", "moveDown:", "moveToBeginningOfLine:", "moveToEndOfLine:", "moveToLeftEndOfLine:",
                                   "moveToRightEndOfLine:", "moveParagraphForward:", "moveToEndOfDocument:", "moveLeftAndModifySelection:", "moveRightAndModifySelection:", "moveUpAndModifySelection:",
                                   "moveDownAndModifySelection:", "deleteBackward:", "deleteForward:", "deleteToEndOfLine:", "insertNewline:",
                                   "undo:", "undo:", "redo:", "cut:"]

    private func step(_ random: inout Seeded, _ words: [String], length: Int) -> Step {
        func point() -> CGPoint { CGPoint(x: CGFloat.random(in: -5..<240, using: &random), y: CGFloat.random(in: -5..<170, using: &random)) }
        switch Int.random(in: 0..<100, using: &random) {
        case ..<35: return .type(words.randomElement(using: &random) ?? "")
        case ..<75: return .command(Self.commands.randomElement(using: &random) ?? "")
        case ..<85: return .press(point(), clicks: Bool.random(using: &random) ? 1 : 3, dragged: Bool.random(using: &random) ? point() : nil)
        case ..<92: return .mark(["ni", "に", words.first == Self.bidi.first ? "مر" : "n", ""].randomElement(using: &random) ?? "")
        case ..<98: return .select(Int.random(in: 0...length, using: &random), Int.random(in: 0..<12, using: &random))
        default: return words.first == Self.bidi.first ? .command("insertNewline:") : .attachment
        }
    }

    private func state(_ editor: Editor) -> String {
        KitJSON.list([String(editor.anchor), String(editor.head), KitJSON.flag(editor.isUpstream(at: editor.head)), KitJSON.flag(editor.caretIsUpstream), KitJSON.number(editor.scrollOffset)])
    }

    private func apply(_ step: Step, to editor: Editor, _ attachment: LoomTextInlineAttachment) -> [String] {
        var presses: [String] = []
        switch step {
        case let .type(text): editor.insert(text, replacing: NSRange(location: NSNotFound, length: 0))
        case let .command(name): _ = editor.performAction(name, sender: nil)
        case let .press(point, clicks, dragged):
            func press(_ kind: NSEvent.EventType, _ point: CGPoint) {
                guard let event = NSEvent.mouseEvent(with: kind, location: point, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, eventNumber: 0, clickCount: clicks, pressure: 1) else { return }
                let index = editor.index(at: point), paragraph = editor.paragraphRange(at: index)
                let inside = CGPoint(x: point.x - editor.textInset.width, y: point.y - editor.textOriginY)
                var phase = "2"
                if kind == .leftMouseDown { phase = "0" }
                if kind == .leftMouseDragged { phase = "1" }
                var items: [String] = [phase, KitJSON.numbers([inside.x, inside.y]), String(index), KitJSON.flag(editor.hitIsUpstream(point, index))]
                items.append(String(editor.characterIndex(at: point)))
                items.append(KitJSON.range(paragraph))
                items.append(KitJSON.flag(editor.pointInSelection(point)))
                _ = editor.press(event, at: point)
                let after = editor.index(at: point)
                items.append(state(editor))
                items.append(String(after))
                items.append(KitJSON.range(editor.paragraphRange(at: after)))
                items.append(KitJSON.flag(editor.pendingDrag != nil))
                presses.append(KitJSON.list(items))
            }
            press(.leftMouseDown, point)
            if let dragged { press(.leftMouseDragged, dragged) }
            press(.leftMouseUp, dragged ?? point)
        case let .mark(text): editor.mark(text, selecting: NSRange(location: text.utf16.count, length: 0), replacing: NSRange(location: NSNotFound, length: 0))
        case let .select(location, length):
            let text = editor.string as NSString, start = location < text.length ? text.rangeOfComposedCharacterSequence(at: location).location : text.length
            editor.select(text.rangeOfComposedCharacterSequences(for: NSRange(location: start, length: min(length, text.length - start))))
        case .attachment: editor.insertAttachment(attachment)
        }
        return presses
    }

    private func turns(_ text: String) -> Bool { text.unicodeScalars.contains(where: LoomTextDirection.belongsToRightToLeftScript) }

    private func isWrapped(_ editor: Editor) -> Bool {
        let text = editor.string as NSString
        return editor.lines.line(at: 0).range != text.paragraphRange(for: NSRange(location: 0, length: 0)) || text.range(of: "\n").location != NSNotFound
    }

    private func breaksDiffer(in text: String) -> Bool { text.range(of: "\\s[),，]|\\(\\s", options: .regularExpression) != nil }

    private func alignments(_ text: NSAttributedString) -> String {
        var runs: [String] = []
        text.enumerateAttribute(.paragraphStyle, in: NSRange(location: 0, length: text.length), options: []) { value, range, _ in
            runs.append(KitJSON.list([String(NSMaxRange(range)), KitShaper.name((value as? NSParagraphStyle)?.alignment)]))
        }
        return KitJSON.list(runs)
    }

    private func caret(_ editor: Editor) -> String {
        KitJSON.rect(editor.caretRectInContainer(at: editor.head, upstream: editor.isUpstream(at: editor.head)))
    }

    private func record(_ name: String, _ words: [String], seed: UInt64, alignment: Bool, _ shaper: KitShaper) {
        for round in 0..<12 {
            var random = Seeded(state: (seed + UInt64(round)) &* 7919)
            let size = CGSize(width: [70, 120, 235][round % 3], height: 160), attachment = LoomTextInlineAttachment(identifier: "a", size: CGSize(width: 18, height: 18), baselineOffset: 4, text: "x")
            let kit = TextKitLayout(nil), edits = StorageEdits(), typeset = TextEditorTypesetterLayout()
            let native = Editor(kit, size: size), portable = Editor(typeset, size: size)
            edits.editor = native
            kit.storage.delegate = edits
            typeset.onEdit = { [weak portable] in portable?.processEdit(range: $0, delta: $1, characters: $2, attributes: $3) }
            for editor in [native, portable] { editor.alignsParagraphsByWritingDirection = alignment }
            for index in 0..<150 {
                let step = self.step(&random, words, length: native.length)
                if turns(native.string), step.isPress || step.movesByCaret && isWrapped(native) { continue }
                let before = state(native)
                edits.changes = []
                let presses = apply(step, to: native, attachment)
                _ = apply(step, to: portable, attachment)
                for editor in [native, portable] { editor.typingAttributes[.font] = Editor.font }
                let changes = edits.changes
                if breaksDiffer(in: native.string) {
                    var row = KitRow("stop")
                    row["set"] = KitJSON.text(name)
                    row["round"] = String(round)
                    row["step"] = String(index)
                    row["do"] = step.written
                    row["text"] = KitJSON.text(native.string)
                    shaper.add(row)
                    break
                }
                let style = native.typingAttributes[.paragraphStyle] as? NSParagraphStyle
                var goal = "null"
                if let point = native.verticalGoal { goal = KitJSON.numbers([point.x, point.y]) }
                var row = KitRow("edit")
                let lines = shaper.laid(&row, kit.manager, kit.container, length: native.length)
                row["set"] = KitJSON.text(name)
                row["round"] = String(round)
                row["step"] = String(index)
                row["width"] = KitJSON.number(kit.width)
                row["aligned"] = KitJSON.flag(alignment)
                row["do"] = step.written
                row["from"] = before
                row["to"] = state(native)
                row["goal"] = goal
                row["presses"] = KitJSON.list(presses)
                row["changes"] = KitJSON.list(changes)
                row["text"] = KitJSON.text(native.string)
                row["fonts"] = shaper.fonts(kit.storage)
                row["aligns"] = alignments(kit.storage)
                row["typing"] = KitShaper.name(style?.alignment)
                row["items"] = KitShaper.items(kit.storage)
                row["marked"] = KitJSON.range(native.markedRange)
                row["history"] = KitJSON.list([KitJSON.flag(native.history.canUndo), KitJSON.flag(native.history.canRedo)])
                row["caret"] = caret(native)
                row["shown"] = KitJSON.rect(native.caretRect(at: native.head))
                var other = KitRow("portable")
                other["same"] = KitJSON.flag(portable.string == native.string)
                other["to"] = state(portable)
                other["caret"] = caret(portable)
                other["shown"] = KitJSON.rect(portable.caretRect(at: portable.head))
                other["used"] = KitJSON.rect(typeset.used)
                other["extra"] = KitJSON.rect(typeset.lastEmptyLine)
                row["portable"] = other.written
                shaper.add(row)
                shaper.shape(kit.storage, lines: lines)
            }
        }
    }

    func testRecordEdits() throws {
        let shaper = KitShaper()
        record("latin", Self.latin, seed: 1, alignment: false, shaper)
        record("latin aligned", Self.latin, seed: 40, alignment: true, shaper)
        record("bidi", Self.bidi, seed: 80, alignment: true, shaper)
        record("both", Self.bidi + Self.latin, seed: 120, alignment: true, shaper)
        try shaper.write(to: KitJSON.folder.appendingPathComponent("edits.jsonl"))
    }
}
