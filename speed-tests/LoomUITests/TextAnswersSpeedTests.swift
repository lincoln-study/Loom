#if canImport(AppKit) && canImport(CoreText)
import AppKit
import LoomApp
import XCTest
@testable import LoomCompiler
@testable import LoomCore
@_spi(LoomDesktop) @_spi(LoomTools) @testable import LoomUI

private final class Opened: PageEvents {
    var page: Page?

    func action(_ page: Page, name: String, arguments: [Value]) {}
    func call(_ page: Page, request: Request, library: String, function: String, arguments: [Value]) {}
}

final class TextAnswersSpeedTests: XCTestCase {
    private let calls: [(name: String, call: String)] = [
        ("nothing", "count(\"Message \" + str(base + i))"),
        ("text.size of one line", "text.size(\"Message \" + str(base + i), 13)[0]"),
        ("text.measure of one line, medium", "text.measure(\"Message \" + str(base + i), [\"size\": 13, \"weight\": \"medium\"])[0]"),
        ("text.measure of two lines", "text.measure(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120, 2)[0]"),
        ("text.size of three spans", "text.size([[\"text\": \"Message \"], [\"text\": str(base + i), \"weight\": \"bold\"], [\"text\": \" today\"]], 13)[0]"),
        ("text.clusters of a number", "count(text.clusters(\"1\" + str(base + i), [\"size\": 20, \"weight\": \"semibold\", \"digits\": true], nil, 1))"),
        ("text.clusters of a sentence", "count(text.clusters(\"Message \" + str(base + i) + \" moved to the station\", 15))"),
        ("text.lines of a sentence", "count(text.lines(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120))"),
        ("text.frames of a sentence", "count(text.frames(\"Message \" + str(base + i) + \" moved to the station near the bridge\", 13, 120))"),
        ("text.ink of a word", "(text.ink(\"A\" + str(base + i), 13) ?? [0, 0, 0, 0])[2]"),
        ("text.ink of a word on a screen", "(text.ink(\"A\" + str(base + i), 13, 2) ?? [0, 0, 0, 0])[2]"),
        ("text.font", "text.font([\"size\": 10 + i % 10]).ascender + base * 0"),
        ("text.drawingSize", "text.drawingSize(\"Message \" + str(base + i), 13)[0]"),
    ]

    private let rows = """
    import text
    state rows = []
    VStack(spacing: 0) {
        for row in slice(rows, 0, 60) key row.id {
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
    """

    private func middle(_ runs: Int, _ work: (Int) -> Void) -> Double {
        let times = (0 ..< runs).map { run -> Double in
            let start = DispatchTime.now().uptimeNanoseconds
            work(run)
            return Double(DispatchTime.now().uptimeNanoseconds - start)
        }.sorted()
        return times[runs / 2]
    }

    private func open(_ source: String, _ state: [String: Value] = [:]) throws -> LoomMacPageView {
        try open(Document(data: LoomCompiler.compile(source, trust: .app).encoded()), state)
    }

    private func open(_ document: Document, _ state: [String: Value]) throws -> LoomMacPageView {
        let opened = Opened(), context = LoomUIContext(theme: .light, localize: { $0 })
        var made: LoomMacPageView?
        let destination = Destination { page, _, values, _ in
            let view = LoomMacPageView(page: page, document: document, context: context, values: values, frame: CGRect(x: 0, y: 0, width: 400, height: 800), images: nil, media: nil, layers: nil, source: nil, trust: .app, texts: nil, usesContextInk: false)
            try page.attach(view.session) { [weak view] in view?.apply($0, context: context) }
            made = view
        }
        opened.page = try Page("test", destination, state, .init(direction: .leftToRight, reducedMotion: false), opened)
        let view = try XCTUnwrap(made)
        view.companions[ObjectIdentifier(Opened.self)] = opened
        view.session.activateSources()
        view.updateNow()
        return view
    }

    private func texts(_ view: LoomMacPageView) -> [String] {
        var found: [String] = []
        _ = view.automationElements(keeping: { _ in nil }) { found.append($1.style.text) }
        return found.filter { !$0.isEmpty }
    }

    func testTimesOfQuestions() throws {
        var nothing = (first: 0.0, again: 0.0)
        for (name, call) in calls {
            let view = try open("import text\nstate tick = 0\nstate base = 1000\nfunc asked(i) = \(call)\nVStack { Text(str(sum(range(100), i => asked(i) + tick * 0))).id(\"out\") }")
            let before = texts(view)
            let first = middle(31) { view.session.set("base", .int(2000 + $0 * 100)); view.updateNow() }
            let after = texts(view)
            let again = middle(61) { view.session.set("tick", .int($0 + 1)); view.updateNow() }
            if name == "nothing" { nothing = (first, again) }
            print("SPEED \(name), first time: \(Int((first - nothing.first) / 100)) ns")
            print("SPEED \(name), again: \(Int((again - nothing.again) / 100)) ns")
            print("ANSWERS \(name): \(before) then \(after)")
        }
    }

    func testTimesOfAPage() throws {
        func list(_ round: Int) -> Value {
            .list((0 ..< 60).map { row in
                let n = round * 60 + row
                return ["id": .int(row), "name": .string("Person \(n)"), "text": .string("The meeting \(n) moved to the station near the bridge, so please bring photos"), "time": .string("\(n % 24):\(10 + n % 50)")]
            })
        }
        let document = try Document(data: LoomCompiler.compile(rows, trust: .app).encoded())
        let opened = middle(25) { _ = try? self.open(document, ["rows": list($0)]) }
        print("SPEED a page of 60 rows, opening: \(Int(opened / 1000)) microseconds")
        let view = try open(rows, ["rows": list(0)])
        let changed = middle(41) { view.session.set("rows", list($0 + 30)); view.updateNow() }
        print("SPEED a page of 60 rows, other rows: \(Int(changed / 1000)) microseconds")
        print("ANSWERS a page: \(texts(view).suffix(6))")
    }
}
#endif
