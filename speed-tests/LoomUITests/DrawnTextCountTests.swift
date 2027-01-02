import AppKit
import XCTest
import LoomApp
@testable import LoomCompiler
@testable import LoomCore
@_spi(LoomDesktop) @_spi(LoomTools) @testable import LoomUI

final class DrawnTextCountTests: XCTestCase {
    private static let page = """
    state marked = []
    state one = []
    state rich = []
    state rows = []
    state centred = []
    state room = 440
    ScrollView(anchor: .bottom) { VStack(spacing: 0) {
        if marked.count > 0 { VStack(alignment: .leading, spacing: 6) { Text(spans: marked).markdown(.rich).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
        if one.count > 0 { VStack(alignment: .leading, spacing: 6) { Text(spans: one).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
        for m in rich { VStack(alignment: .leading, spacing: 6) { Text(spans: m).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
        for m in rows { Text(spans: m).font(size: 13).color(.secondary).lineLimit(2).frame(width: room) }
        for m in centred { Text(m).font(size: 14).textAlign(.center).frame(width: room) }
    } }.fillWidth().fillHeight()
    """

    private struct Mode {
        let name: String
        var prepared = true, grown = true, before = true, short = true

        func start() {
            (BreakMemory.prepared, BreakMemory.take, BreakMemory.grown) = (prepared, true, grown)
            (BreakMemory.prefix, BreakMemory.tail, BreakMemory.before, BreakMemory.short) = (true, true, before, short)
        }
    }

    private static let modes = [
        Mode(name: "as now"),
        Mode(name: "as now again"),
        Mode(name: "no A label of a width", prepared: false),
        Mode(name: "no C grown label", grown: false),
        Mode(name: "no D for short texts", short: false),
        Mode(name: "no F lines of a width", before: false),
        Mode(name: "no A, C, D short", prepared: false, grown: false, short: false),
        Mode(name: "no A, C, D short, F", prepared: false, grown: false, before: false, short: false),
    ]

    private final class Window: NSWindow {
        override var backingScaleFactor: CGFloat { 2 }
    }

    private var windows: [NSWindow] = []

    private func open(_ state: [String: Value]) throws -> LoomMacPageView {
        let document = try LoomCompiler.compile(Self.page, trust: .app), context = LoomUIContext(theme: .light, localize: { $0 })
        var made: LoomMacPageView?
        let destination = Destination { page, _, values, _ in
            let view = LoomMacPageView(page: page, document: document, context: context, values: values, frame: CGRect(x: 0, y: 0, width: 760, height: 1_400), images: nil, trust: .app)
            try page.attach(view.session) { [weak view] in view?.apply($0, context: context) }
            made = view
        }
        let page = try Page("test", destination, state, LoomApplicationPage.currentEnvironment, nil)
        let view = try XCTUnwrap(made)
        view.ownedPage = page
        view.session.activateSources()
        view.apply(LoomApplicationPage.currentEnvironment, context: nil)
        let window = Window(contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = view
        windows.append(window)
        window.orderFrontRegardless()
        view.updateNow()
        CATransaction.flush()
        return view
    }

    private func close(_ view: LoomMacPageView) {
        view.ownedPage?.close()
        windows.removeAll { $0.contentView = nil; $0.close(); return true }
        CATransaction.flush()
    }

    private struct Random {
        var state: UInt64

        mutating func below(_ count: Int) -> Int {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return Int((state >> 33) % UInt64(count))
        }
    }

    private static let words = ["the", "meeting", "moved", "to", "Thursday", "so", "please", "check", "your", "calendar", "and", "bring", "photos", "from", "last", "weekend", "because", "everyone", "asked", "about", "that", "bridge", "near", "station", "where", "we", "found", "great", "coffee", "привет", "завтра", "в", "девять", "makemake", "extraordinarily", "long", "words", "wrap", "nicely", "عندما", "نلتقي", "🎉", "👍🏽", "日本語", "テスト", "ok", "yes", "maybe", "later", "tonight"]
    private static let cyrillic = ["завтра", "о", "дев'ятій", "зустріч", "біля", "старого", "мосту", "принесіть", "будь", "ласка", "фотографії", "та", "каву", "для", "всіх", "хто", "прийде", "раніше", "я", "вже", "бачив", "цей", "список", "але", "треба", "перевірити", "ще", "раз", "потім", "напишу", "у", "спільний", "чат", "якщо", "хтось", "не", "зможе", "дайте", "знати", "сьогодні", "ввечері", "дякую"]
    private static let english = ["the", "meeting", "moved", "to", "Thursday", "so", "please", "check", "your", "calendar", "and", "bring", "photos", "from", "last", "weekend", "because", "everyone", "asked", "about", "that", "bridge", "near", "station", "where", "we", "found", "great", "coffee"]

    private func sentence(_ random: inout Random, _ words: [String], length: Int) -> String {
        var text = ""
        while text.utf16.count < length { text += words[random.below(words.count)] + " " }
        return String(text.dropLast())
    }

    private func answer(_ random: inout Random) -> [[String: Value]] {
        (0 ..< 40).map { index in
            let text = (0 ..< 3 + random.below(13)).map { _ in Self.words[random.below(Self.words.count)] }.joined(separator: " ") + " "
            var span: [String: Value] = ["text": .string(text)]
            switch index % 7 {
            case 1: span["weight"] = .string("semibold")
            case 2: span["italic"] = .bool(true)
            case 3: span["code"] = .bool(true)
            case 4: span["link"] = .string("https://example.com/\(index)")
            case 5: span["strike"] = .bool(true)
            case 6: span["background"] = .string("accent@0.15")
            default: break
            }
            return span
        }
    }

    private func grown(_ random: inout Random) -> [Value] {
        var steps: [Value] = [], done: [Value] = [], length = 0
        for span in answer(&random) {
            guard case let .string(text)? = span["text"] else { continue }
            var now = ""
            for word in text.split(separator: " ") {
                now += word + " "
                length += word.utf16.count + 1
                var part = span
                part["text"] = .string(now)
                if length >= 200 { steps.append(.list(done + [.record(LoomRecord(part))])) }
                if length >= 1_000 { return steps }
            }
            done.append(.record(LoomRecord(span)))
        }
        return steps
    }

    private func message(_ random: inout Random) -> Value {
        let length = 120 + random.below(181), part = length / 5
        return .list([
            .record(["text": .string(sentence(&random, Self.cyrillic, length: part * 2) + " ")]),
            .record(["text": .string(sentence(&random, Self.cyrillic, length: part)), "weight": .string("bold")]),
            .record(["text": .string(" " + sentence(&random, Self.cyrillic, length: part) + " ")]),
            .record(["text": .string(sentence(&random, Self.cyrillic, length: part)), "link": .string("https://example.com/page")]),
        ])
    }

    private func row(_ random: inout Random, _ index: Int) -> Value {
        let words = index % 2 == 0 ? Self.cyrillic : Self.english
        return .list([.record(["text": .string(index % 2 == 0 ? "Марія: " : "Marta: "), "color": .string("text")]), .record(["text": .string(sentence(&random, words, length: 220))])])
    }

    private func middled(_ random: inout Random, _ index: Int) -> Value {
        let length = 120 + random.below(181)
        return .string(sentence(&random, index % 2 == 0 ? Self.cyrillic : Self.english, length: length))
    }

    private func long(_ random: inout Random, _ length: Int) -> Value {
        var out: [Value] = [], count = 0, index = 0
        while count < length {
            let text = sentence(&random, index % 2 == 0 ? Self.english : Self.cyrillic, length: 90) + (index % 5 == 4 ? "\n" : " ")
            var record: [String: Value] = ["text": .string(text)]
            if index % 3 == 1 { record["weight"] = .string("bold") }
            if index % 5 == 2 { record["link"] = .string("https://example.com/page") }
            out.append(.record(LoomRecord(record)))
            count += text.utf16.count
            index += 1
        }
        return .list(out)
    }

    private struct Sum {
        var steps: [[Double]] = [], flushes = 0.0, spent = [UInt64](repeating: 0, count: 8), shapes = 0, same = 0, draws = 0
    }

    private func middle(_ values: [Double]) -> Double {
        let sorted = values.sorted(), count = sorted.count
        return count % 2 == 1 ? sorted[count / 2] : (sorted[count / 2 - 1] + sorted[count / 2]) / 2
    }

    private func measure(_ name: String, seed: UInt64, state: (inout Random) -> [String: Value], steps: (LoomMacPageView, inout Random) -> [() -> Void]) throws {
        let rounds = 6
        for content in 0 ..< 2 {
            var sums = [Sum](repeating: Sum(), count: Self.modes.count), moved = 0, movedSteps = 0, count = 0
            for round in 0 ... rounds {
                for turn in Self.modes.indices {
                    let index = (round % 2 == 0 ? turn : Self.modes.count - 1 - turn) + round
                    let mode = index % Self.modes.count
                    try autoreleasepool {
                        LoomSharedTextBoxes.shared.removeAll()
                        Self.modes[mode].start()
                        BreakMemory.clear()
                        BreakMemory.counting = round == 0 && mode == 0
                        var random = Random(state: seed &* 977 &+ UInt64(content) &* 31)
                        let view = try open(state(&random))
                        let work = steps(view, &random)
                        count = work.count
                        if sums[mode].steps.isEmpty { sums[mode].steps = [[Double]](repeating: [], count: work.count) }
                        BreakMemory.clear(keepingBreaks: true)
                        for (at, step) in work.enumerated() {
                            autoreleasepool {
                                let before = BreakMemory.moved, began = DispatchTime.now().uptimeNanoseconds
                                step()
                                view.updateNow()
                                let drawn = DispatchTime.now().uptimeNanoseconds
                                CATransaction.flush()
                                let end = DispatchTime.now().uptimeNanoseconds
                                if BreakMemory.counting { movedSteps += BreakMemory.moved > before ? 1 : 0 }
                                guard round > 0 else { return }
                                sums[mode].steps[at].append(Double(end - began) / 1_000_000)
                                sums[mode].flushes += Double(end - drawn) / 1_000_000
                            }
                        }
                        if BreakMemory.counting { moved = BreakMemory.moved }
                        BreakMemory.counting = false
                        if round > 0 {
                            for i in 0 ..< 8 { sums[mode].spent[i] += BreakMemory.spent[i] }
                            sums[mode].shapes += BreakMemory.asked[6]
                            sums[mode].same += BreakMemory.same
                            sums[mode].draws += BreakMemory.draws
                        }
                        close(view)
                    }
                }
            }
            let all = Double(count * rounds), base = sums[0].steps.map(middle)
            for (mode, sum) in zip(Self.modes, sums) {
                let middles = sum.steps.map(middle), mean = middles.reduce(0, +) / Double(count)
                let more = zip(middles, base).map { $0 - $1 }.reduce(0, +) / Double(count)
                func ms(_ index: Int) -> String { String(format: "%.3f", Double(sum.spent[index]) / 1_000_000 / all) }
                print("SPEED \(name) text \(content) | \(mode.name) | step \(String(format: "%.3f", mean)) more \(String(format: "%+.3f", more)) middle \(String(format: "%.3f", middle(middles))) | shape \(ms(4)) draw \(ms(5)) flush \(String(format: "%.3f", sum.flushes / all)) | steps \(count) moved \(movedSteps) lines \(moved) | per step: shapes \(String(format: "%.2f", Double(sum.shapes) / all)) same \(String(format: "%.2f", Double(sum.same) / all)) draws \(String(format: "%.2f", Double(sum.draws) / all))")
            }
        }
    }

    func testCountsAndTimes() throws {
        let widths = Array(1 ... 30)
        try measure("a answer grows 200 to 1000", seed: 11, state: { _ in [:] }) { view, random in
            grown(&random).map { value in { view.session.set("marked", value) } }
        }
        for (name, start, by) in [("wider", 400, 1), ("narrower", 430, -1)] {
            try measure("b 40 rich messages \(name)", seed: 23, state: { random in ["room": .int(start), "rich": .list((0 ..< 40).map { _ in self.message(&random) })] }) { view, _ in
                widths.map { step in { view.session.set("room", .int(start + step * by)) } }
            }
            try measure("c 40 cut rows \(name)", seed: 37, state: { random in ["room": .int(start), "rows": .list((0 ..< 40).map { self.row(&random, $0) })] }) { view, _ in
                widths.map { step in { view.session.set("room", .int(start + step * by)) } }
            }
            try measure("c 40 centred \(name)", seed: 41, state: { random in ["room": .int(start), "centred": .list((0 ..< 40).map { self.middled(&random, $0) })] }) { view, _ in
                widths.map { step in { view.session.set("room", .int(start + step * by)) } }
            }
        }
        for (name, by) in [("by 1", -1), ("by 9", -9)] {
            try measure("d rich 2000 narrower \(name)", seed: 53, state: { random in ["room": .int(680), "one": self.long(&random, 2_000)] }) { view, _ in
                widths.map { step in { view.session.set("room", .int(680 + step * by)) } }
            }
        }
    }
}
