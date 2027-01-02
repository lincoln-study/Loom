#if canImport(AppKit) && canImport(CoreText)
import AppKit
import LoomApp
import XCTest
@testable import LoomCompiler
@testable import LoomCore
@_spi(LoomDesktop) @_spi(LoomTools) @testable import LoomUI

final class TextAnswersSpeedTests: XCTestCase {
    private let sentence = "The meeting moved to the station near the bridge, so please bring photos. "

    private func middle(_ runs: Int, _ work: (Int) -> Void) -> Double {
        let times = (0 ..< runs).map { run -> Double in
            let start = DispatchTime.now().uptimeNanoseconds
            work(run)
            return Double(DispatchTime.now().uptimeNanoseconds - start)
        }.sorted()
        return times[runs / 2]
    }

    private func mounted(_ document: Document, _ state: [String: Value]) throws -> LoomMacPageView {
        let context = LoomUIContext(theme: .light, localize: { $0 })
        var made: LoomMacPageView?
        let destination = Destination { page, _, values, _ in
            let view = LoomMacPageView(page: page, document: document, context: context, values: values, frame: CGRect(x: 0, y: 0, width: 400, height: 800), images: nil, media: nil, layers: nil, source: nil, trust: .app, texts: nil, usesContextInk: false)
            try page.attach(view.session) { [weak view] in view?.apply($0, context: context) }
            made = view
        }
        let page = try Page("test", destination, state, LoomApplicationPage.currentEnvironment, nil)
        let view = try XCTUnwrap(made)
        view.ownedPage = page
        view.session.activateSources()
        view.apply(LoomApplicationPage.currentEnvironment, context: nil)
        view.updateNow()
        return view
    }

    private func compiled(_ source: String) throws -> Document {
        try Document(data: LoomCompiler.compile(source, trust: .app).encoded())
    }

    private func shown(_ view: LoomMacPageView) -> [String] {
        var found: [String] = []
        _ = view.automationElements(keeping: { _ in nil }) { found.append($1.style.text) }
        return found.filter { !$0.isEmpty }
    }

    private func times(_ name: String, _ call: String, count: Int, first: Int, again: Int, long: String = "") throws -> (first: Double, again: Double) {
        let source = """
        import text
        state tick = 0
        state base = 1000
        state long = ""
        func asked(i) = \(call)
        VStack { Text(str(sum(range(\(count)), i => asked(i) + tick * 0))).id("out") }
        """
        let view = try mounted(compiled(source), ["long": .string(long)])
        let before = shown(view)
        let fresh = middle(first) { view.session.set("base", .int(2000 + $0 * 100)); view.updateNow() }
        let after = shown(view)
        let known = middle(again) { view.session.set("tick", .int($0 + 1)); view.updateNow() }
        print("ANSWERS \(name): \(before) then \(after), again \(shown(view))")
        return (fresh / Double(count), known / Double(count))
    }

    private func report(_ name: String, _ call: String, count: Int, first: Int, again: Int, long: String = "", less: (first: Double, again: Double) = (0, 0)) throws {
        let time = try times(name, call, count: count, first: first, again: again, long: long)
        print("SPEED \(name), first time: \(Int(time.first - less.first)) ns")
        print("SPEED \(name), again: \(Int(time.again - less.again)) ns")
    }

    func testAQuestionAboutALine() throws {
        let nothing = try times("nothing", "count(\"Message \" + str(base + i))", count: 100, first: 31, again: 61)
        print("SPEED nothing, first time: \(Int(nothing.first)) ns")
        print("SPEED nothing, again: \(Int(nothing.again)) ns")
        let calls: [(name: String, call: String)] = [
            ("text.size of a line", "text.size(\"Message \" + str(base + i), 13)[0]"),
            ("text.measure of a line, medium", "text.measure(\"Message \" + str(base + i), [\"size\": 13, \"weight\": \"medium\"])[0]"),
            ("text.measure of two lines", "text.measure(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120, 2)[0]"),
            ("text.size of three spans", "text.size([[\"text\": \"Message \"], [\"text\": str(base + i), \"weight\": \"bold\"], [\"text\": \" today\"]], 13)[0]"),
            ("text.clusters of a number", "count(text.clusters(\"1\" + str(base + i), [\"size\": 20, \"weight\": \"semibold\", \"digits\": true], null, 1))"),
            ("text.clusters of a sentence", "count(text.clusters(\"Message \" + str(base + i) + \" moved to the station\", 15))"),
            ("text.lines of a sentence", "count(text.lines(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120))"),
            ("text.frames of a sentence", "count(text.frames(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120))"),
            ("text.ink of a word", "(text.ink(\"A\" + str(base + i), 13) ?? [0, 0, 0, 0])[2]"),
            ("text.ink of a word on a screen", "(text.ink(\"A\" + str(base + i), 13, 2) ?? [0, 0, 0, 0])[2]"),
            ("text.drawingSize of a line", "text.drawingSize(\"Message \" + str(base + i), 13)[0]"),
            ("text.size in a new font", "text.size(\"Message\", 13 + (base + i) / 1000000)[0]"),
        ]
        for (name, call) in calls { try report(name, call, count: 100, first: 31, again: 61, less: nothing) }
    }

    func testAQuestionAboutALongText() throws {
        for (letters, count) in [(2000, 4), (10000, 2)] {
            let long = String(String(repeating: sentence, count: letters / sentence.count + 1).prefix(letters))
            for name in ["lines", "size", "clusters"] {
                try report("text.\(name) of \(letters) letters", "count(text.\(name)(str(base + i) + \" \" + long, 13, 320))", count: count, first: 21, again: 21, long: long)
            }
        }
    }

    private func list(_ round: Int) -> Value {
        .list((0 ..< 200).map { row -> Value in
            let n = round * 200 + row
            return ["id": .int(row), "name": .string("Person \(n)"), "text": .string("The meeting \(n) moved to the station near the bridge, so please bring photos"), "time": .string("\(n % 24):\(10 + n % 50)")]
        })
    }

    func testAPageThatAsksAboutTwoHundredTexts() throws {
        let document = try compiled("""
        import text
        state rows = []
        state tick = 0
        VStack { Text(str(sum(slice(rows, 0, 200), row => text.measure(row.text, 13, 240)[1] + tick * 0))).id("out") }
        """)
        let view = try mounted(document, ["rows": list(0)])
        let before = shown(view)
        let first = middle(31) { view.session.set("rows", list($0 + 1)); view.updateNow() }
        let known = middle(61) { view.session.set("tick", .int($0 + 1)); view.updateNow() }
        print("ANSWERS 200 texts at once: \(before) then \(shown(view))")
        print("SPEED 200 texts at once, first time: \(Int(first / 1000)) microseconds")
        print("SPEED 200 texts at once, again: \(Int(known / 1000)) microseconds")
    }

    func testAPageOfTwoHundredRows() throws {
        let document = try compiled("""
        import text
        state rows = []
        VStack(spacing: 0) {
            for row in slice(rows, 0, 200) key row.id {
                let width = text.measure(row.time, ["size": 11])[0]
                HStack(spacing: 8) {
                    Circle().frame(width: 40, height: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.name).font(size: 13, weight: .medium).lineLimit(1)
                        Text(row.text).font(size: 13).lineLimit(2)
                    }
                    Spacer()
                    Text(row.time).font(size: 11).frame(width: width)
                }.frame(width: 320)
            }
        }
        """)
        let opened = middle(15) { _ = try? mounted(document, ["rows": list($0)]) }
        print("SPEED a page of 200 rows, opening: \(Int(opened / 1000)) microseconds")
        let view = try mounted(document, ["rows": list(20)])
        let changed = middle(31) { view.session.set("rows", list($0 + 30)); view.updateNow() }
        print("SPEED a page of 200 rows, other rows: \(Int(changed / 1000)) microseconds")
        print("ANSWERS a page: \(shown(view).suffix(6))")
    }
}
#endif
