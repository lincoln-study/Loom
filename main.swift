import AppKit
import CoreText

typealias LoomFont = CTFont

extension LoomFont {
    var native: NSFont { self as NSFont }
    var fontName: String { native.fontName }
    var pointSize: CGFloat { native.pointSize }
    var lineAscent: CGFloat { CTFontGetAscent(self) }
    var lineDescent: CGFloat { CTFontGetDescent(self) }
    var leading: CGFloat { native.leading }
    var capHeight: CGFloat { native.capHeight }
    var xHeight: CGFloat { native.xHeight }

    internal var described: [UInt8]? {
        var attributes = native.fontDescriptor.fontAttributes
        let settings = attributes[.featureSettings] as? [Any]
        for order in [settings.map { Array($0.reversed()) }, settings] {
            attributes[.featureSettings] = order
            guard let data = try? PropertyListSerialization.data(fromPropertyList: attributes, format: .binary, options: 0),
                  let fields = (try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)) as? NSDictionary else { return nil }
            let made = CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil)
            if made == self || made.look == look { return Array(data) }
        }
        return nil
    }

    private var look: NSArray {
        let matrix = CTFontGetMatrix(self)
        return [fontName, [pointSize, lineAscent, lineDescent, leading, capHeight, xHeight], [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty],
                CTFontCopyVariation(self) ?? [:] as CFDictionary, CTFontCopyFeatureSettings(self) ?? [] as CFArray]
    }
}

func made(_ bytes: [UInt8]) -> LoomFont? {
    guard let fields = (try? PropertyListSerialization.propertyList(from: Data(bytes), options: [], format: nil)) as? NSDictionary else { return nil }
    return CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil)
}

let texts = ["0123456789 1:11 9.99", "Hamburgefonstiv AVATAR To", "AaBbCcDdEeFfGgHhIiJjKkLlMmNnOoPpQqRrSsTtUuVvWwXxYyZz", "1/2 3:45 (a) -> 50% #6 &@ !? fi fl ffi", "Привет, мир 12", "Hello 🙂 123"]

func shape(_ text: String, _ font: LoomFont) -> ([Int], [Double]) {
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
    var ids: [Int] = [], spots: [Double] = []
    for run in CTLineGetGlyphRuns(line) as! [CTRun] {
        let count = CTRunGetGlyphCount(run)
        var glyphs = [CGGlyph](repeating: 0, count: count), places = [CGPoint](repeating: .zero, count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
        CTRunGetPositions(run, CFRange(location: 0, length: 0), &places)
        ids += glyphs.map { Int($0) }
        spots += places.flatMap { [Double($0.x), Double($0.y)] }
    }
    spots.append(CTLineGetTypographicBounds(line, nil, nil, nil))
    return (ids, spots)
}

func featured(_ font: NSFont, _ tags: [String]) -> NSFont {
    if tags.isEmpty { return font }
    let settings: [[NSFontDescriptor.FeatureKey: Any]] = tags.map {
        [NSFontDescriptor.FeatureKey(rawValue: kCTFontOpenTypeFeatureTag as String): $0, NSFontDescriptor.FeatureKey(rawValue: kCTFontOpenTypeFeatureValue as String): 1]
    }
    return NSFont(descriptor: font.fontDescriptor.addingAttributes([.featureSettings: settings]), size: font.pointSize) ?? font
}

func designed(_ font: NSFont, _ design: NSFontDescriptor.SystemDesign?) -> NSFont {
    guard let design = design, let descriptor = font.fontDescriptor.withDesign(design) else { return font }
    return NSFont(descriptor: descriptor, size: font.pointSize) ?? font
}

func italic(_ font: NSFont) -> NSFont {
    let descriptor = font.fontDescriptor
    return NSFont(descriptor: descriptor.withSymbolicTraits(descriptor.symbolicTraits.union(.italic)), size: font.pointSize) ?? font
}

var bases: [(String, NSFont)] = []
let weights: [(CGFloat, String, NSFont.Weight)] = [(13, "regular", .regular), (11.5, "medium", .medium), (28, "bold", .bold), (17.25, "light", .light)]
for (size, name, weight) in weights {
    bases.append(("system \(name)", NSFont.systemFont(ofSize: size, weight: weight)))
    bases.append(("digits \(name)", NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight)))
    bases.append(("monospaced \(name)", NSFont.monospacedSystemFont(ofSize: size, weight: weight)))
}
for name in ["Menlo-Regular", "Georgia", "HelveticaNeue", "AvenirNext-DemiBold", "HoeflerText-Regular", "AppleChancery", "Skia-Regular"] {
    if let font = NSFont(name: name, size: 15) { bases.append((name, font)) }
}
bases.append(("system with tnum", featured(NSFont.systemFont(ofSize: 13), ["tnum"])))
bases.append(("system with cv09 and ss01", featured(NSFont.systemFont(ofSize: 13), ["cv09", "ss01"])))
let designs: [(String, NSFontDescriptor.SystemDesign?)] = [("", nil), ("rounded", .rounded), ("serif", .serif), ("monospaced", .monospaced)]
let tags: [[String]] = [[], ["tnum"], ["ss01"], ["tnum", "ss01"], ["ss01", "tnum"], ["cv09", "tnum"], ["tnum", "cv09"], ["pnum"], ["pnum", "tnum"], ["tnum", "pnum"], ["zzzz"], ["tnum", "zzzz"],
                        ["zero", "ss01", "ss02", "ss03", "cv05", "cv09", "tnum"], ["cv09", "ss01", "zzzz", "tnum", "cv05"], ["liga"], ["tnum", "liga"], ["smcp", "ss01", "tnum"], ["lnum", "onum"], ["onum", "lnum", "frac"]]

struct Tally { var asked = 0, refused = 0, equal = 0, settings = 0, letters = 0, spots = 0.0 }
var tallies: [String: Tally] = [:]
var shown = 0

print("SYSTEM \(ProcessInfo.processInfo.operatingSystemVersionString)")
for (base, plain) in bases {
    for (design, system) in designs {
        for list in tags {
            for slanted in [false, true] {
                let upright = designed(plain, system), font = featured(slanted ? italic(upright) : upright, list) as LoomFont
                let kind = (base.hasPrefix("digits") ? "digits, " : base.hasPrefix("system with") ? "twice, " : "others, ") + (list.isEmpty ? "no features" : list.count == 1 ? "one tag" : "more tags")
                var tally = tallies[kind] ?? Tally()
                tally.asked += 1
                defer { tallies[kind] = tally }
                guard let bytes = font.described, let other = made(bytes) else {
                    tally.refused += 1
                    if shown < 12 { shown += 1; print("REFUSED \(base) | \(design) | \(list) \(slanted): \(font.native.fontDescriptor.fontAttributes)".replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "  ", with: "")) }
                    continue
                }
                if other == font { tally.equal += 1 }
                if (CTFontCopyFeatureSettings(font) ?? [] as CFArray) == (CTFontCopyFeatureSettings(other) ?? [] as CFArray) { tally.settings += 1 }
                for text in texts {
                    _ = (shape(text, font), shape(text, other))
                    let (a, b) = (shape(text, font), shape(text, other))
                    if a.0 == b.0 && a.1.count == b.1.count {
                        tally.spots = max(tally.spots, zip(a.1, b.1).map { abs($0 - $1) }.max() ?? 0)
                    } else {
                        tally.letters += 1
                        if shown < 24 { shown += 1; print("LETTERS \(base) | \(design) | \(list) \(slanted): \(text)") }
                    }
                }
            }
        }
    }
}
for kind in tallies.keys.sorted() {
    let t = tallies[kind]!
    print("SUMMARY \(kind): \(t.asked) fonts, \(t.refused) refused; CFEqual \(t.equal), the same settings in the same order \(t.settings), texts with other glyphs \(t.letters), places differ at most \(t.spots)")
}
for (name, font) in [("system", NSFont.systemFont(ofSize: 13)), ("digits with two tags", featured(NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .regular), ["tnum", "ss01"]))] {
    let font = font as LoomFont, start = DispatchTime.now().uptimeNanoseconds
    for _ in 0 ..< 2000 { _ = font.described }
    print("TIME described, \(name): \((DispatchTime.now().uptimeNanoseconds - start) / 2000) ns")
}
