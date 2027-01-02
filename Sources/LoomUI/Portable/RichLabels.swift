import Foundation
import LoomApp; import LoomCore

extension LoomCoreTextBackend {
    static func markdown(_ md: LoomMarkdown, key k: TextKey, style: Style, theme: LoomTheme, inks: inout [TextInk]) -> Label {
        let hasColor = !md.links.isEmpty || (k.boldInk != nil && !md.bold.isEmpty)
        var base = style
        if hasColor { base.setInk(TextSystem.ink(k.ink, "text", &inks), color: theme.color(k.ink, default: "text")) }
        let rich = base.text(md.string)
        rich.beginEditing()
        if !md.bold.isEmpty {
            var spec = k.font
            spec.weight = k.markdown
            let bold = theme.font(spec)
            for r in md.bold { rich.addAttribute(.font, value: bold, range: r) }
        }
        if !k.linkWeight.isEmpty, !md.links.isEmpty {
            var spec = k.font
            spec.weight = k.linkWeight
            let font = theme.font(spec)
            for l in md.links { rich.addAttribute(.font, value: font, range: l.range) }
        }
        if hasColor {
            if let boldInk = k.boldInk {
                let color = theme.color(boldInk, default: "text"), index = TextSystem.ink(boldInk, "text", &inks)
                for r in md.bold { rich.paint(color, ink: index, r) }
            }
            if !md.links.isEmpty {
                let linkInk = k.linkInk ?? .token("link")
                let color = theme.color(linkInk, default: "accent"), index = TextSystem.ink(linkInk, "accent", &inks)
                for l in md.links { rich.paint(color, ink: index, l.range) }
            }
        }
        if k.strike { rich.useNativeColors() }
        rich.endEditing()
        return Label(storage: rich)
    }

    static func richLabel(_ rich: LoomRichText, _ k: TextKey, _ style: Style, _ baseFont: LoomFont, theme: LoomTheme, scale: CGFloat) -> (label: Label, backgrounds: [LoomSpanBackground<LoomColor>], backgroundInks: [ColorRef], inks: [TextInk], hiddenBackground: Bool, hasStrike: Bool, usedInks: [Int]?) {
        var backgrounds: [LoomSpanBackground<LoomColor>] = [], backgroundInks: [ColorRef] = [], inks: [TextInk] = []
        var hiddenBackground = false, hasStrike = false
        let colored = rich.runs.contains { $0.color != nil || $0.link != nil || $0.emoji != nil || $0.image != nil }
        let emojiAttrs = rich.runs.contains { $0.emoji != nil } ? style.hidden : nil
        var base = style
        if colored { base.setInk(TextSystem.ink(k.ink, "text", &inks), color: theme.color(k.ink, default: "text")) }
        let text = base.text(rich.string)
        text.beginEditing()
        var lastEnd = 0, allDisjoint = true, overwrittenLength = 0, used: [Bool] = []
        var fonts: [FontSpec: LoomFont] = [:], slanted: [ObjectIdentifier: LoomFont] = [:]
        var paints: [[ColorRef: (LoomColor, Int)]] = [[:], [:]], fills: [ColorRef: LoomColor?] = [:]
        func known<Key: Hashable, Found>(_ cache: inout [Key: Found], _ key: Key, _ make: () -> Found) -> Found {
            if let found = cache[key] { return found }
            let made = make()
            cache.updateValue(made, forKey: key)
            return made
        }
        func noteUsed(_ index: Int) {
            while used.count <= index { used.append(false) }
            used[index] = true
        }
        for run in rich.runs where NSMaxRange(run.range) <= text.length {
            let disjoint = run.location >= lastEnd
            if !disjoint { allDisjoint = false }
            lastEnd = max(lastEnd, NSMaxRange(run.range))
            var font = baseFont
            if let style = run.style, let styled = theme.nativeFont(FontSpec(style: style, size: run.size.map { CGFloat($0) }, weight: run.weight)) {
                font = styled
            } else if run.weight != nil || run.mono || run.size != nil || run.code {
                let spec = k.font.applying(run) { $0.size ?? baseFont.pointSize }
                font = known(&fonts, spec) { theme.font(spec) }
            }
            if let name = run.fontName, let named = LoomFont.named(name, size: font.pointSize) { font = named }
            if run.style == nil || font === baseFont, run.rounded, #available(macOS 10.15, *), let r = font.loomRounded(size: font.pointSize) { font = r }
            if run.style == nil || font === baseFont, run.italic {
                font = known(&slanted, ObjectIdentifier(font)) { font.italicized() }
            }
            if font !== baseFont { text.addAttribute(.font, value: font, range: run.range) }
            if let kern = run.kern { text.addAttribute(.kern, value: Double(kern), range: run.range) }
            if let name = run.image {
                text.addAttribute(LoomCoreTextBackend.colorKey, value: LoomColor.clear, range: run.range)
                text.removeAttribute(LoomCoreTextBackend.inkKey, range: run.range)
                overwrittenLength += run.length
                if let image = theme.images?(name) {
                    let placeholder = LoomTypesetter.line(text.attributedSubstring(from: run.range)).metrics.width
                    text.addAttribute(.kern, value: Double(CGFloat(image.width) / theme.resolvedImageScale(fallback: scale) - placeholder), range: run.range)
                }
            } else if run.emoji != nil {
                overwrittenLength += run.length
                if let emojiAttrs, disjoint, font === baseFont, run.kern == nil, !run.strike, !run.underline {
                    text.setAttributes(emojiAttrs, range: run.range)
                } else {
                    text.addAttribute(LoomCoreTextBackend.colorKey, value: LoomColor.clear, range: run.range)
                    text.removeAttribute(LoomCoreTextBackend.inkKey, range: run.range)
                }
            } else if run.color != nil || run.link != nil {
                let ink = run.color ?? k.linkInk ?? .token("link"), spare = run.color == nil ? "accent" : "text"
                let paint = known(&paints[run.color == nil ? 1 : 0], ink) { (theme.color(ink, default: spare), TextSystem.ink(ink, spare, &inks)) }
                text.paint(paint.0, ink: paint.1, run.range)
                if run.length > 0 {
                    overwrittenLength += run.length
                    noteUsed(paint.1)
                }
            }
            if run.strike {
                if run.length > 0 { hasStrike = true }
                text.addAttribute(.strikethroughStyle, value: 1, range: run.range)
            }
            if run.underline { text.addAttribute(LoomCoreTextBackend.underlineKey, value: true, range: run.range) }
            if let bg = run.background {
                guard let color = known(&fills, bg, { theme.colorOrNil(bg) }), color.alpha > 0 else {
                    if !bg.isLiteral { hiddenBackground = true }
                    continue
                }
                let background = LoomSpanBackground(run, range: run.range, color: color, ascent: font.lineAscent, descent: font.lineDescent)
                let pad = background.textGap
                backgrounds.append(background)
                backgroundInks.append(bg)
                guard pad != 0 else { continue }
                let last = text.mutableString.rangeOfComposedCharacterSequence(at: NSMaxRange(run.range) - 1)
                text.addAttribute(.kern, value: Double((run.kern.map { CGFloat($0) } ?? k.kern) + pad), range: last)
                if run.location > 0 {
                    let before = text.mutableString.rangeOfComposedCharacterSequence(at: run.location - 1)
                    let k0 = (text.attribute(.kern, at: before.location, effectiveRange: nil) as? Double) ?? 0
                    text.addAttribute(.kern, value: k0 + Double(pad), range: before)
                }
            }
        }
        if k.strike { text.useNativeColors() }
        text.endEditing()
        if colored, allDisjoint, overwrittenLength < text.length { noteUsed(0) }
        let usedInks: [Int]? = !colored ? [] : allDisjoint ? used.indices.filter { used[$0] && $0 < inks.count } : nil
        return (Label(storage: text), backgrounds, backgroundInks, inks, hiddenBackground, hasStrike, usedInks)
    }
}

extension LoomCoreTextBackend.Label {
    public func extractingLinks() -> (label: Self, links: [(range: NSRange, target: String)], values: [Any]) {
        #if LOOM_PORTABLE && !canImport(CoreText)
        guard source.spans.contains(where: { $0.fields[.link] != nil }) else { return (self, [], []) }
        #endif
        var links: [(range: NSRange, target: String)] = []
        var values: [Any] = []
        let range = NSRange(location: 0, length: storage.length)
        storage.enumerateAttribute(.link, in: range) { value, linkRange, _ in
            guard let value else { return }
            links.append((linkRange, String(values.count)))
            values.append(LoomAttributeValue.restored(value))
        }
        guard !values.isEmpty else { return (self, [], []) }
        let stripped = NSMutableAttributedString(attributedString: storage)
        stripped.removeAttribute(.link, range: range)
        return (Self(input: stripped), links, values)
    }

    func extractingStrikes(base: LoomFont) -> (Self, [LoomLegacyStrike]) {
        let (result, strikes) = LoomLegacyStrike.extractStrikes(storage, base: base)
        return (Self(storage: result), strikes)
    }

    func truncationInk(near index: Int) -> Int {
        let text = storage
        var range = NSRange()
        var position = index
        while position >= 0 {
            if let ink = text.attribute(LoomCoreTextBackend.inkKey, at: position, effectiveRange: &range) as? Int { return ink }
            position = range.location - 1
        }
        position = index + 1
        while position < text.length {
            if let ink = text.attribute(LoomCoreTextBackend.inkKey, at: position, effectiveRange: &range) as? Int { return ink }
            position = NSMaxRange(range)
        }
        return 0
    }
}

extension NSMutableAttributedString {
    func paint(_ color: LoomColor, ink: Int, _ range: NSRange) {
        addAttribute(LoomCoreTextBackend.colorKey, value: color, range: range)
        addAttribute(LoomCoreTextBackend.inkKey, value: ink, range: range)
    }
}
