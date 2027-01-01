import CLoomBridge
import Foundation
import LoomBridge
import LoomCore
import LoomGeometry

public struct LoomEditorLineRules {
    public typealias Room = (x: CGFloat, width: CGFloat, before: CGFloat, after: CGFloat)

    let block: NSAttributedString.Key
    let rooms: [Room]

    public init(block: NSAttributedString.Key, plain: Room, first: Room, following: Room) {
        self.block = block
        rooms = [plain, first, following]
    }
}

struct TextEditorSegment {
    let row: NSRange
    let line: CGRect
    let used: CGRect
    let baseline: CGFloat
    let range: NSRange
    let bounds: CGRect
    let turned: [NSRange]

    var box: CGRect { CGRect(x: bounds.minX, y: line.minY, width: bounds.width, height: line.height) }

    init?(_ reader: inout LoomRustReader) {
        guard let row = reader.range(), let line = reader.rect(), let used = reader.rect(), let baseline = reader.double(), let range = reader.range(),
              let x = reader.double(), let width = reader.double(), let turned = reader.items(minimum: 8, { $0.range() }) else { return nil }
        (self.row, self.line, self.used, self.baseline, self.range, self.turned) = (row, line, used, CGFloat(baseline), range, turned)
        bounds = CGRect(x: CGFloat(x), y: used.minY, width: CGFloat(width), height: used.height)
    }
}

struct TextEditorPlaces {
    var caret = CGRect.zero
    var isSoftStart = false
    var stem = CGRect.zero
    var segments: [TextEditorSegment] = []
    var bands: [CGRect] = []
    var picture: LoomRustReader?
}

enum TextEditorUnderline {
    case marked
    case clause
}

struct TextEditorGiven {
    struct Line {
        struct Cell {
            var range: NSRange
            var minX: CGFloat
            var maxX: CGFloat
            var isRightToLeft: Bool
        }

        var range: NSRange
        var rect: CGRect
        var used: CGRect
        var baseline: CGFloat
        var cells: [Cell]
        var carets: [(index: Int, x: CGFloat)] = []
        var turned: [NSRange] = []
    }

    var used: CGRect
    var extra: CGRect
    var lines: [Line]
    var heights: CGPoint
}

public typealias LoomEditorEmptyTexts = (paragraph: Int, code: Int, quote: Int, author: Int, caption: Int)
public typealias LoomEditorAttribute = (number: Int, indivisible: Bool, code: Bool, link: Int, next: Int, withoutLink: Int, fields: [NSAttributedString.Key: Any])

public protocol LoomEditorAttributes: AnyObject {
    var values: [Int: LoomEditorAttribute] { get }
    func number(_ fields: [NSAttributedString.Key: Any], adding: inout [LoomEditorAttribute]) -> Int
    func release(_ numbers: [Int])
    func reset(_ empty: inout LoomEditorEmptyTexts?, adding: inout [LoomEditorAttribute])
}

typealias TextEditorLines = LoomEditorText

public class LoomEditorText: TextEditorHistory {
    func record(_ range: NSRange, replacing removed: NSRange, in source: NSAttributedString, selection: NSRange) {}

    func removeActions(of editor: LoomTextEditor) {
        if live { _ = send(.clearHistory(0)) }
    }

    static let unlimited: CGFloat = 10_000_000
    static let lineBreaks = CharacterSet(charactersIn: "\n\u{B}\u{C}\r\u{85}\u{2028}\u{2029}")

    private var formatted = false
    private var attributes: LoomEditorAttributes?
    weak var editor: LoomTextEditor?
    var live: Bool { editor != nil }
    private var undoAvailable = false
    private var redoAvailable = false
    private(set) var groupingLevel = 0
    private var nextAction: UInt64 = 0
    private var actions: [UInt64: () -> Void] = [:]
    private(set) var isApplying = false

    private struct Place: Hashable {
        var range: NSRange
        var upstream: Bool
    }

    let storage: NSMutableAttributedString
    var onEdit: ((_ range: NSRange, _ delta: Int, _ characters: Bool, _ attributes: Bool) -> Void)?
    var system = LoomSystem.current
    var hasFlags = false
    private var hasMarks = false
    private var markBytes = TextEditorPacket(), markCount = 0
    private(set) var handle: LoomBridgeObject?
    var session: UInt64 {
        if live, handle == nil { settle() }
        if handle == nil { handle = try? LoomBridgeObject(loom_editor_open(0, [0], 0)) }
        return handle?.id ?? 0
    }
    private var edit: (start: Int, old: Int, new: Int)?
    private var isStale = true
    private var changesItself = false
    private var typing = (font: LoomFont.systemFont(ofSize: LoomFont.systemFontSize), plain: LoomFont.systemFont(ofSize: LoomFont.systemFontSize), paragraph: TextEditorParagraphStyle(), caret: CGFloat(1))
    private typealias Metrics = (used: CGRect, ending: CGRect, height: CGFloat, items: [(at: Int, line: CGRect, glyph: CGPoint)], underlines: [(range: NSRange, value: TextEditorUnderline)])
    private var laid: Metrics = (.null, .zero, 0, [], [])
    private var places: [Place: TextEditorPlaces] = [:]

    init(storage: NSMutableAttributedString, width: CGFloat = 0, padding: CGFloat = 0, attributes: LoomEditorAttributes? = nil) {
        (self.storage, self.width, self.padding) = (storage, width, padding)
        self.attributes = attributes
        if storage.length > 0 { edit = (0, 0, storage.length) }
        (storage as? TextEditorStorage)?.onChange = { [weak self] in self?.follow($0, length: $1, characters: $2) }
    }

    public convenience init(width: CGFloat, padding: CGFloat = 5, attributes: LoomEditorAttributes? = nil) {
        self.init(width: width, padding: padding, formatted: true, attributes: attributes)
    }

    convenience init(width: CGFloat = 0, padding: CGFloat = 0, formatted: Bool, attributes: LoomEditorAttributes? = nil) {
        let storage = TextEditorStorage()
        self.init(storage: storage, width: width, padding: padding, attributes: attributes)
        self.formatted = formatted
    }

    public var width: CGFloat {
        didSet {
            width = min(width, Self.unlimited)
            if width != oldValue { isStale = true }
        }
    }
    public var padding: CGFloat { didSet { if padding != oldValue { isStale = true } } }
    public var isOneLine = false { didSet { invalidate() } }
    public var rules: LoomEditorLineRules? { didSet { isStale = true } }

    public func invalidate() {
        isStale = true
        editor?.refresh()
    }

    func type(_ typed: [NSAttributedString.Key: Any], defaults: [NSAttributedString.Key: Any], caret: CGFloat) {
        let system = LoomFont.systemFont(ofSize: LoomFont.systemFontSize), paragraph = TextEditorParagraphStyle(typed[.paragraphStyle])
        let font = LoomFont.attribute(typed[.font]) ?? system, plain = LoomFont.attribute(defaults[.font]) ?? system
        guard font != typing.font || plain != typing.plain || paragraph != typing.paragraph || caret != typing.caret else { return }
        typing = (font, plain, paragraph, caret)
        isStale = true
    }

    var typingFonts: (typed: LoomFont, plain: LoomFont) { (typing.font, typing.plain) }

    func given() -> TextEditorGiven? { nil }

    func noteEdit(_ range: NSRange, length: Int) {
        isStale = true
        guard let known = edit else { return edit = (range.location, range.length, length) }
        let start = min(known.start, range.location), end = max(known.start + known.new, NSMaxRange(range))
        edit = (start, known.old + known.start - start + end - known.start - known.new, end + length - range.length - start)
    }

    private func follow(_ range: NSRange, length: Int, characters: Bool) {
        guard !changesItself else { return }
        if characters { return edited(range, length: length) }
        noteEdit(range, length: range.length)
        onEdit?(range, 0, false, true)
    }

    private func edited(_ range: NSRange, length: Int) {
        noteEdit(range, length: length)
        if hasMarks || markCount > 0 { mark(4) { $0.range(range); $0.count(length) } }
        onEdit?(NSRange(location: range.location, length: length), length - range.length, true, true)
    }

    private func store(_ range: NSRange, with text: NSAttributedString) {
        changesItself = true
        storage.replaceExactly(in: range, with: text.storable)
        changesItself = false
    }

    func replace(_ range: NSRange, with text: NSAttributedString) {
        store(range, with: text)
        edited(range, length: text.length)
    }

    func setText(_ text: NSAttributedString) { replace(NSRange(location: 0, length: storage.length), with: text) }

    public var text: NSMutableAttributedString { storage }
    var characters: NSString { storage.mutableString }
    var whole: NSRange { NSRange(location: 0, length: storage.length) }

    var endsWithBreak: Bool {
        let length = storage.length
        return length > 0 && Unicode.Scalar(characters.character(at: length - 1)).map(Self.lineBreaks.contains) == true
    }

    private func ask(_ call: (UInt64) -> LoomBridgeAnswer) -> LoomRustReader? {
        guard let handle, let bytes = try? handle.use(call).bytes() else { return nil }
        return LoomRustReader(bytes)
    }

    func settle() {
        if isStale { _ = send(nil) }
    }

    func placement(_ step: TextEditorStep) -> NSRange? {
        settle()
        let packet = packet((0, 0, 0), marks: (TextEditorPacket(), 0), reset: false, step: step)
        guard var reply = ask({ loom_editor_lay($0, packet.bytes, packet.bytes.count) }),
              let range = reply.range(), reply.isAtEnd else { return nil }
        return range
    }

    func send(_ step: TextEditorStep?) -> TextEditorAnswer? {
        guard step == nil || live else { return nil }
        if step != nil, edit != nil || handle == nil { settle() }
        isStale = false
        places = [:]
        let shared = !isKnownUniquelyReferenced(&handle)
        let reset = handle == nil || (!live && shared)
        if reset || shared {
            guard let next = try? LoomBridgeObject(loom_editor_open(handle?.id ?? 0, [0], 0)) else { return nil }
            handle = next
            if reset { edit = (0, 0, storage.length) }
        }
        let known = edit, pending = (markBytes, markCount)
        var change = known ?? (0, 0, 0)
        (edit, markBytes, markCount) = (nil, TextEditorPacket(), 0)
        let length = storage.length, end = change.start + change.new
        if change.new > 0, end < length, storage.attribute(.font, at: end, effectiveRange: nil) == nil {
            var run = NSRange()
            _ = storage.attribute(.font, at: end, longestEffectiveRange: &run, in: NSRange(location: end, length: length - end))
            (change.old, change.new) = (change.old + run.length, change.new + run.length)
        }
        let packet = self.packet(change, marks: pending, reset: reset, step: step)
        guard var reader = ask({ loom_editor_lay($0, packet.bytes, packet.bytes.count) }) else {
            (edit, markBytes, markCount) = (known, pending.0, pending.1)
            isStale = true
            return nil
        }
        laid.used = (reader.some { $0.rect() } ?? nil) ?? .null
        laid.ending = reader.rect() ?? .zero
        laid.height = CGFloat(reader.double() ?? 0)
        laid.items = reader.items(minimum: 52) { reader in
            guard let at = reader.count(), let line = reader.rect(), let glyph = reader.point() else { return nil }
            return (at, line, glyph)
        } ?? []
        hasMarks = reader.flag() ?? false
        laid.underlines = reader.items(minimum: 9) { reader in
            guard let range = reader.range(), let clause = reader.flag() else { return nil }
            return (range, clause ? .clause : .marked)
        } ?? []
        guard let attributes, let free = reader.counts() else { return nil }
        defer { attributes.release(free) }
        guard step != nil, let answer = TextEditorAnswer(&reader, fields: { attributes.values[$0]?.fields }) else { return nil }
        (undoAvailable, redoAvailable) = (answer.canUndo, answer.canRedo)
        groupingLevel = answer.level
        if editor?.lines === self { editor?.openGroup = answer.group.map { ($0 ? .typing : .deleting, answer.head) } }
        if !actions.isEmpty {
            let held = Set(answer.held)
            actions = actions.filter { $0.key == answer.action || held.contains($0.key) }
        }
        if let change = answer.change {
            store(change.range, with: change.text)
        }
        return answer
    }

    private func packet(_ change: (start: Int, old: Int, new: Int), marks: (TextEditorPacket, Int), reset: Bool, step: TextEditorStep?) -> TextEditorPacket {
        let (replacement, carriesTyping) = step?.payload ?? (nil, false)
        let range = replacement.map { NSRange(location: 0, length: $0.length) } ?? NSRange(location: change.start, length: change.new)
        var fonts: [LoomFont] = [], styles: [(Int, [NSAttributedString.Key: Any], TextEditorParagraphStyle)] = []
        let attributes = reset || change.old > 0 || change.new > 0 || replacement != nil || carriesTyping ? self.attributes : nil
        var empty: LoomEditorEmptyTexts?, added: [LoomEditorAttribute] = [], runs: [(length: Int, style: Int)] = []
        if reset { attributes?.reset(&empty, adding: &added) }
        if live, let attributes, empty == nil, reset || replacement?.length == 0 && carriesTyping {
            let plain = attributes.number(editor?.defaultAttributes ?? [:], adding: &added)
            empty = (plain, plain, plain, plain, plain)
        }
        var next: Int?
        if let editor, let attributes, reset || carriesTyping && editor.typingChanged && !editor.composing {
            next = attributes.number(editor.typingAttributes, adding: &added)
        }
        func index(_ font: LoomFont) -> Int {
            if let known = fonts.lastIndex(of: font) { return known }
            fonts.append(font)
            return fonts.count - 1
        }
        func look(_ fields: [NSAttributedString.Key: Any], font: LoomFont, paragraph: TextEditorParagraphStyle? = nil) -> Int {
            styles.append((index(font), fields, paragraph ?? TextEditorParagraphStyle(fields[.paragraphStyle])))
            return styles.count - 1
        }
        var units = [UInt16](repeating: 0, count: step == nil ? range.length : 0)
        if range.length > 0 {
            if step == nil { characters.getCharacters(&units, range: range) }
            var last = range.location > 0 ? LoomFont.attribute(storage.attribute(.font, at: range.location - 1, effectiveRange: nil)) : nil
            (replacement ?? storage).enumerateAttributes(in: range, options: []) { fields, part, _ in
                let font = LoomFont.attribute(fields[.font]) ?? last ?? .systemFont(ofSize: 12)
                last = font
                var values = fields
                if attributes != nil, !live { values[.font] = font }
                let style = attributes?.number(values, adding: &added) ?? look(fields, font: font)
                runs.append((part.length, style))
            }
        }
        let unstyled = index(LoomFont.named("Helvetica", size: 12) ?? .systemFont(ofSize: 12)), plain = index(typing.plain)
        let typed = look([:], font: typing.font, paragraph: typing.paragraph)
        for entry in added { _ = look(entry.fields, font: LoomFont.attribute(entry.fields[.font]) ?? .systemFont(ofSize: 12)) }
        let given = step == nil ? given() : nil
        var packet = TextEditorPacket(), tail = TextEditorPacket()
        let (tag, replaced, text) = step?.write(&tail, editor: editor)
            ?? (attributes != nil ? 1 : formatted ? 5 : 0, NSRange(location: change.start, length: change.old), units)
        packet.byte(tag)
        packet.range(replaced)
        packet.units(text)
        packet.list(fonts) { $0.font($1) }
        packet.list(styles) { packet, style in
            let (font, fields, original) = style
            packet.count(font)
            packet.number(Self.number(fields[.kern]))
            packet.color(LoomTypesetter.color(fields[.foregroundColor]))
            packet.flag(Self.number(fields[.underlineStyle]) != 0)
            packet.flag(Self.number(fields[.strikethroughStyle]) != 0)
            var paragraph = original
            if let editor, paragraph.alignment == nil {
                if !editor.alignsParagraphsByWritingDirection {
                    paragraph.alignment = .left
                } else if editor.interfaceRightToLeft {
                    paragraph.alignment = .right
                }
            }
            packet.paragraph(paragraph)
            packet.some((fields[.attachment] as? TextEditorInlineItem)?.box(in: fields)) { $0.numbers($1.size.width, $1.size.height, $1.baselineOffset) }
        }
        packet.list(runs) { packet, run in
            packet.count(run.length)
            packet.count(run.style)
        }
        packet.numbers(min(width, Self.unlimited), padding)
        packet.flag(isOneLine)
        packet.count(unstyled)
        packet.some(rules) { packet, rules in
            for room in rules.rooms { packet.numbers(room.x, room.width, room.before, room.after) }
            var blocks: [NSRange] = []
            storage.enumerateAttribute(rules.block, in: whole, options: []) { value, range, _ in
                if value != nil { blocks.append(range) }
            }
            packet.list(blocks) { $0.range($1) }
        }
        packet.count(typed)
        packet.count(plain)
        packet.number(typing.caret)
        packet.some(given?.heights) { $0.point($1) }
        packet.some(given) { packet, given in
            packet.rect(given.used)
            packet.rect(given.extra)
            packet.list(given.lines) { packet, line in
                packet.range(line.range)
                packet.rect(line.rect)
                packet.rect(line.used)
                packet.number(line.baseline)
                packet.list(line.cells) { packet, cell in
                    packet.range(cell.range)
                    packet.numbers(cell.minX, cell.maxX)
                    packet.flag(cell.isRightToLeft)
                }
                packet.list(line.carets) { packet, caret in
                    packet.count(caret.index)
                    packet.number(caret.x)
                }
                packet.list(line.turned) { $0.range($1) }
            }
        }
        packet.count(marks.1)
        packet.append(marks.0)
        if attributes != nil {
            packet.some(empty) { packet, kinds in
                for number in [kinds.paragraph, kinds.code, kinds.quote, kinds.author, kinds.caption] { packet.count(number) }
            }
            packet.list(added.indices) { packet, offset in
                let entry = added[offset]
                packet.count(entry.number)
                packet.flag(entry.indivisible)
                packet.flag(entry.code)
                packet.count(entry.link)
                packet.count(entry.next)
                packet.count(entry.withoutLink)
                packet.count(typed + 1 + offset)
                packet.byte(live && LoomFont.attribute(entry.fields[.font]) == nil ? 0 : 15)
            }
            packet.some(next) { $0.count($1) }
        }
        packet.append(tail)
        return packet
    }

    static func number(_ value: Any?) -> CGFloat {
        if let number = value as? CGFloat { return number }
        return CGFloat((value as? NSNumber)?.doubleValue ?? 0)
    }

    private var metrics: Metrics {
        settle()
        return laid
    }

    var used: CGRect { metrics.used }
    var lastEmptyLine: CGRect { metrics.ending }
    var typedHeight: CGFloat { metrics.height }
    var underlines: [(range: NSRange, value: TextEditorUnderline)] { metrics.underlines }

    var containerSize: CGSize { CGSize(width: width > 0 ? min(used.width, width) : used.width, height: used.height) }

    func places(_ range: NSRange, upstream: Bool = false) -> TextEditorPlaces {
        settle()
        let key = Place(range: range, upstream: upstream)
        if let known = places[key] { return known }
        let found = frames(range, upstream: upstream)
        if places.count >= 32 { places = [:] }
        places[key] = found
        return found
    }

    func frames(_ range: NSRange, upstream: Bool = false, picture: (area: CGRect, scale: CGFloat, showing: NSRange?)? = nil) -> TextEditorPlaces {
        var packet = TextEditorPacket(), found = TextEditorPlaces()
        packet.range(range)
        packet.flag(upstream)
        if let picture {
            packet.rect(picture.area)
            packet.number(picture.scale)
            packet.some(picture.showing) { $0.range($1) }
        }
        if var reader = ask({ loom_editor_frames($0, packet.bytes, packet.bytes.count) }) {
            found.caret = reader.rect() ?? .zero
            found.isSoftStart = reader.flag() ?? false
            found.stem = reader.rect() ?? .zero
            found.segments = reader.items(minimum: 108) { TextEditorSegment(&$0) } ?? []
            found.bands = reader.items(minimum: 32) { $0.rect() } ?? []
            if !reader.isAtEnd { found.picture = reader }
        }
        return found
    }

    func caret(at index: Int, upstream: Bool = false) -> CGRect { places(NSRange(location: index, length: 0), upstream: upstream).caret }

    var rows: [TextEditorSegment] { places(whole).segments }

    func row(at character: Int) -> TextEditorSegment? {
        character < storage.length ? places(NSRange(location: character, length: 1)).segments.first : nil
    }

    func hit(_ point: CGPoint) -> LoomEditorHit {
        settle()
        return loom_editor_hit(session, TextEditorPacket.finite(point.x), TextEditorPacket.finite(point.y))
    }

    func words(around index: Int) -> (cuts: [Int], edges: NSRange?) { ([], nil) }

    func target(_ name: String, from pose: LoomEditorPose, height: CGFloat? = nil) -> LoomEditorPose? {
        settle()
        let edges = name.contains("Word") ? words(around: pose.head).edges : nil
        let next = loom_editor_target(session, name, name.utf8.count, pose, height != nil, TextEditorPacket.finite(height ?? 0),
                                      system == .windows, system == .mac, edges?.location ?? -1, edges?.length ?? 0)
        return next.anchor == NSNotFound ? nil : next
    }

    func isRightToLeft(at index: Int) -> Bool { LoomWritingDirection.paragraphIsRightToLeft(storage, characters: characters, at: index) ?? false }

    func alignParagraphs(around range: NSRange, interfaceRightToLeft: Bool) {
        let length = storage.length, first = min(range.location, length)
        var location = characters.paragraphRange(for: NSRange(location: first, length: 0)).location
        let end = max(first, min(NSMaxRange(range), length) - 1)
        while location <= end, location < length {
            let paragraph = characters.paragraphRange(for: NSRange(location: location, length: 0))
            guard paragraph.length > 0 else { return }
            location = NSMaxRange(paragraph)
            let changes = LoomWritingDirection.paragraphAlignmentChanges(in: storage, paragraph: paragraph, rightToLeft: isRightToLeft(at: paragraph.location) || interfaceRightToLeft)
            guard let first = changes.first, let last = changes.last else { continue }
            changesItself = true
            for change in changes { storage.addAttribute(.paragraphStyle, value: change.value, range: change.range) }
            changesItself = false
            let changed = NSUnionRange(first.range, last.range)
            noteEdit(changed, length: changed.length)
            onEdit?(changed, 0, false, true)
        }
    }

    func aligned(_ attributes: [NSAttributedString.Key: Any], toRight: Bool) -> [NSAttributedString.Key: Any] {
        var result = attributes
        result[.paragraphStyle] = TextEditorParagraphStyle.aligned(attributes[.paragraphStyle], toRight: toRight)
        return result
    }

    func word(at index: Int) -> NSRange {
        let origin = LoomEditorPose(anchor: index, head: index, isUpstream: false, hasGoal: false, x: 0, y: 0)
        guard let word = target("selectWord:", from: origin, height: 0) else { return NSRange(location: index, length: 0) }
        return NSRange(word.anchor..<word.head)
    }

    func attachments(in range: NSRange) -> [InlineAttachmentRun] {
        var found: [InlineAttachmentRun] = []
        storage.enumerateAttributes(in: range, options: []) { fields, range, _ in
            guard let item = fields[.attachment] as? TextEditorInlineItem else { return }
            found.append(InlineAttachmentRun(range: range, text: item.text, value: item, box: item.box(in: fields)))
        }
        return found
    }

    func attachmentFrames(inset: CGFloat = 0, top: CGFloat = 0) -> [LoomTextAttachmentFrame] {
        metrics.items.compactMap { item in
            let fields = storage.attributes(at: item.at, effectiveRange: nil)
            guard let attachment = fields[.attachment] as? LoomTextInlineAttachment else { return nil }
            let frame = attachment.box(in: fields).frame(line: item.line, glyph: item.glyph, inset: inset, top: top)
            return LoomTextAttachmentFrame(attachment: attachment, range: NSRange(location: item.at, length: 1), frame: frame)
        }
    }

    private func mark(_ tag: UInt8, _ write: (inout TextEditorPacket) -> Void = { _ in }) {
        markBytes.byte(tag)
        write(&markBytes)
        markCount += 1
        isStale = true
    }

    public func setInk(_ color: LoomColor?, in range: NSRange) {
        mark(3) { $0.range(NSIntersectionRange(range, whole)); $0.color(color) }
        editor?.refresh()
    }
    func underline(_ range: NSRange, _ underline: TextEditorUnderline) { mark(underline == .clause ? 2 : 1) { $0.range(range) } }
    func clearUnderlines() { mark(0) }
    func flagFrames(at origin: CGPoint) -> LoomRustReader? {
        settle()
        return ask { loom_editor_spelling_frames($0, origin.x, origin.y) }
    }
}

private extension NSAttributedString {
    var storable: NSAttributedString {
        #if canImport(Darwin)
        return self
        #else
        var copy: NSMutableAttributedString?
        enumerateAttributes(in: NSRange(location: 0, length: length), options: .longestEffectiveRangeNotRequired) { fields, range, _ in
            for (key, value) in fields where type(of: value) == CGFloat.self {
                if copy == nil { copy = TextEditorAnswer.Snapshot(attributedString: self) }
                if let number = value as? CGFloat { copy?.addAttribute(key, value: Double(number), range: range) }
            }
        }
        return copy ?? self
        #endif
    }
}

extension LoomEditorText {
    var canUndo: Bool { (undoAvailable || editor?.openGroup != nil) && editor?.allowsHistoryChanges?() != false }
    var canRedo: Bool { redoAvailable && editor?.allowsHistoryChanges?() != false }

    func beginUndoGrouping() { _ = send(.history(.beginGroup)) }
    func endUndoGrouping() { _ = send(.history(.endGroup)) }
    func undo() { apply(.history(.undo)) }
    func redo() { apply(.history(.redo)) }

    func register(owner: UInt64? = nil, _ action: @escaping () -> Void) {
        nextAction += 1
        actions[nextAction] = action
        if send(.register(nextAction, owner: owner)) == nil { actions[nextAction] = nil }
    }

    private func apply(_ step: TextEditorStep) {
        guard !isApplying, editor?.allowsHistoryChanges?() != false else { return }
        editor?.breakUndoCoalescing()
        isApplying = true
        defer { isApplying = false }
        var step = step
        while let answer = send(step) {
            if answer.change != nil { _ = editor?.receive(answer, for: step) }
            if let id = answer.action { actions.removeValue(forKey: id)?() }
            else { guard case .continueHistory = answer.result else { break } }
            step = .history(.continueHistory)
        }
        editor?.onHistoryApplied?()
    }

    func removeAllActions() {
        _ = send(.clearHistory(nil))
        actions.removeAll()
    }
}

#if LOOM_PORTABLE
extension LoomEditorText {
    public var usedRect: CGRect {
        let used = self.used
        return used.isNull ? .zero : used
    }

    public var firstBaseline: CGPoint? {
        row(at: 0).map { CGPoint(x: $0.bounds.minX, y: $0.baseline) }
    }

    public var lines: [(range: NSRange, used: CGRect)] { rows.map { ($0.row, $0.used) } }

    public var endsWithEmptyLine: Bool { lastEmptyLine.height > 0 }

    public func segments(of range: NSRange) -> [(range: NSRange, bounds: CGRect, line: CGRect)] {
        places(NSIntersectionRange(range, whole)).segments.map { ($0.range, $0.bounds, $0.line) }
    }

    public func boxes(of range: NSRange) -> [CGRect] { places(NSIntersectionRange(range, whole)).segments.map(\.box) }

    public func range(in area: CGRect) -> NSRange {
        let shown = rows.filter { $0.line.minY < area.maxY && $0.line.maxY > area.minY }.map(\.row)
        guard let first = shown.first, let last = shown.last else { return NSRange(location: 0, length: 0) }
        return NSUnionRange(first, last)
    }

    public func index(at point: CGPoint) -> Int { hit(point).letter }

    public func draw(_ range: NSRange, at origin: CGPoint) {
        guard let canvas = LoomTextCanvas.current else { return }
        let shown = NSIntersectionRange(range, whole)
        guard shown.length > 0, let drawing = drawing(in: used, scale: 1, showing: shown) else { return }
        canvas.add(drawing, size: drawing.size, at: origin)
    }
}

package protocol LoomEditorPictureBackend: LoomTextPictureBackend {}

extension TextEditorLines {
    func drawing(in area: CGRect, scale: CGFloat, size: CGSize? = nil, live: Bool = false, showing: NSRange? = nil) -> LoomHostTextLayout? {
        let bounds = used
        guard let handle, !bounds.isNull, storage.length > 0, area.minY < bounds.maxY, area.maxY > bounds.minY else { return nil }
        let size = size ?? CGSize(width: bounds.maxX, height: bounds.maxY)
        if !live, let backend = LoomPictureBackends.current, !(backend is LoomEditorPictureBackend) {
            return shaped(size: size, in: area, scale: scale, showing: showing)
        }
        var layout = LoomHostTextLayout(lines: [], origins: [], size: size, lineHeight: typedHeight,
                                        string: text.string, paletteIdentity: 0, supported: true)?.withFixedColors()
        layout?.editor = (handle.id, live ? nil : handle, area, scale, showing)
        return layout
    }
}
#endif
