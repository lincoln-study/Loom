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

    var described: [UInt8]? {
        guard let data = try? PropertyListSerialization.data(fromPropertyList: native.fontDescriptor.fontAttributes, format: .binary, options: 0),
              let fields = (try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)) as? NSDictionary else { return nil }
        let made = CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil)
        return made == self || made.look == look ? Array(data) : nil
    }

    var look: NSArray {
        let matrix = CTFontGetMatrix(self)
        return [fontName, [pointSize, lineAscent, lineDescent, leading, capHeight, xHeight], [matrix.a, matrix.b, matrix.c, matrix.d, matrix.tx, matrix.ty],
                CTFontCopyVariation(self) ?? [:] as CFDictionary, CTFontCopyFeatureSettings(self) ?? [] as CFArray]
    }
}

func made(_ bytes: [UInt8]) -> LoomFont? {
    guard let fields = (try? PropertyListSerialization.propertyList(from: Data(bytes), options: [], format: nil)) as? NSDictionary else { return nil }
    return CTFontCreateWithFontDescriptor(CTFontDescriptorCreateWithAttributes(fields as CFDictionary), 0, nil)
}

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

var fonts: [(kind: String, name: String, font: LoomFont)] = []
func add(_ kind: String, _ name: String, _ font: NSFont?) {
    if let font { fonts.append((kind, name, font as LoomFont)) } else { print("NOT MADE \(kind) \(name)") }
}
for size in sizes {
    for (name, weight) in weights {
        let label = "\(name) \(size)"
        let system = NSFont.systemFont(ofSize: size, weight: weight)
        let monospaced = NSFont.monospacedSystemFont(ofSize: size, weight: weight)
        add("system", label, system)
        add("digits", label, NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight))
        add("monospaced", label, monospaced)
        add("monospaced italic", label, italic(monospaced))
        add("rounded", label, designed(system, .rounded))
        add("rounded italic", label, designed(system, .rounded).flatMap(italic))
        add("rounded features", label, designed(system, .rounded).flatMap { featured($0, ["ss01"]) })
        add("serif", label, designed(system, .serif))
        add("serif italic", label, designed(system, .serif).flatMap(italic))
        add("italic", label, italic(system))
        add("features", label, featured(system, ["cv09", "tnum"]))
    }
    for name in ["Menlo-Regular", "Menlo-Bold", "HelveticaNeue", "HelveticaNeue-Medium", "Courier", "Georgia-Italic", "TimesNewRomanPSMT", "ArialMT", "AvenirNext-DemiBold", "AppleColorEmoji", "Skia-Regular", "ComicSansMS"] {
        let font = NSFont(name: name, size: size)
        add("named", "\(name) \(size)", font)
        add("named italic", "\(name) \(size)", font.flatMap(italic))
        add("named features", "\(name) \(size)", font.flatMap { featured($0, ["tnum"]) })
    }
}

print("SYSTEM \(ProcessInfo.processInfo.operatingSystemVersionString)")

func width(_ text: String, _ font: CTFont) -> Double {
    CTLineGetTypographicBounds(CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font])), nil, nil, nil)
}

struct Tally { var asked = 0, refused = 0, unequal = 0, looks = 0, descriptors = 0, first = 0.0, second = 0.0, itself = 0.0, shown = 0 }
var tallies: [String: Tally] = [:]
for (kind, name, font) in fonts {
    var tally = tallies[kind] ?? Tally()
    tally.asked += 1
    guard let bytes = font.described, let other = made(bytes) else {
        tally.refused += 1
        if tally.shown < 3 { print("REFUSED \(kind) \(name) \(font.fontName): \(font.native.fontDescriptor.fontAttributes)".replacingOccurrences(of: "\n", with: " ")); tally.shown += 1 }
        tallies[kind] = tally
        continue
    }
    if other != font { tally.unequal += 1 }
    if other.look != font.look {
        tally.looks += 1
        if tally.shown < 3 { print("LOOK \(kind) \(name): \(font.look) / \(other.look)".replacingOccurrences(of: "\n", with: " ")); tally.shown += 1 }
    }
    if other.native.fontDescriptor != font.native.fontDescriptor { tally.descriptors += 1 }
    for text in texts {
        let (one, two) = (width(text, font), width(text, other))
        let (again, twice) = (width(text, font), width(text, other))
        tally.first = max(tally.first, abs(one - two))
        tally.second = max(tally.second, abs(again - twice))
        tally.itself = max(tally.itself, abs(one - again), abs(two - twice))
    }
    tallies[kind] = tally
}
for kind in tallies.keys.sorted() {
    let t = tallies[kind]!
    print("SUMMARY \(kind): \(t.asked) fonts, \(t.refused) refused, \(t.unequal) not CFEqual, \(t.looks) other look, \(t.descriptors) other descriptor; widths differ at most \(t.first) the first time, \(t.second) the second time, one font against itself \(t.itself)")
}

func tell(_ name: String, _ font: LoomFont?) {
    guard let font else { print("SPECIAL \(name): not made"); return }
    let bytes = font.described
    let other = bytes.flatMap(made)
    let most = other.map { other in texts.map { abs(width($0, font) - width($0, other)) }.max() ?? 0 } ?? 0
    print("SPECIAL \(name) \(font.fontName): \(bytes == nil ? "refused" : "described in \(bytes!.count) bytes, widths differ at most \(most)")")
}

let plain = NSFont.systemFont(ofSize: 13)
var slant = CGAffineTransform(a: 1, b: 0, c: 0.25, d: 1, tx: 0, ty: 0)
tell("matrix by name", CTFontCreateWithName("HelveticaNeue" as CFString, 13, &slant))
tell("matrix by descriptor", CTFontCreateWithFontDescriptor(plain.fontDescriptor as CTFontDescriptor, 13, &slant))
tell("matrix of AppKit", NSFont(descriptor: plain.fontDescriptor.withMatrix(AffineTransform(scaleByX: 13, byY: 20)), size: 0).map { $0 as LoomFont })
tell("variation", NSFont(descriptor: NSFontDescriptor(fontAttributes: [.name: "Skia-Regular", .variation: [2003265652: 2.5]]), size: 13).map { $0 as LoomFont })
tell("cascade", NSFont(descriptor: plain.fontDescriptor.addingAttributes([.cascadeList: [NSFontDescriptor(name: "Courier", size: 13)]]), size: 13).map { $0 as LoomFont })
tell("user font", NSFont.userFont(ofSize: 13).map { $0 as LoomFont })
tell("label font", NSFont.labelFont(ofSize: 13) as LoomFont)
tell("menu bar font", NSFont.menuBarFont(ofSize: 13) as LoomFont)
tell("user fixed pitch", NSFont.userFixedPitchFont(ofSize: 13).map { $0 as LoomFont })
tell("size of half a point less", NSFont.systemFont(ofSize: 12.499999) as LoomFont)

let folder = "/System/Library/Fonts/Supplemental/"
for file in ["Comic Sans MS.ttf", "Georgia.ttf", "Skia.ttf"] {
    guard let data = NSData(contentsOfFile: folder + file) else { print("SPECIAL \(file): no file"); continue }
    tell("from memory, \(file)", CTFontManagerCreateFontDescriptorFromData(data as CFData).map { CTFontCreateWithFontDescriptor($0, 13, nil) })
    if let provider = CGDataProvider(data: data as CFData), let outlines = CGFont(provider) { tell("from outlines, \(file)", CTFontCreateWithGraphicsFont(outlines, 13, nil, nil)) }
}
if let data = NSMutableData(contentsOfFile: folder + "Comic Sans MS.ttf") {
    func rename(_ from: [UInt8], _ to: [UInt8]) {
        var at = NSRange(location: 0, length: data.length)
        while true {
            let found = data.range(of: Data(from), options: [], in: at)
            guard found.location != NSNotFound else { return }
            data.replaceBytes(in: found, withBytes: to)
            at = NSRange(location: NSMaxRange(found), length: data.length - NSMaxRange(found))
        }
    }
    func wide(_ text: String) -> [UInt8] { text.utf8.flatMap { [0, $0] } }
    rename(Array("ComicSansMS".utf8), Array("ComixSansMS".utf8))
    rename(wide("ComicSansMS"), wide("ComixSansMS"))
    rename(Array("Comic Sans MS".utf8), Array("Comix Sans MS".utf8))
    rename(wide("Comic Sans MS"), wide("Comix Sans MS"))
    tell("from memory, a name nobody has", CTFontManagerCreateFontDescriptorFromData((data as NSData) as CFData).map { CTFontCreateWithFontDescriptor($0, 13, nil) })
}

func time(_ name: String, _ count: Int = 2000, _ work: (Int) -> Void) {
    work(0)
    let start = DispatchTime.now().uptimeNanoseconds
    for index in 0 ..< count { work(index) }
    print("TIME \(name): \((DispatchTime.now().uptimeNanoseconds - start) / UInt64(count)) ns")
}
for (name, font) in [("system", NSFont.systemFont(ofSize: 13, weight: .medium)), ("rounded", designed(NSFont.systemFont(ofSize: 13, weight: .medium), .rounded)!), ("Menlo", NSFont(name: "Menlo-Regular", size: 13)!)] {
    let font = font as LoomFont, bytes = font.described ?? []
    time("described, \(name)") { _ in _ = font.described }
    time("made from the description, \(name)") { _ in _ = made(bytes) }
    time("look, \(name)") { _ in _ = font.look }
    time("line of a new text, \(name)") { _ = width("Message \($0)", font) }
}
