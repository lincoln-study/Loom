#if canImport(AppKit) && canImport(CoreText)
import XCTest
@testable import LoomCore

final class AnswerFonts: LoomEnvironment, LoomTextFontProvider {
    let loomTextStyles = ["title", "code", "small"]
    var textFontsKey: Int? { 7 }

    func localized(_ key: String) -> String { key }

    func loomTextFont(style: String, weight: String?, size: CGFloat?) -> LoomFont? {
        switch style {
        case "title": return LoomFont.named("Georgia", size: size ?? 17)
        case "code": return LoomFont.monospacedSystemFont(ofSize: size ?? 12, weight: LoomFontWeight(named: weight ?? "regular"))
        case "small": return LoomFont.systemFont(ofSize: size ?? 10, weight: LoomFontWeight(named: weight ?? "medium"))
        default: return nil
        }
    }
}

private struct Gap {
    var asked = 0, different = 0, worst = 0.0, shown = 0
    var kinds: [String: Int] = [:]
}

class TextAnswersTestCase: XCTestCase {
    static let sentence = "The meeting moved to the station near the bridge, so please bring photos and coffee for everyone. "

    static let words: [Value] = [
        .null, "", " ", "  ", "a", "ill", "Hello", "Telegram Desktop", "office affluent fi fl ffi", "word   ", "   word", "a\tb\tc", "AVAWA To. Ty",
        12, -5, 8.5, 0.1, true, "12:34", "1,234,567.89 \u{20ac}",
        "one\ntwo", "\n", "a\n", "\na", "a\n\nb", "one line\nand a much longer second line that has to wrap\nthree\n", "a\r\nb", "a\u{2028}b", "a\u{2029}b", "a\u{0b}b", "a\u{85}b",
        "caf\u{e9}", "cafe\u{301}", "e\u{301}\u{301}\u{302} x", "Z\u{351}\u{36b}a\u{306}lgo", "soft\u{ad}hyphen\u{ad}ation in a narrow place", "non\u{a0}breaking\u{a0}space and more", "zero\u{200b}width\u{200b}space", "\u{fffc} object",
    ]

    static let scripts: [Value] = [
        "Привет, мир и все остальные", "магісте\u{301}рська робо\u{301}та", "Съешь же ещё этих мягких французских булок, да выпей чаю",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 12", "abc \u{5e9}\u{5dc}\u{5d5}\u{5dd} 12 def", "\u{5e9}\u{5dc}\u{5d5}\u{5dd} abc, \u{5e2}\u{5d5}\u{5dc}\u{5dd} (12)!", "مرحبا بالعالم", "مرحبا بالعالم كيف حالك اليوم يا صديقي العزيز", "Hello مرحبا 123 world", "\u{200f}abc", "\u{202e}abc\u{202c} d",
        "👨‍👩‍👧 family", "👍🏽 ok", "🇺🇦🇬🇧🇪🇺", "1️⃣2️⃣", "❤️ and ❤︎", "😀😀😀😀😀😀😀😀", "a👍b👍c", "\u{200d}", "🏳️‍🌈",
        "你好世界，你好吗？今天天气很好。", "こんにちは、世界。「テスト」です。", "안녕하세요 세계", "สวัสดีชาวโลก ยินดีต้อนรับ", "नमस्ते दुनिया क्षि", "தமிழ் மொழி", "မြန်မာဘာသာ", "ಕನ್ನಡ ಭಾಷೆ",
    ]

    static let long: [Value] = [
        .string(String(sentence.prefix(127))), .string(String((sentence + sentence).prefix(127))), .string(String((sentence + sentence).prefix(128))), .string(String((sentence + sentence).prefix(129))),
        .string(String(repeating: sentence, count: 4)), .string(String(repeating: "Supercalifragilistic", count: 8)), .string("https://example.com/a/very/long/path?with=query&and=more-words_and-some/segments#fragment-of-the-page and then text " + sentence),
        .string(String(repeating: "Встреча перенесена на станцию у моста, поэтому возьмите фотографии и кофе. ", count: 3)), .string(String(repeating: "مرحبا بالعالم كيف حالك اليوم ", count: 6)), .string(String(repeating: "你好世界，你好吗？", count: 20)),
        .string(String(repeating: "first line of it\nsecond one is a bit longer than that\n", count: 6)),
    ]

    static let spans: [Value] = [
        [], [["text": ""]], [["text": "12"], ["text": ".50", "size": 9]], [["text": "12"], ["text": " files", "size": 20]], ["plain", ["text": " styled", "style": "title"]], [["text": "caf\u{e9}"]], [["text": "cafe"], ["text": "\u{301} split"]],
        [["text": "AV"], ["text": "AV"]], [["text": "AV", "weight": "regular"], ["text": "AV", "weight": "bold"], ["text": "AV", "weight": "bold"]], [["text": "one "], ["text": ""], ["text": "two\nthree "], ["text": "four", "kern": 3]],
        [["text": 12], " files and ", ["text": "code()", "monospaced": true], ["text": " \u{5e9}\u{5dc}\u{5d5}\u{5dd}", "size": 20]], [["text": "👨‍👩‍👧"], ["text": " family", "digits": true]], [["text": "x", "name": "Menlo-Regular"], ["text": "y", "name": "Georgia", "size": 30]],
        .list((0 ..< 40).map { ["text": .string("word\($0) "), "weight": .string($0 % 2 == 0 ? "regular" : "bold")] }), .list((0 ..< 513).map { _ in ["text": "a"] }),
        [["text": .string(String(repeating: sentence, count: 2))], ["text": .string(sentence), "size": 15]],
    ]

    static let sizes: [Value] = [.null, 13, 11.5, 0, -4, .double(.nan), 300, "15", true]

    static let looks: [Value] = [
        ["size": 13], ["size": 15.25, "weight": "medium"], ["size": 13, "weight": "bold"], ["size": 20, "weight": "semibold"], ["weight": "light"], ["size": 13, "weight": 700], ["size": 13, "kern": 0], ["size": 13, "kern": 2], ["size": 13, "kern": -0.4], ["size": 13, "kern": .double(.nan)],
        ["size": 13, "digits": true], ["size": 13, "digits": true, "weight": "medium"], ["size": 13, "monospaced": true], ["size": 13, "monospaced": true, "weight": "bold"], ["size": 13, "design": "rounded"], ["size": 13, "design": "serif"], ["size": 13, "design": "monospaced"], ["size": 13, "design": "default"], ["size": 13, "design": "app"],
        ["size": 13, "features": "tnum"], ["size": 13, "features": ["tnum", "ss01"]], ["size": 13, "digits": true, "features": ["tnum", "ss01"]], ["size": 15, "weight": "medium", "features": ["ss01", "cv05", "tnum"]], ["size": 13, "features": ["bad tag"]], ["size": 13, "name": "Menlo-Regular"], ["size": 13, "name": "Georgia"], ["size": 16, "name": "Helvetica-Bold"], ["size": 13, "name": "NoSuchFontAtAll"], ["size": 13, "name": "Courier"],
        ["style": "title"], ["style": "title", "size": 13], ["style": "code", "weight": "bold"], ["style": "small"], ["style": "body"], ["style": "", "size": 13],
        ["size": 13, "truncation": "middle"], ["size": 13, "truncation": "start"], ["size": 13, "truncation": "end", "kern": 1], ["style": "title", "truncation": "middle"],
    ]

    static let rooms: [[Value]] = [[], [60], [60, 1], [120.5, 2]], otherRooms: [[Value]] = [[.null, 1], [300, 3], [1], [24, 1]]
    static let fewLooks: [Value] = [13, ["size": 13, "weight": "bold", "truncation": "middle"], ["size": 13, "kern": 2], ["size": 13, "truncation": "start"], ["style": "title"], ["size": 13, "monospaced": true]]

    let fonts = AnswerFonts()

    override func tearDown() {
        LoomTextMeasure.setHostFont(nil)
        super.tearDown()
    }

    func rust(_ name: String, _ args: [Value], _ fonts: LoomEnvironment?) -> Value {
        var work = 0
        return VM.eval([], index: 0, slots: [], locals: args, functions: [.string(name)], env: fonts, work: &work)
    }

    private func gap(_ a: Value, _ b: Value, _ path: String = "") -> (size: Double, path: String) {
        switch (a, b) {
        case let (.list(x), .list(y)):
            guard x.count == y.count else { return (.infinity, path + "count") }
            return x.indices.map { gap(x[$0], y[$0], path + (x.count > 4 ? "[]" : "[\($0)]")) }.max { $0.size < $1.size } ?? (0, "")
        case let (.record(x), .record(y)):
            guard Set(x.keys) == Set(y.keys) else { return (.infinity, path + "keys") }
            return x.keys.map { gap(x[$0] ?? .null, y[$0] ?? .null, path + "." + $0) }.max { $0.size < $1.size } ?? (0, "")
        case let (.double(x), .double(y)): return x == y ? (0, "") : (abs(x - y), path)
        default: return a == b ? (0, "") : (.infinity, path + " " + kind(a) + "/" + kind(b))
        }
    }

    private func kind(_ value: Value) -> String {
        switch value {
        case .null: return "null"
        case .bool: return "bool"
        case .int: return "int"
        case .double: return "double"
        case .string: return "string"
        case .list: return "list"
        case .record: return "record"
        case .spans: return "spans"
        }
    }

    private func short(_ value: Value) -> String {
        let text = "\(value)".replacingOccurrences(of: "\n", with: "\\n")
        return text.count > 420 ? String(text.prefix(420)) + "…(\(text.count))" : text
    }

    func compare(_ name: String, _ sources: [Value], _ fonts: [Value], rooms: [[Value]], provider: LoomEnvironment? = nil, note: String = "") {
        var found = Gap()
        let start = Date()
        for source in sources {
            for font in fonts {
                for room in rooms {
                    let args = name == "text.font" ? [font] : [source, font] + room
                    let old = LoomTextMeasure.query(name, args, environment: provider), new = rust(name, args, provider)
                    found.asked += 1
                    let (size, path) = gap(old, new)
                    guard size > 0 else { continue }
                    found.different += 1
                    found.kinds[path, default: 0] += 1
                    if size.isFinite { found.worst = max(found.worst, size) }
                    guard found.kinds[path, default: 0] <= 12, found.shown < 150 else { continue }
                    found.shown += 1
                    print("DIFF \(name)\(note) at \(path) by \(size): \(short(.list(args))) | swift \(short(old)) | rust \(short(new))")
                }
            }
        }
        print("SUMMARY \(name)\(note): \(found.asked) asked, \(found.different) differ, worst number \(found.worst), \(Int(Date().timeIntervalSince(start))) s, \(found.kinds.sorted { $0.value > $1.value }.prefix(12).map { "\($0.key) x\($0.value)" })")
    }

    func withHostFonts(_ work: () -> Void) {
        LoomTextMeasure.setHostFont({ LoomFont.named($1 >= .semibold ? "Georgia-Bold" : "Georgia", size: $0) ?? .systemFont(ofSize: $0) }, digits: { LoomFont.monospacedDigitSystemFont(ofSize: $0 + 1, weight: $1) })
        work()
        LoomTextMeasure.setHostFont(nil)
    }
}

final class TextAnswersOfSizesTests: TextAnswersTestCase {
    func testTheAnswersComeFromRust() throws {
        for (name, args) in [("text.size", ["poison", 13]), ("text.measure", ["poison", 13]), ("text.clusters", ["poison", 13]), ("text.lines", ["poison", 13]), ("text.frames", ["poison", 13]), ("text.ink", ["poison", 13]), ("text.font", [13])] as [(String, [Value])] {
            LoomTextMeasure.details.keep(.int(-7), for: try XCTUnwrap(TextDetails.Question(name, args)))
            print("SOURCE \(name): \(rust(name, args, nil) == .int(-7) ? "swift" : "rust")")
        }
    }

    func testSizes() {
        for name in ["text.size", "text.measure", "text.frames"] {
            compare(name, Self.words + Self.scripts + Self.long, Self.sizes + Self.looks, rooms: Self.rooms, provider: fonts)
            compare(name, Self.words + Self.scripts + Self.long, Self.fewLooks, rooms: Self.otherRooms, provider: fonts, note: " in other rooms")
            compare(name, Self.spans, Self.sizes + Self.looks, rooms: Self.rooms, provider: fonts, note: " of spans")
            compare(name, Self.words + Self.scripts, Self.looks, rooms: [[], [60, 1]], note: " without a theme")
            withHostFonts { compare(name, Self.words + Self.scripts, Self.looks, rooms: [[], [60, 1]], provider: fonts, note: " with fonts of the app") }
        }
    }

    func testMarkdown() {
        let sources: [Value] = ["Needs [Telegram Premium](premium) **now**", "**bold**", "plain", "a ** b **", "**\u{1acf}x**", "**\u{cc7}x**", "**a\u{301}**b", "[l](u)", "**one\ntwo** three", .string(String(repeating: "some **bold words** and ", count: 9))]
        let looks: [Value] = ["bold", "medium", "links", "semibold", "", "rich"].flatMap { mode -> [Value] in [["size": 13, "markdown": .string(mode)], ["size": 13, "weight": "medium", "markdown": .string(mode), "truncation": "middle"]] }
        for name in ["text.size", "text.measure", "text.clusters"] { compare(name, sources, looks, rooms: Self.rooms, provider: fonts, note: " of markdown") }
    }
}

final class TextAnswersOfClustersTests: TextAnswersTestCase {
    func testClusters() {
        compare("text.clusters", Self.words + Self.scripts, Self.sizes + Self.looks, rooms: [[], [60, 1], [60]], provider: fonts)
        compare("text.clusters", Self.long, [13, ["size": 13, "weight": "bold"], ["size": 13, "kern": 2], ["size": 13, "truncation": "middle"], ["style": "title", "truncation": "start"]], rooms: [[], [120.5, 2], [300]], provider: fonts, note: " of long texts")
        compare("text.clusters", Self.spans, Self.sizes + [["size": 13, "truncation": "middle"], ["style": "title"], ["size": 13, "kern": 2]], rooms: [[], [60, 1], [60, 2]], provider: fonts, note: " of spans")
        withHostFonts { compare("text.clusters", Self.words + Self.scripts, [13, ["size": 13, "weight": "bold"], ["size": 13, "digits": true]], rooms: [[], [60, 1]], provider: fonts, note: " with fonts of the app") }
        compare("text.clusters", [.string(String(repeating: "abcdefghi ", count: 410))], [13], rooms: [[300], [300, 2]], note: " over the limit")
    }
}

final class TextAnswersOfLinesTests: TextAnswersTestCase {
    func testLines() {
        compare("text.lines", Self.words + Self.scripts + Self.long, Self.sizes + Self.looks, rooms: [[], [60], [120.5], [1]], provider: fonts)
        compare("text.lines", Self.spans, Self.sizes + Self.looks, rooms: [[], [60], [300]], provider: fonts, note: " of spans")
        compare("text.lines", [.string(String(repeating: "a", count: 16_384)), .string(String(repeating: "a", count: 16_385))], [13], rooms: [[], [300]], note: " at the limit")
    }

    func testInk() {
        compare("text.ink", Self.words + Self.scripts + Self.long, Self.sizes + Self.looks, rooms: [[]], provider: fonts)
        compare("text.ink", Self.words + Self.scripts, Self.sizes + Self.looks, rooms: [[1], [2], [3], [1.5], [0], [17], ["2"]], provider: fonts, note: " on a screen")
        compare("text.ink", Self.spans, Self.sizes, rooms: [[], [2]], provider: fonts, note: " of spans")
        compare("text.ink", [.string(String(repeating: "a", count: 1024)), .string(String(repeating: "a", count: 1025))], [13], rooms: [[], [2]], note: " at the limit")
    }

    func testFonts() {
        let weights = ["ultraLight", "thin", "light", "regular", "medium", "semibold", "bold", "heavy", "black"]
        let many: [Value] = [9, 10, 11, 12, 13, 14, 15, 17, 20, 28, 34, 48, 96].flatMap { (size: Double) -> [Value] in weights.map { weight -> Value in ["size": .double(size), "weight": .string(weight)] } }
        compare("text.font", [.null], Self.sizes + Self.looks + many, rooms: [[]], provider: fonts)
        withHostFonts { compare("text.font", [.null], Self.sizes + Self.looks + many, rooms: [[]], provider: fonts, note: " with fonts of the app") }
    }

    func testWhatIsStillAskedInSwift() {
        for name in ["text.drawingSize", "text.containerSize"] {
            var differ: [String: Int] = [:], shown = 0
            for source in Self.words + Self.scripts + Self.long {
                for font in Self.sizes + Self.looks {
                    let old = LoomTextMeasure.query(name, [source, font], environment: fonts)
                    guard let words = LoomTextMeasure.Question(name, [source, font])?.words(fonts) else { differ["no question", default: 0] += 1; continue }
                    let metrics = words.line.metrics
                    guard case let .list(sides) = old, sides.count == 2, let width = sides[0].asDouble, let height = sides[1].asDouble else { differ["no size", default: 0] += 1; continue }
                    let ascent = Double(metrics.ascent), descent = Double(metrics.descent), leading = Double(metrics.leading)
                    let rule = abs(width - Double(metrics.width)) < 0.001 ? (abs(height - (ascent + descent + leading)) < 0.001 ? "line" : abs(height - (ascent.rounded() + descent.rounded() + leading.rounded())) < 0.001 ? "rounded line" : "other height") : "other width"
                    differ[rule, default: 0] += 1
                    if rule.hasPrefix("other"), shown < 60 { shown += 1; print("INFO \(name) \(rule): \(source) \(font) gives \(width) \(height), the line \(metrics.width) \(ascent) \(descent) \(leading)") }
                }
            }
            print("SUMMARY \(name): \(differ)")
        }
        var counts = 0, directions = 0
        for source in Self.words + Self.scripts + Self.long {
            let text = source.text
            if LoomTextMeasure.glyphCount(text) != VM.library("text.glyphCount", [source]).asInt { counts += 1; print("INFO text.glyphCount \(source): \(LoomTextMeasure.glyphCount(text) ?? -1), rust \(VM.library("text.glyphCount", [source]))") }
            if .bool(LoomTextMeasure.rightToLeft(text)) != VM.library("text.rightToLeft", [source]) { directions += 1; print("INFO text.rightToLeft \(source): \(LoomTextMeasure.rightToLeft(text))") }
        }
        print("SUMMARY text.glyphCount \(counts) differ, text.rightToLeft \(directions) differ")
    }
}
#endif
