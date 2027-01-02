import AppKit
import CoreText

typealias Attributes = [NSFontDescriptor.AttributeName: Any]
let settingsKey = NSFontDescriptor.AttributeName(rawValue: kCTFontFeatureSettingsAttribute as String)

func attributes(_ font: NSFont) -> Attributes { font.fontDescriptor.fontAttributes }
func features(_ font: NSFont) -> [NSDictionary] { (CTFontCopyFeatureSettings(font as CTFont) as? [NSDictionary]) ?? [] }

func look(_ font: NSFont, _ settings: Any) -> NSArray {
    let plain = font as CTFont, matrix = CTFontGetMatrix(plain)
    return [font.fontName, [font.pointSize, CTFontGetAscent(plain), CTFontGetDescent(plain), font.leading, font.capHeight, font.xHeight],
            [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty], CTFontCopyVariation(plain) ?? [:] as CFDictionary, settings]
}

func made(_ attributes: Attributes) -> NSFont? {
    guard let data = try? PropertyListSerialization.data(fromPropertyList: attributes, format: .binary, options: 0),
          let fields = (try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)) as? NSDictionary else { return nil }
    return CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil) as NSFont
}

func meaning(_ font: NSFont) -> NSDictionary {
    let found = NSMutableDictionary()
    for setting in features(font) {
        if let type = setting[kCTFontFeatureTypeIdentifierKey as String], let selector = setting[kCTFontFeatureSelectorIdentifierKey as String] {
            found["\(type)"] = selector
        } else if let tag = setting[kCTFontOpenTypeFeatureTag as String], let value = setting[kCTFontOpenTypeFeatureValue as String] {
            found["\(tag)"] = value
        }
    }
    return found
}

let texts = ["0123456789 1:11 9.99", "Hamburgefonstiv AVATAR To", "AaBbCcDdEeFfGgHhIiJjKkLlMmNnOoPpQqRrSsTtUuVvWwXxYyZz", "1/2 3:45 (a) -> 50% #6 &@ !? fi fl ffi", "Привет, мир 12", "Hello 🙂 123"]

func shape(_ text: String, _ font: NSFont) -> NSArray {
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font]))
    let runs = CTLineGetGlyphRuns(line) as! [CTRun]
    return runs.map { run -> NSArray in
        let count = CTRunGetGlyphCount(run)
        var glyphs = [CGGlyph](repeating: 0, count: count), places = [CGPoint](repeating: .zero, count: count)
        CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &glyphs)
        CTRunGetPositions(run, CFRange(location: 0, length: 0), &places)
        return [glyphs.map { Int($0) }, places.flatMap { [Double($0.x), Double($0.y)] }]
    } as NSArray
}

func sameShapes(_ a: NSFont, _ b: NSFont) -> Bool { texts.allSatisfy { shape($0, a) == shape($0, b) } }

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

var bases: [(String, NSFont)] = []
let weights: [(CGFloat, String, NSFont.Weight)] = [(13, "regular", .regular), (13, "medium", .medium), (28, "bold", .bold)]
for (size, name, weight) in weights {
    bases.append(("system \(name)", NSFont.systemFont(ofSize: size, weight: weight)))
    bases.append(("digits \(name)", NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight)))
    bases.append(("monospaced \(name)", NSFont.monospacedSystemFont(ofSize: size, weight: weight)))
}
for name in ["Menlo-Regular", "Georgia", "HelveticaNeue", "AvenirNext-DemiBold"] {
    if let font = NSFont(name: name, size: 15) { bases.append((name, font)) }
}
bases.append(("system with tnum", featured(NSFont.systemFont(ofSize: 13), ["tnum"])))
let designs: [(String, NSFontDescriptor.SystemDesign?)] = [("", nil), ("rounded", .rounded), ("serif", .serif), ("monospaced", .monospaced)]
let tags: [[String]] = [[], ["tnum"], ["ss01"], ["tnum", "ss01"], ["ss01", "tnum"], ["cv09", "tnum"], ["tnum", "cv09"], ["pnum"], ["pnum", "tnum"], ["tnum", "pnum"], ["zzzz"], ["tnum", "zzzz"],
                        ["zero", "ss01", "ss02", "ss03", "cv05", "cv09", "tnum"], ["liga"], ["tnum", "liga"], ["smcp", "ss01", "tnum"]]

struct Tally { var asked = 0, equal = 0, looks = 0, counted = 0, sets = 0, meanings = 0, shapes = 0, wrong = 0, resolved = 0, resolvedShapes = 0, again = 0 }
var tallies: [String: Tally] = [:]
var shown = 0

print("SYSTEM \(ProcessInfo.processInfo.operatingSystemVersionString)")
for (base, plain) in bases {
    for (design, system) in designs {
        for list in tags {
            let font = featured(designed(plain, system), list)
            let count = list.isEmpty ? "no features" : list.count == 1 ? "one tag" : "more tags"
            let kind = (base.hasPrefix("digits") ? "digits, " : "others, ") + count
            var tally = tallies[kind] ?? Tally()
            tally.asked += 1
            defer { tallies[kind] = tally }
            guard let other = made(attributes(font)) else { print("NOT MADE \(base) \(design) \(list)"); continue }
            let mine = features(font), its = features(other)
            let sameLook = look(font, mine) == look(other, its), sameShape = sameShapes(font, other)
            if CFEqual(font as CTFont, other as CTFont) { tally.equal += 1 }
            if sameLook { tally.looks += 1 }
            if look(font, NSCountedSet(array: mine)) == look(other, NSCountedSet(array: its)) { tally.counted += 1 }
            if look(font, NSSet(array: mine)) == look(other, NSSet(array: its)) { tally.sets += 1 }
            if look(font, meaning(font)) == look(other, meaning(other)) { tally.meanings += 1 }
            if sameShape { tally.shapes += 1 }
            if sameLook && !sameShape { tally.wrong += 1 }
            if let again = made(attributes(other)), look(again, features(again)) == look(other, its) { tally.again += 1 }
            var fixed = attributes(font)
            if !mine.isEmpty { fixed[settingsKey] = mine }
            if let third = made(fixed) {
                if look(third, features(third)) == look(font, mine) { tally.resolved += 1 }
                if sameShapes(font, third) { tally.resolvedShapes += 1 }
            }
            if !sameLook && shown < 16 {
                shown += 1
                let line = "OTHER \(base) | \(design) | \(list): mine \(mine) | its \(its) | attributes \(attributes(font)[settingsKey] ?? "none") | names \(font.fontName) \(other.fontName) | same letters \(sameShape)"
                print(line.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "  ", with: ""))
            }
        }
    }
}
for kind in tallies.keys.sorted() {
    let t = tallies[kind]!
    print("SUMMARY \(kind): \(t.asked) fonts; CFEqual \(t.equal), same look \(t.looks), with features as a counted set \(t.counted), as a set \(t.sets), by their meaning \(t.meanings); same letters \(t.shapes), same look but other letters \(t.wrong); with the resolved features in the description: same look \(t.resolved), same letters \(t.resolvedShapes); made twice stays the same \(t.again)")
}
