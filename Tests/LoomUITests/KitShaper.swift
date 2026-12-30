import AppKit
import CoreText
#if canImport(LoomUI)
import LoomUI
#endif

enum KitJSON {
    static var folder: URL { URL(fileURLWithPath: ProcessInfo.processInfo.environment["KIT_OUT"] ?? NSTemporaryDirectory()) }

    static func number(_ value: CGFloat) -> String {
        guard value.isFinite, abs(value) < 1e9 else { return "null" }
        let scaled = (Double(value) * 100_000).rounded()
        guard scaled != 0 else { return "0" }
        var text = String(format: "%.5f", scaled / 100_000)
        while text.hasSuffix("0") { text.removeLast() }
        if text.hasSuffix(".") { text.removeLast() }
        return text
    }

    static func text(_ string: String) -> String {
        var result = "\""
        for unit in string.utf16 {
            if unit >= 0x20, unit < 0x7F, unit != 0x22, unit != 0x5C {
                result.append(Character(Unicode.Scalar(UInt8(unit))))
            } else {
                let hex = String(unit, radix: 16)
                result += "\\u" + String(repeating: "0", count: 4 - hex.count) + hex
            }
        }
        return result + "\""
    }

    static func list(_ items: [String]) -> String { "[" + items.joined(separator: ",") + "]" }
    static func numbers(_ values: [CGFloat]) -> String { list(values.map { number($0) }) }
    static func integers(_ values: [Int]) -> String { list(values.map { String($0) }) }
    static func flag(_ value: Bool) -> String { value ? "1" : "0" }
    static func rect(_ rect: CGRect) -> String { numbers([rect.origin.x, rect.origin.y, rect.size.width, rect.size.height]) }
    static func range(_ range: NSRange) -> String { integers([range.location, range.length]) }
}

struct KitRow {
    private var fields: [String] = []

    init(_ kind: String) { self["kind"] = KitJSON.text(kind) }

    subscript(_ name: String) -> String {
        get { "" }
        set { fields.append("\"" + name + "\":" + newValue) }
    }

    var written: String { "{" + fields.joined(separator: ",") + "}" }
}

struct KitLetter {
    var start: Int
    var x: CGFloat
    var advance: CGFloat
    var isRightToLeft: Bool
    var font: Int
}

final class KitShaper {
    private(set) var rows: [String] = []
    private var fontIndices: [String: Int] = [:]
    private var knownParagraphs = Set<String>()
    private var knownPieces = Set<String>()
    private var walkedPieces = Set<String>()
    private static var spacers: [(width: CGFloat, ascent: CGFloat, descent: CGFloat)] = []
    static let spacerKey = NSAttributedString.Key(kCTRunDelegateAttributeName as String)

    init() {
        var row = KitRow("system")
        row["os"] = KitJSON.text(ProcessInfo.processInfo.operatingSystemVersionString)
        add(row)
    }

    func add(_ row: KitRow) { rows.append(row.written) }

    func write(to file: URL) throws {
        try (rows.joined(separator: "\n") + "\n").write(to: file, atomically: true, encoding: .utf8)
    }

    func font(_ font: NSFont) -> Int {
        let key = font.fontName + " " + KitJSON.number(font.pointSize)
        if let index = fontIndices[key] { return index }
        let index = fontIndices.count
        fontIndices[key] = index
        let manager = NSLayoutManager(), shaped = font as CTFont
        var row = KitRow("font")
        row["id"] = String(index)
        row["name"] = KitJSON.text(font.fontName)
        row["family"] = KitJSON.text(font.familyName ?? "")
        row["size"] = KitJSON.number(font.pointSize)
        row["ascender"] = KitJSON.number(font.ascender)
        row["descender"] = KitJSON.number(font.descender)
        row["leading"] = KitJSON.number(font.leading)
        row["height"] = KitJSON.number(manager.defaultLineHeight(for: font))
        row["baseline"] = KitJSON.number(manager.defaultBaselineOffset(for: font))
        row["underline"] = KitJSON.numbers([font.underlinePosition, font.underlineThickness])
        row["shaped"] = KitJSON.numbers([CTFontGetAscent(shaped), CTFontGetDescent(shaped), CTFontGetLeading(shaped)])
        row["color"] = KitJSON.flag(CTFontGetSymbolicTraits(shaped).contains(.traitColorGlyphs))
        add(row)
        return index
    }

    private static func spacer(_ attachment: LoomTextInlineAttachment) -> CTRunDelegate? {
        let drop = attachment.baselineOffset.rounded(.up)
        spacers.append((attachment.size.width.rounded(.down), attachment.size.height.rounded(.down) - drop, drop))
        var callbacks = CTRunDelegateCallbacks(
            version: kCTRunDelegateVersion1, dealloc: { _ in },
            getAscent: { KitShaper.spacers[Int(bitPattern: $0) - 1].ascent },
            getDescent: { KitShaper.spacers[Int(bitPattern: $0) - 1].descent },
            getWidth: { KitShaper.spacers[Int(bitPattern: $0) - 1].width }
        )
        return CTRunDelegateCreate(&callbacks, .init(bitPattern: spacers.count))
    }

    private static func content(_ text: NSAttributedString, font: NSFont? = nil) -> NSAttributedString {
        let content = NSMutableAttributedString(string: text.string)
        text.enumerateAttributes(in: NSRange(location: 0, length: text.length), options: []) { fields, range, _ in
            var kept: [NSAttributedString.Key: Any] = [:]
            if let used = font ?? (fields[.font] as? NSFont) { kept[.font] = used }
            if let source = fields[.paragraphStyle] as? NSParagraphStyle {
                let style = NSMutableParagraphStyle()
                style.baseWritingDirection = source.baseWritingDirection
                style.tabStops = source.tabStops
                style.defaultTabInterval = source.defaultTabInterval
                kept[.paragraphStyle] = style
            }
            if let item = fields[.attachment] as? LoomTextInlineAttachment, let box = Self.spacer(item) { kept[Self.spacerKey] = box }
            content.setAttributes(kept, range: range)
        }
        return content
    }

    private func letters(of line: CTLine, in text: NSString) -> [KitLetter] {
        var found: [KitLetter] = []
        for run in CTLineGetGlyphRuns(line) as! [CTRun] {
            let count = CTRunGetGlyphCount(run), all = CFRange(location: 0, length: 0)
            guard count > 0 else { continue }
            var indices = [CFIndex](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            var advances = [CGSize](repeating: .zero, count: count)
            CTRunGetStringIndices(run, all, &indices)
            CTRunGetPositions(run, all, &positions)
            CTRunGetAdvances(run, all, &advances)
            let isRightToLeft = CTRunGetStatus(run).contains(.rightToLeft)
            let attributes = CTRunGetAttributes(run) as NSDictionary
            var used = -1
            if let value = attributes[kCTFontAttributeName], CFGetTypeID(value as CFTypeRef) == CTFontGetTypeID() { used = font((value as! CTFont) as NSFont) }
            var place = 0
            while place < count {
                let index = indices[place]
                let character = index >= 0 && index < text.length ? text.rangeOfComposedCharacterSequence(at: index) : NSRange(location: index, length: 1)
                var left = positions[place].x, right = positions[place].x + advances[place].width
                place += 1
                while place < count, NSLocationInRange(indices[place], character) {
                    left = min(left, positions[place].x)
                    right = max(right, positions[place].x + advances[place].width)
                    place += 1
                }
                found.append(KitLetter(start: character.location, x: left, advance: right - left, isRightToLeft: isRightToLeft, font: used))
            }
        }
        return found
    }

    private func written(_ letters: [KitLetter]) -> String {
        KitJSON.list(letters.map { "[\($0.start),\(KitJSON.number($0.x)),\(KitJSON.number($0.advance)),\(KitJSON.flag($0.isRightToLeft)),\($0.font)]" })
    }

    private static func ends(of text: NSString) -> [Int] {
        var ends: [Int] = [], place = 0
        while place < text.length {
            place = NSMaxRange(text.rangeOfComposedCharacterSequence(at: place))
            ends.append(place)
        }
        return ends
    }

    private static func suggestions(_ text: NSAttributedString, from first: Int) -> [Int] {
        let typesetter = CTTypesetterCreateWithAttributedString(text)
        return ends(of: text.string as NSString).filter { $0 > first }.map { end in
            let width = CTLineGetTypographicBounds(CTTypesetterCreateLine(typesetter, CFRange(location: 0, length: end)), nil, nil, nil)
            return CTTypesetterSuggestLineBreak(typesetter, 0, width + 0.01) - first
        }
    }

    private static func tokens(_ text: String) -> [Int] {
        let string = text as CFString
        guard let tokenizer = CFStringTokenizerCreate(nil, string, CFRange(location: 0, length: CFStringGetLength(string)), CFOptionFlags(kCFStringTokenizerUnitLineBreak), nil) else { return [] }
        var ends: [Int] = []
        while CFStringTokenizerAdvanceToNextToken(tokenizer).rawValue != 0 {
            let range = CFStringTokenizerGetCurrentTokenRange(tokenizer)
            ends.append(range.location + range.length)
        }
        return ends
    }

    private func fontRuns(_ text: NSAttributedString) -> [(range: NSRange, font: NSFont)] {
        var runs: [(range: NSRange, font: NSFont)] = []
        text.enumerateAttribute(.font, in: NSRange(location: 0, length: text.length), options: []) { value, range, _ in
            runs.append((range, value as? NSFont ?? NSFont(name: "Helvetica", size: 12) ?? .systemFont(ofSize: 12)))
        }
        return runs
    }

    func fonts(_ text: NSAttributedString) -> String {
        KitJSON.list(fontRuns(text).map { "[\(NSMaxRange($0.range)),\(font($0.font))]" })
    }

    static func name(_ alignment: NSTextAlignment?) -> String {
        guard let alignment else { return "\"none\"" }
        switch alignment {
        case .left: return "\"left\""
        case .right: return "\"right\""
        case .center: return "\"center\""
        case .justified: return "\"justified\""
        case .natural: return "\"natural\""
        @unknown default: return "\"other\""
        }
    }

    static func items(_ text: NSAttributedString) -> String {
        var items: [String] = []
        text.enumerateAttribute(.attachment, in: NSRange(location: 0, length: text.length), options: []) { value, range, _ in
            guard let item = value as? LoomTextInlineAttachment else { return }
            for index in range.location..<NSMaxRange(range) { items.append(KitJSON.numbers([CGFloat(index), item.size.width, item.size.height, item.baselineOffset])) }
        }
        return KitJSON.list(items)
    }

    func shape(_ text: NSAttributedString, lines: [NSRange] = []) {
        let string = text.string as NSString
        var start = 0
        while start < string.length {
            var next = 0, contents = 0
            string.getParagraphStart(nil, end: &next, contentsEnd: &contents, for: NSRange(location: start, length: 0))
            if contents > start { paragraph(text.attributedSubstring(from: NSRange(location: start, length: contents - start))) }
            start = next
        }
        for line in lines where line.length > 0 { pieces(of: text.attributedSubstring(from: line), walks: false) }
    }

    private func paragraph(_ text: NSAttributedString) {
        let runs = fonts(text), items = Self.items(text)
        guard knownParagraphs.insert(text.string + "\u{0}" + runs + items).inserted else { return }
        let content = Self.content(text), string = text.string as NSString
        let plain = Self.content(text, font: .systemFont(ofSize: 13))
        let prefix = NSMutableAttributedString(string: "a ", attributes: [.font: NSFont.systemFont(ofSize: 13)])
        prefix.append(content)
        var row = KitRow("paragraph")
        row["text"] = KitJSON.text(text.string)
        row["fonts"] = runs
        row["items"] = items
        row["letters"] = written(letters(of: CTLineCreateWithAttributedString(content), in: string))
        row["plain"] = written(letters(of: CTLineCreateWithAttributedString(plain), in: string))
        row["breaks"] = KitJSON.integers(Self.suggestions(content, from: 0))
        row["after"] = KitJSON.integers(Self.suggestions(prefix, from: 2))
        row["tokens"] = KitJSON.integers(Self.tokens(text.string))
        add(row)
        pieces(of: text, walks: true)
    }

    private func pieces(of text: NSAttributedString, walks: Bool) {
        let string = text.string as NSString
        for run in fontRuns(text) {
            var start = run.range.location
            let end = NSMaxRange(run.range)
            while start < end {
                let item = string.range(of: "\u{FFFC}", options: .literal, range: NSRange(location: start, length: end - start))
                let stop = item.length > 0 ? item.location : end
                if stop > start { piece(string.substring(with: NSRange(location: start, length: stop - start)), run.font, walks: walks) }
                start = item.length > 0 ? NSMaxRange(item) : end
            }
        }
    }

    private func piece(_ text: String, _ used: NSFont, walks: Bool) {
        let index = font(used), key = "\(index) " + text
        record(text, used, index)
        guard walks, walkedPieces.insert(key).inserted else { return }
        let string = text as NSString, ends = [0] + Self.ends(of: string)
        for place in 0..<(ends.count - 1) {
            for before in 0...2 {
                for after in 0...2 {
                    let first = ends[max(0, place - before)], last = ends[min(ends.count - 1, place + 1 + after)]
                    record(string.substring(with: NSRange(location: first, length: last - first)), used, index)
                }
            }
        }
    }

    private func record(_ text: String, _ used: NSFont, _ index: Int) {
        guard knownPieces.insert("\(index) " + text).inserted else { return }
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: used]))
        var row = KitRow("piece")
        row["font"] = String(index)
        row["text"] = KitJSON.text(text)
        row["letters"] = written(letters(of: line, in: text as NSString))
        add(row)
    }

    func laid(_ row: inout KitRow, _ manager: NSLayoutManager, _ container: NSTextContainer, length: Int) -> [NSRange] {
        manager.ensureLayout(for: container)
        var lines: [String] = [], ranges: [NSRange] = [], places: [String] = [], heights: [String] = [], rights: [String] = []
        var character = 0
        while character < length {
            var glyphs = NSRange(location: 0, length: 0)
            let glyph = manager.glyphIndexForCharacter(at: character)
            let rect = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &glyphs)
            let range = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
            let used = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
            ranges.append(range)
            lines.append(KitJSON.list([KitJSON.range(range), KitJSON.rect(rect), KitJSON.rect(used)]))
            guard NSMaxRange(range) > character else { break }
            character = NSMaxRange(range)
        }
        for index in 0..<length {
            let glyph = manager.glyphIndexForCharacter(at: index), place = manager.location(forGlyphAt: glyph)
            places.append(KitJSON.number(place.x))
            heights.append(KitJSON.number(place.y))
            rights.append(KitJSON.number(manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).maxX))
        }
        row["lines"] = KitJSON.list(lines)
        row["x"] = KitJSON.list(places)
        row["y"] = KitJSON.list(heights)
        row["right"] = KitJSON.list(rights)
        row["extra"] = KitJSON.rect(manager.extraLineFragmentRect)
        row["extraUsed"] = KitJSON.rect(manager.extraLineFragmentUsedRect)
        row["used"] = KitJSON.rect(manager.usedRect(for: container))
        return ranges
    }
}
