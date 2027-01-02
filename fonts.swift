import AppKit
import CoreText

let weights: [(String, NSFont.Weight)] = [
    ("ultraLight", .ultraLight), ("thin", .thin), ("light", .light), ("regular", .regular), ("medium", .medium),
    ("semibold", .semibold), ("bold", .bold), ("heavy", .heavy), ("black", .black),
]
let sizes: [CGFloat] = [9, 11, 11.5, 13, 15, 17.25, 20, 28, 48, 96]
let texts = ["Hamburgefonstiv 0123456789", "AVATAR To 11:11", "Привет, мир", "مرحبا بالعالم", "日本語のテキスト", "Hello 🙂 👩‍👩‍👧", "trailing   "]

func designed(_ font: NSFont, _ design: NSFontDescriptor.SystemDesign) -> NSFont? {
    font.fontDescriptor.withDesign(design).flatMap { NSFont(descriptor: $0, size: font.pointSize) }
}

func italic(_ font: NSFont) -> NSFont? {
    let descriptor = font.fontDescriptor
    return NSFont(descriptor: descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.italic)), size: font.pointSize)
}

func featured(_ font: NSFont, _ tags: [String]) -> NSFont? {
    let settings: [[NSFontDescriptor.FeatureKey: Any]] = tags.map {
        [NSFontDescriptor.FeatureKey(rawValue: kCTFontOpenTypeFeatureTag as String): $0,
         NSFontDescriptor.FeatureKey(rawValue: kCTFontOpenTypeFeatureValue as String): 1]
    }
    return NSFont(descriptor: font.fontDescriptor.addingAttributes([.featureSettings: settings]), size: font.pointSize)
}

var fonts: [(kind: String, name: String, font: NSFont)] = []
for size in sizes {
    for (name, weight) in weights {
        let label = "\(name) \(size)"
        let system = NSFont.systemFont(ofSize: size, weight: weight)
        fonts.append(("system", label, system))
        fonts.append(("digits", label, NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight)))
        fonts.append(("monospaced", label, NSFont.monospacedSystemFont(ofSize: size, weight: weight)))
        if let font = designed(system, .rounded) { fonts.append(("rounded", label, font)) }
        if let font = designed(system, .serif) { fonts.append(("serif", label, font)) }
        if let font = italic(system) { fonts.append(("italic", label, font)) }
        if let font = featured(system, ["cv09", "tnum"]) { fonts.append(("features", label, font)) }
        if let font = designed(system, .rounded).flatMap({ featured($0, ["ss01"]) }) { fonts.append(("rounded features", label, font)) }
    }
    for name in ["Menlo-Regular", "Menlo-Bold", "HelveticaNeue", "HelveticaNeue-Medium", "Courier", "Georgia-Italic", "TimesNewRomanPSMT", "ArialMT", "AvenirNext-DemiBold", "AppleColorEmoji"] {
        if let font = NSFont(name: name, size: size) { fonts.append(("named", "\(name) \(size)", font)) }
    }
}

func numbers(_ font: CTFont) -> [Double] {
    [CTFontGetSize(font), CTFontGetAscent(font), CTFontGetDescent(font), CTFontGetLeading(font), CTFontGetCapHeight(font), CTFontGetXHeight(font)].map { Double($0) }
}

func line(_ text: String, _ font: CTFont) -> CTLine {
    CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
}

func width(_ text: String, _ font: CTFont) -> Double { CTLineGetTypographicBounds(line(text, font), nil, nil, nil) }

func differences(_ one: CTFont, _ other: CTFont) -> [String] {
    var found: [String] = []
    let (first, second) = (CTFontCopyPostScriptName(one) as String, CTFontCopyPostScriptName(other) as String)
    if first != second { found.append("name \(first) / \(second)") }
    if numbers(one) != numbers(other) { found.append("numbers \(numbers(one)) / \(numbers(other))") }
    for text in texts where width(text, one) != width(text, other) { found.append("width \(text.prefix(8)) \(width(text, one)) / \(width(text, other))") }
    return found
}

struct Tally {
    var asked = 0, differ = 0, unequal = 0, refused = 0, shown = 0
}

var tallies: [String: Tally] = [:]

func check(_ part: String, _ kind: String, _ name: String, _ given: NSFont, _ made: NSFont?) {
    let key = "\(part), \(kind)"
    var tally = tallies[key] ?? Tally()
    tally.asked += 1
    if let made {
        if !CFEqual(given, made) { tally.unequal += 1 }
        let found = differences(given, made)
        if !found.isEmpty {
            tally.differ += 1
            if tally.shown < 4 { print("DIFF \(key) \(name): \(found.prefix(3))"); tally.shown += 1 }
        }
    } else {
        tally.refused += 1
        if tally.shown < 4 { print("NONE \(key) \(name)"); tally.shown += 1 }
    }
    tallies[key] = tally
}

func described(_ font: NSFont) -> Data? {
    try? PropertyListSerialization.data(fromPropertyList: font.fontDescriptor.fontAttributes, format: .binary, options: 0)
}

func made(_ data: Data) -> NSFont? {
    guard let fields = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil) as? NSDictionary else { return nil }
    return CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil) as NSFont
}

print("SYSTEM \(ProcessInfo.processInfo.operatingSystemVersionString)")
for (kind, name, font) in fonts where name.hasSuffix(" 13.0") && (name.hasPrefix("regular") || name.hasPrefix("medium") || name.hasPrefix("Menlo-R")) {
    print("DESCRIPTION \(kind) \(name) \(font.fontName): \(font.fontDescriptor.fontAttributes)".replacingOccurrences(of: "\n", with: " "))
}
for (kind, name, font) in fonts {
    check("from the description", kind, name, font, described(font).flatMap { made($0) })
}

let weightOf: [String: NSFont.Weight] = Dictionary(uniqueKeysWithValues: weights.map { ($0.0, $0.1) })
func alone(_ kind: String, _ size: CGFloat, _ weight: NSFont.Weight) -> NSFont? {
    guard let base = CTFontCreateUIFontForLanguage(.system, size, nil) else { return nil }
    var traits: [String: Any] = [kCTFontWeightTrait as String: weight.rawValue]
    let designs = ["rounded": "NSCTFontUIFontDesignRounded", "serif": "NSCTFontUIFontDesignSerif", "monospaced": "NSCTFontUIFontDesignMonospaced"]
    if let design = designs[kind] { traits["NSCTFontUIFontDesignTrait"] = design }
    var fields: [String: Any] = [kCTFontTraitsAttribute as String: traits]
    if kind == "digits" {
        fields[kCTFontFeatureSettingsAttribute as String] = [[kCTFontFeatureTypeIdentifierKey as String: kNumberSpacingType, kCTFontFeatureSelectorIdentifierKey as String: kMonospacedNumbersSelector]]
    }
    let descriptor = CTFontDescriptorCreateCopyWithAttributes(CTFontCopyFontDescriptor(base), fields as CFDictionary)
    return CTFontCreateWithFontDescriptor(descriptor, size, nil) as NSFont
}
for (kind, name, font) in fonts where ["system", "digits", "rounded", "serif", "monospaced"].contains(kind) {
    let weight = weightOf[String(name.split(separator: " ")[0])] ?? .regular
    check("by Core Text alone", kind, name, font, alone(kind, font.pointSize, weight))
}

var metrics = (asked: 0, differ: 0, shown: 0)
for (kind, name, font) in fonts {
    metrics.asked += 1
    let native = [font.ascender, -font.descender, font.leading, font.capHeight, font.xHeight].map { Double($0) }
    let core = Array(numbers(font)[1...])
    if native != core {
        metrics.differ += 1
        if metrics.shown < 12 { print("METRICS \(kind) \(name): AppKit \(native), Core Text \(core)"); metrics.shown += 1 }
    }
}
print("SUMMARY metrics of AppKit and of Core Text: \(metrics.asked) fonts, \(metrics.differ) differ")

var widths = (asked: 0, differ: 0, most: 0.0), heights: [String: Int] = [:], heightCount = 0, shownSizes = 0
var containers = (asked: 0, width: 0, height: 0, shown: 0)
let manager = NSLayoutManager()
for (kind, name, font) in fonts where kind != "features" && kind != "rounded features" {
    for text in texts + ["two\nlines"] {
        let string = NSAttributedString(string: text, attributes: [.font: font])
        let size = string.size(), whole = CTLineCreateWithAttributedString(string)
        var (ascent, descent, leading) = (CGFloat(0), CGFloat(0), CGFloat(0))
        let width = CTLineGetTypographicBounds(whole, &ascent, &descent, &leading)
        if !text.contains("\n") {
            widths.asked += 1
            if Double(size.width) != width { widths.differ += 1; widths.most = max(widths.most, abs(Double(size.width) - width)) }
            heightCount += 1
            let candidates: [(String, CGFloat)] = [
                ("ascent + descent", ascent + descent), ("ascent + descent + leading", ascent + descent + leading),
                ("rounded parts", ascent.rounded() + descent.rounded() + leading.rounded()), ("parts up", ascent.rounded(.up) + descent.rounded(.up) + leading.rounded(.up)),
                ("sum up", (ascent + descent + leading).rounded(.up)), ("default line height", manager.defaultLineHeight(for: font)),
                ("font", font.ascender - font.descender + font.leading), ("font up", (font.ascender - font.descender + font.leading).rounded(.up)),
            ]
            for (rule, height) in candidates where abs(height - size.height) < 0.0001 { heights[rule, default: 0] += 1 }
            if shownSizes < 10, kind == "system" || kind == "named", name.hasSuffix(" 13.0") {
                print("SIZE \(kind) \(name) \(text.prefix(8)): \(size), line \(width) \(ascent) \(descent) \(leading)")
                shownSizes += 1
            }
        }
        let storage = NSTextStorage(attributedString: string), layout = NSLayoutManager(), container = NSTextContainer(size: CGSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude))
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
        layout.ensureLayout(for: container)
        let used = layout.usedRect(for: container).size
        containers.asked += 1
        let isWide = abs(used.width - size.width - 10) < 0.0001, isHigh = abs(used.height - size.height) < 0.0001
        if isWide { containers.width += 1 }
        if isHigh { containers.height += 1 }
        if !isWide || !isHigh, containers.shown < 8 { print("CONTAINER \(kind) \(name) \(text.prefix(8)): \(used), size \(size)"); containers.shown += 1 }
    }
}
print("SUMMARY drawing width against the line: \(widths.asked) asked, \(widths.differ) differ, most \(widths.most)")
print("SUMMARY drawing height, \(heightCount) asked, equal by rule: \(heights.sorted { $0.value > $1.value })")
print("SUMMARY container against drawing size: \(containers.asked) asked, width + 10 equal \(containers.width), height equal \(containers.height)")

for key in tallies.keys.sorted() {
    let tally = tallies[key]!
    print("SUMMARY \(key): \(tally.asked) fonts, \(tally.differ) differ in name, numbers or widths, \(tally.unequal) not CFEqual, \(tally.refused) not made")
}

func time(_ name: String, _ count: Int = 2000, _ work: (Int) -> Void) {
    work(0)
    let start = DispatchTime.now().uptimeNanoseconds
    for index in 0 ..< count { work(index) }
    print("TIME \(name): \((DispatchTime.now().uptimeNanoseconds - start) / UInt64(count)) ns")
}
let plain = NSFont.systemFont(ofSize: 13, weight: .medium)
let bytes = described(plain)!
print("TIME bytes of a description: \(bytes.count)")
time("describe") { _ in _ = described(plain) }
time("make from the description") { _ in _ = made(bytes) }
time("ask AppKit for the system font") { _ in _ = NSFont.systemFont(ofSize: 13, weight: .medium) }
time("make by Core Text alone") { _ in _ = alone("system", 13, .medium) }
time("line of a new text") { _ = width("Message \($0)", plain) }
time("size of a new text") { _ = NSAttributedString(string: "Message \($0)", attributes: [.font: plain]).size() }
time("typesetter and line of a new text") {
    let setter = CTTypesetterCreateWithAttributedString(NSAttributedString(string: "Message \($0)", attributes: [.font: plain]))
    _ = CTLineGetTypographicBounds(CTTypesetterCreateLine(setter, CFRange(location: 0, length: CTTypesetterSuggestLineBreak(setter, 0, 400))), nil, nil, nil)
}
print("IDENTITY system font is the same object twice: \(NSFont.systemFont(ofSize: 13, weight: .medium) === NSFont.systemFont(ofSize: 13, weight: .medium)), from the description: \(made(bytes) === plain)")
