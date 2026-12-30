import AppKit
#if canImport(LoomUI)
@testable import LoomUI
#endif

struct KitChange {
    let isFirst: Bool
    let range: NSRange
    let text: NSAttributedString
    let width: CGFloat
    let padding: CGFloat
    let isRuled: Bool
}

final class KitLines {
    private final class Spacing: NSObject, NSLayoutManagerDelegate {
        func layoutManager(_ manager: NSLayoutManager, paragraphSpacingBeforeGlyphAt glyph: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
            manager.characterIndexForGlyph(at: glyph) % 3 == 0 ? 4 : 0
        }

        func layoutManager(_ manager: NSLayoutManager, paragraphSpacingAfterGlyphAt glyph: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
            manager.characterIndexForGlyph(at: glyph) % 3 == 1 ? 7 : 0
        }
    }

    private final class Reference {
        let storage = NSTextStorage()
        let manager = NSLayoutManager()
        let container: NSTextContainer
        private let spacing = Spacing()

        init(_ text: NSAttributedString, width: CGFloat, padding: CGFloat, ruled: Bool) {
            let size = CGSize(width: width, height: .greatestFiniteMagnitude)
            container = NSTextContainer(size: size)
            if ruled { container.exclusionPaths = [CGRect(x: 0, y: 0, width: 9, height: 100_000), CGRect(x: width - 15, y: 0, width: 15, height: 100_000)].map { NSBezierPath(rect: $0) } }
            manager.delegate = ruled ? spacing : nil
            container.lineFragmentPadding = padding
            manager.addTextContainer(container)
            storage.addLayoutManager(manager)
            storage.setAttributedString(text)
            manager.ensureLayout(for: container)
        }
    }

    static let latin = ["The", "quick", "brown", "fox,", "well-known", "a", "(note)", "3.14", "Съешь", "ещё", "этих", "мягких", "булок,", "👍🏽", "👨‍👩‍👧", "🇫🇷"]
    static let wide = ["今天天气很好，", "我们一起去", "公园散步吧。", "天气"]
    static let bidi = ["مرحبا", "سلام", "لا", "العربية", "שלום", "עולם", "(בדיקה)", "123", "abc"]

    private let shaper: KitShaper
    private let mine: ((KitChange) -> String)?

    init(_ shaper: KitShaper, mine: ((KitChange) -> String)? = nil) {
        self.shaper = shaper
        self.mine = mine
    }

    private func text(_ random: inout Seeded, _ words: [String], _ alignment: NSTextAlignment, indent: CGFloat) -> NSAttributedString {
        let result = NSMutableAttributedString(), style = NSMutableParagraphStyle()
        style.alignment = alignment
        style.headIndent = indent
        style.firstLineHeadIndent = indent * 1.5
        for _ in 0..<30 {
            let end = Int.random(in: 0..<9, using: &random) == 0 ? ["\n", "\n\n", "\r\n"].randomElement(using: &random) ?? "" : ["", " ", " ", "  "].randomElement(using: &random) ?? ""
            result.append(NSAttributedString(string: (words.randomElement(using: &random) ?? "") + end))
            if Int.random(in: 0..<9, using: &random) == 0 {
                result.append(NSAttributedString(attachment: LoomTextInlineAttachment(identifier: "a", size: CGSize(width: 20, height: 24.5), baselineOffset: 3.3, text: "x")))
            }
        }
        result.addAttributes([.font: NSFont.systemFont(ofSize: 13), .paragraphStyle: style], range: NSRange(location: 0, length: result.length))
        return result
    }

    private func compare(_ name: String, _ words: [String], seed: UInt64, indent: CGFloat = 0, ruled: Bool = false, alignments: [NSTextAlignment] = [.natural, .center, .right, .justified]) {
        for round in 0..<20 {
            var random = Seeded(state: (seed + UInt64(round)) &* 7919)
            let alignment = alignments[round % alignments.count]
            let width: CGFloat = [80, 150, 240, 333.5, 600].randomElement(using: &random) ?? 240, padding: CGFloat = round % 8 < 4 ? 0 : 5
            let laid = NSMutableAttributedString(attributedString: text(&random, words, alignment, indent: indent))
            var change = KitChange(isFirst: true, range: NSRange(location: 0, length: 0), text: NSAttributedString(attributedString: laid), width: width, padding: padding, isRuled: ruled)
            for step in 0..<3 {
                if step > 0 {
                    let whole = laid.string as NSString, start = Int.random(in: 0..<whole.length, using: &random)
                    let range = whole.rangeOfComposedCharacterSequences(for: NSRange(location: start, length: min(step * 4, whole.length - start)))
                    let part = laid.attributedSubstring(from: whole.rangeOfComposedCharacterSequences(for: NSRange(location: 0, length: 3)))
                    laid.replaceCharacters(in: range, with: part)
                    change = KitChange(isFirst: false, range: range, text: part, width: width, padding: padding, isRuled: ruled)
                }
                let kit = Reference(laid, width: width, padding: padding, ruled: ruled)
                var row = KitRow("lines")
                row["set"] = KitJSON.text(name)
                row["seed"] = String(seed)
                row["round"] = String(round)
                row["step"] = String(step)
                row["width"] = KitJSON.number(width)
                row["padding"] = KitJSON.number(padding)
                row["alignment"] = KitShaper.name(alignment)
                row["indent"] = KitJSON.number(indent)
                row["ruled"] = KitJSON.flag(ruled)
                row["change"] = KitJSON.list([KitJSON.range(change.range), KitJSON.text(change.text.string)])
                row["text"] = KitJSON.text(laid.string)
                write(&row, kit, mine?(change))
            }
        }
    }

    private func write(_ row: inout KitRow, _ kit: Reference, _ mine: String?) {
        let lines = shaper.laid(&row, kit.manager, kit.container, length: kit.storage.length)
        row["fonts"] = shaper.fonts(kit.storage)
        row["items"] = KitShaper.items(kit.storage)
        if let mine { row["mine"] = mine }
        shaper.add(row)
        shaper.shape(kit.storage, lines: lines)
    }

    func writeLines() {
        compare("latin", Self.latin, seed: 100)
        compare("tabs", Self.latin + ["\t", "a\t", "\tb"], seed: 500, indent: 8, alignments: [.natural])
        compare("wide", Self.wide, seed: 200)
        compare("bidi", Self.bidi, seed: 300)
        compare("ruled", Self.latin, seed: 400, ruled: true)
    }

    func writeNarrow() {
        for (string, width, padding) in [("one two three four five six", 4, 0), ("one two three four five six", 4, 5), ("a  b\nc d ", 4, 0), ("a  b\nc d ", 4, 5), ("one two three four five six", 1000, 5)] as [(String, CGFloat, CGFloat)] {
            let text = NSAttributedString(string: string, attributes: [.font: NSFont.systemFont(ofSize: 13)])
            let kit = Reference(text, width: width, padding: padding, ruled: false)
            let change = KitChange(isFirst: true, range: NSRange(location: 0, length: 0), text: text, width: width, padding: padding, isRuled: false)
            var row = KitRow("narrow")
            row["text"] = KitJSON.text(string)
            row["width"] = KitJSON.number(width)
            row["padding"] = KitJSON.number(padding)
            write(&row, kit, mine?(change))
        }
    }

    func writeWords() {
        let texts = ["𠮷野家", "我们周末去公园散步", "我們週末去公園散步", "她说「明天见」，然后走了。", "漢字を読む", "漢字를 읽다", "พรุ่งนี้เราไปทะเล", "ถ้า iPhone手机壳", "שלום 你好 עולם", "第3章\n今天.明天\n\ndon't今天", "ｶﾀｶﾅで書く", "ថ្ងៃនេះអាកាសធាតុល្អ", "ມື້ນີ້ອາກາດດີ"]
        for text in texts + [texts.joined(separator: "\n"), "我们周末去", "พรุ่งนี้เรา", "公园散步"] {
            let storage = NSTextStorage()
            storage.setAttributedString(NSAttributedString(string: text, attributes: [.font: NSFont.systemFont(ofSize: 13)]))
            var walks: [String] = []
            for forward in [true, false] {
                var at = forward ? 0 : storage.length, steps: [String] = []
                while forward ? at < storage.length : at > 0 {
                    let next = storage.nextWord(from: at, forward: forward), letter = forward ? next - 1 : next, word = storage.doubleClick(at: letter)
                    steps.append(KitJSON.integers([at, next, letter, word.location, word.length]))
                    guard forward ? next > at : next < at else { break }
                    at = next
                }
                walks.append(KitJSON.list(steps))
            }
            let every = (0..<storage.length).map { KitJSON.range(storage.doubleClick(at: $0)) }
            let ahead = (0..<storage.length).map { storage.nextWord(from: $0, forward: true) }
            let behind = (1...storage.length).map { storage.nextWord(from: $0, forward: false) }
            var row = KitRow("words")
            row["text"] = KitJSON.text(text)
            row["forward"] = walks[0]
            row["backward"] = walks[1]
            row["words"] = KitJSON.list(every)
            row["ahead"] = KitJSON.integers(ahead)
            row["behind"] = KitJSON.integers(behind)
            shaper.add(row)
        }
    }
}
