import CLoomBridge
import LoomBridge
import Foundation
import LoomGeometry

public protocol LoomTextFontProvider: AnyObject {
    func loomTextFont(style: String, weight: String?, size: CGFloat?) -> LoomFont?
    var loomTextStyles: [String] { get }
}

public extension LoomTextFontProvider {
    package var fontsOfStyles: Value {
        func row(_ style: String, _ font: LoomFont, size: CGFloat? = nil) -> [Value] {
            #if canImport(AppKit)
            let family = font.familyName.flatMap { $0 == LoomFont.systemFont(ofSize: font.pointSize).familyName ? nil : $0 } ?? ""
            #else
            let family = font.face.name == LoomFontFace.systemName ? font.face.design : font.face.name
            #endif
            return [
                .string(style), .double(Double(size ?? font.pointSize)), .double(font.weight.number),
                .string(font.isMonospaced ? "monospaced" : family), .bool(false), .string(""),
            ]
        }
        let styles = Set(loomTextStyles)
        var plain: [Value] = [], own: [Value] = [], variants: [Value] = []
        let bases = styles.compactMap { name in name.lastIndex(of: ".").map { String(name[..<$0]) } }
        for style in styles.union(bases).union(["body"]).sorted() {
            if styles.contains(style), let dot = style.lastIndex(of: "."),
               let font = loomTextFont(style: String(style[..<dot]), weight: String(style[style.index(after: dot)...]), size: nil) {
                variants += row(style, font)
            }
            guard let base = loomTextFont(style: style, weight: nil, size: nil) else { continue }
            let isFree: (String) -> Bool = { !styles.contains("\(style).\($0)") }
            let contrast = base.weight.number < 600 ? LoomFontWeight.names.last(where: isFree) : LoomFontWeight.names.first(where: isFree)
            let isOwn = contrast.map { loomTextFont(style: style, weight: $0, size: nil)?.weight.number == base.weight.number } ?? true
            if isOwn { own += row(style, base) }
            let other = isOwn ? loomTextFont(style: style, weight: nil, size: base.pointSize + 1) : nil
            plain += row(style, other ?? base, size: base.pointSize)
        }
        return .list([.list(plain), .list(own), .list(variants)])
    }
}

public protocol LoomSpanTextLayout: AnyObject {
    func loomSpanTextSize(_ spans: Value, style: Style, maxWidth: CGFloat, lineLimit: Int?) -> (size: CGSize, lines: Int)?
    func loomDrawnWidth(_ spans: Value, style: Style) -> CGFloat?
}

public extension LoomSpanTextLayout {
    func loomDrawnWidth(_ spans: Value, style: Style) -> CGFloat? { nil }
}

public enum LoomTextMeasure {
    public static func centeredPen(for ink: CGRect, in rect: CGRect, scale: CGFloat) -> CGPoint {
        CGPoint(x: floorToScreenPixels(scale, rect.midX - ink.midX), y: floorToScreenPixels(scale, rect.midY - ink.midY))
    }

    public static let glyphCountLimit = 4096

    public static func rectValue(_ rect: CGRect?) -> Value {
        guard let rect, !rect.isNull, rect.minX.isFinite, rect.minY.isFinite, rect.width.isFinite, rect.height.isFinite,
              rect.width > 0, rect.height > 0 else { return .null }
        return .list([.double(Double(rect.minX)), .double(Double(rect.minY)), .double(Double(rect.width)), .double(Double(rect.height))])
    }

    public static func sizeValue(_ width: Double, _ height: Double, lines: Int? = nil) -> Value { lines.map { .list([.double(width), .double(height), .int($0)]) } ?? .list([.double(width), .double(height)]) }

    static let environmentQueryNames = ["text.drawingSize", "text.measure", "text.containerSize", "text.size"]
    static let standardQueryNames = environmentQueryNames + ["text.frames", "text.clusters", "text.lines", "text.font", "text.ink"]

    private static func room(_ width: Value?, _ limit: Value?) -> (width: CGFloat, lines: Int?) { (width?.asDouble.flatMap { $0.isFinite && $0 > 0 ? CGFloat($0) : nil } ?? .greatestFiniteMagnitude, limit?.asInt.flatMap { $0 > 0 ? $0 : nil }) }

    static let measuredFontFields: [(String, PropKey)] = [("style", .font), ("size", .fontSize), ("weight", .fontWeight), ("design", .fontDesign), ("features", .fontFeatures), ("kern", .kerning), ("truncation", .truncation), ("markdown", .markdown)]

    public static func rendererStyle(_ font: Value) -> Style? {
        var style = Style()
        switch font {
        case let .record(r):
            guard r["name"] == nil else { return nil }
            for (field, key) in measuredFontFields {
                if let value = r[field] { style.apply(key, value) }
            }
            if r["monospaced"]?.isTruthy == true {
                style.apply(.monospaced, .bool(true))
            } else if r["digits"]?.isTruthy == true {
                style.apply(.monospaced, .string("digits"))
            }
        case .int, .double:
            style.apply(.font, font)
        default:
            return nil
        }
        return style
    }

    public static func hostMeasurement(_ name: String, _ args: [Value], layout: LoomSpanTextLayout) -> Value? {
        guard var spans = args.first else { return nil }
        let empty: Bool
        switch spans {
        case let .list(items): empty = !items.prefix(LoomSpans.maxSpans).contains { !LoomSpans.text($0).isEmpty }
        case let .spans(parsed): empty = parsed.string.isEmpty
        case let .string(text): empty = text.isEmpty
        default: return nil
        }
        let font = args.count > 1 && !args[1].isNull ? args[1] : .int(13)
        guard var style = rendererStyle(font) else { return nil }
        let drawing = name == "text.drawingSize", rounded = name == "text.measure"
        if empty { return sizeValue(0, 0, lines: drawing ? nil : 0) }
        if case let .string(text) = spans { spans = .spans(LoomParsedSpans(plain: text)) }
        let room = room(args.count > 2 ? args[2] : nil, args.count > 3 ? args[3] : nil)
        guard let result = layout.loomSpanTextSize(spans, style: style, maxWidth: room.width, lineLimit: room.lines),
              result.size.width.isFinite, result.size.height.isFinite, result.size.width >= 0, result.size.height >= 0, result.lines >= 0 else { return nil }
        var height = result.size.height, isRendered = false
        if name == "text.measure", case let .record(record) = font { isRendered = record["rendered"]?.isTruthy == true }
        if !drawing, !isRendered, case let .list(items) = spans, let first = items.first(where: { !LoomSpans.text($0).isEmpty }),
           let own = Question(name, [.list([first]), args.count > 1 ? args[1] : .null])?.runs.first?.font.spec, own != style.font {
            style.font = own
            height = layout.loomSpanTextSize(.spans(LoomParsedSpans(plain: "x")), style: style, maxWidth: .greatestFiniteMagnitude, lineLimit: 1).map { $0.size.height * CGFloat(result.lines) } ?? height
        }
        let width = rounded && !isRendered ? result.size.width.rounded(.up) : result.size.width
        if drawing { return sizeValue(layout.loomDrawnWidth(spans, style: style) ?? width, result.size.height) }
        return sizeValue(width, height, lines: result.lines)
    }

    struct FontKey: Hashable {
        let size: CGFloat, kern: CGFloat
        let weight: String, design: String, features: String, name: String, style: String
        let monospaced: Bool, digits: Bool, explicitWeight: Bool, explicitSize: Bool

        init?(_ input: inout LoomRustReader) {
            guard let flags = input.byte(), let size = input.double(), let kern = input.double(), let weight = input.text(), let design = input.text(),
                  let features = input.text(), let name = input.text(), let style = input.text() else { return nil }
            (self.size, self.kern, self.weight, self.design, self.features, self.name, self.style) = (size, kern, weight, design, features, name, style)
            (monospaced, digits, explicitWeight, explicitSize) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0)
        }

        var spec: FontSpec {
            var spec = FontSpec(style: style.isEmpty ? nil : style, size: explicitSize || style.isEmpty ? size : nil, weight: explicitWeight ? weight : nil,
                                monospaced: monospaced ? true : nil, digits: digits ? true : nil, design: FontSpec.designCode(.string(design)), features: features)
            spec.family = name
            return spec
        }
    }

    struct Question {
        let width: CGFloat
        let runs: [(text: String, font: FontKey)]

        init?(_ name: String, _ args: [Value]) {
            var args = args
            if case let .spans(parsed)? = args.first { args[0] = .string(parsed.string) }
            let data = LoomRustPacket(.list([.string(name)] + args), compact: true).bytes
            var input = LoomRustReader((try? loom_text_question(LoomRichMarkdown.search, data, data.count).bytes()) ?? [])
            guard let width = input.double(), input.double() != nil, input.integer(8) != nil, input.byte() != nil,
                  let runs = input.items(minimum: 41, { input in input.text().flatMap { text in FontKey(&input).map { (text: text, font: $0) } } }) else { return nil }
            (self.width, self.runs) = (width, runs)
        }
    }

    public typealias HostFont = (_ size: CGFloat, _ weight: LoomFontWeight) -> LoomFont
    static let lock = NSLock()
    static var fonts: [FontKey: LoomFont] = [:]
    private static var specFonts: [FontSpec: LoomFont] = [:]
    package struct MeasureCache<Key: Hashable, Measurement> {
        private var values: [Key: Measurement] = [:]
        private var ring: [Key] = []
        private var next = 0
        let limit: Int

        package init(limit: Int) {
            precondition(limit > 0)
            self.limit = limit
        }

        package subscript(key: Key) -> Measurement? { values[key] }

        package mutating func insert(_ value: Measurement, for key: Key) {
            guard values.updateValue(value, forKey: key) == nil else { return }
            if ring.count < limit {
                ring.append(key)
            } else {
                values.removeValue(forKey: ring[next])
                ring[next] = key
                next = (next + 1) % limit
            }
        }
    }

    static var hostFont: HostFont?
    static var hostDigitFont: HostFont?
    static var revision = 0

    package static var fontsRevision: Int { lock.withLock { revision } }
    package static func hostFont(size: CGFloat, weight: LoomFontWeight) -> LoomFont? { lock.withLock { hostFont }?(size, weight) }

    public static func setHostFont(_ provider: HostFont?, digits: HostFont? = nil) {
        resetFonts {
            hostFont = provider
            hostDigitFont = digits
        }
    }

    static func resetFonts(_ update: () -> Void = {}) {
        lock.lock()
        defer { lock.unlock() }
        update()
        revision += 1
        fonts.removeAll()
        specFonts.removeAll(keepingCapacity: true)
    }

    public static func fontWeight(_ name: String) -> LoomFontWeight { LoomFontWeight(named: name) }
    public static func font(_ value: Value) -> LoomFont { Question("text.font", [value]).map { font($0.runs[0].font) } ?? LoomFont.systemFont(ofSize: 13) }

    static func font(_ key: FontKey, fonts: LoomTextFontProvider?) -> LoomFont {
        guard !key.style.isEmpty, let fonts,
              let styled = fonts.loomTextFont(style: key.style, weight: key.explicitWeight ? key.weight : nil, size: key.explicitSize ? key.size : nil) else { return font(key) }
        return styled
    }

    package static func font(_ spec: FontSpec, size: CGFloat, fallback: () -> LoomFont) -> LoomFont {
        let (known, provider, version) = lock.withLock { (specFonts[spec], spec.digits == true ? hostDigitFont : hostFont, revision) }
        if let known { return known }
        let plain = spec.monospaced != true && (spec.designName == nil || spec.designName == "app") && spec.featureSet == 0
        let made = plain ? provider?(size, fontWeight(spec.weight ?? "regular")) : nil
        return kept(made ?? fallback(), since: version) {
            if specFonts.count >= 64 { specFonts.removeAll(keepingCapacity: true) }
            specFonts[spec] = $0
        }
    }

    static func font(_ key: FontKey) -> LoomFont {
        let (known, provider, resolvedRevision) = lock.withLock { (fonts[key], key.digits ? hostDigitFont : hostFont, revision) }
        if let known { return known }
        let weight = fontWeight(key.weight)
        var made: LoomFont
        if key.digits {
            made = provider?(key.size, weight) ?? LoomFont.monospacedDigitSystemFont(ofSize: key.size, weight: weight)
        } else if key.monospaced {
            made = LoomFont.monospacedSystemFont(ofSize: key.size, weight: weight)
        } else if !key.name.isEmpty, let named = LoomFont.named(key.name, size: key.size) {
            made = named
        } else {
            made = provider?(key.size, weight) ?? LoomFont.systemFont(ofSize: key.size, weight: weight)
        }
        if !key.design.isEmpty { made = made.designed(key.design, size: key.size) }
        if !key.features.isEmpty { made = made.featured(key.features, size: key.size) }
        return kept(made, since: resolvedRevision) {
            if fonts.count > 64 { fonts.removeAll() }
            fonts[key] = $0
        }
    }

    static func kept<Answer>(_ answer: Answer, since version: Int, _ keep: (Answer) -> Void) -> Answer {
        lock.lock()
        if revision == version { keep(answer) }
        lock.unlock()
        return answer
    }

    #if canImport(AppKit) && canImport(CoreText)
    public static func glyphCount(_ text: String) -> Int? {
        guard text.utf16.count <= glyphCountLimit else { return nil }
        return LoomTypesetter.line(text).glyphCount
    }

    public static func rightToLeft(_ text: String) -> Bool {
        guard !text.isEmpty, text.utf16.count <= glyphCountLimit else { return false }
        return LoomTypesetter.line(text).startsRightToLeft
    }

    static func query(_ name: String, _ args: [Value], environment: AnyObject? = nil) -> Value {
        switch name {
        case "text.measure", "text.size": return (environment as? LoomSpanTextLayout).flatMap { hostMeasurement(name, args, layout: $0) } ?? .null
        case "text.drawingSize", "text.containerSize":
            guard let question = Question(name, args), let run = question.runs.first else { return .null }
            let text = LoomTypesetter.Text(run.text, font: font(run.font, fonts: environment as? LoomTextFontProvider), kern: run.font.kern)
            let size = name == "text.drawingSize" ? text.size : text.containerSize(width: question.width)
            return sizeValue(Double(size.width), Double(size.height))
        default: return .null
        }
    }
    #else
    static func query(_ name: String, _ args: [Value], environment: AnyObject? = nil) -> Value { .null }
    #endif
}
