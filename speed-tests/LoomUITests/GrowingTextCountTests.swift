import AppKit
import XCTest
import LoomApp
@testable import LoomCompiler
@testable import LoomCore
@_spi(LoomDesktop) @_spi(LoomTools) @testable import LoomUI

final class GrowingTextCountTests: XCTestCase {
    private static let sentences = [
        "The meeting moved to the station near the bridge so please bring photos and coffee for everyone who comes early. ",
        "Nobody knew why the lights went out, but the old clock kept counting the seconds of that long evening. ",
        "First open the settings, then choose the folder with 12 chats and write down what you see there. ",
        "A well-known answer is not always the right one; ask again, compare both and keep the better. ",
        "Later we walked along the river, talked about the plans for the summer and did not notice the rain. ",
    ]
    private static let page = """
    state text = ""
    state answer = []
    state many = []
    state room = 440
    ScrollView(anchor: .bottom) { VStack(spacing: 0) {
        if text != "" { VStack(alignment: .leading, spacing: 6) { Text(text).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
        if answer.count > 0 { VStack(alignment: .leading, spacing: 6) { Text(spans: answer).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
        for m in many { VStack(alignment: .leading, spacing: 6) { Text(m).font(size: 14) }.padding(h: 12, v: 8).frame(maxWidth: room).background(.card).cornerRadius(18) }
    } }.fillWidth().fillHeight()
    """

    private struct Mode {
        let name: String
        var prepared = true, take = true, grown = true, prefix = true, tail = true, before = true, short = true

        func start() {
            (BreakMemory.prepared, BreakMemory.take, BreakMemory.grown) = (prepared, take, grown)
            (BreakMemory.prefix, BreakMemory.tail, BreakMemory.before, BreakMemory.short) = (prefix, tail, before, short)
        }
    }

    private static let modes = [
        Mode(name: "as now"),
        Mode(name: "no E tail typesetter", tail: false),
        Mode(name: "no D for short texts", short: false),
        Mode(name: "no D kept lines", prefix: false),
        Mode(name: "no C grown label", grown: false),
        Mode(name: "no C, E", grown: false, tail: false),
        Mode(name: "no C, D, E", grown: false, prefix: false, tail: false),
        Mode(name: "no A label of a width", prepared: false),
        Mode(name: "no B typesetter of a label", take: false),
        Mode(name: "no F lines of a width", before: false),
        Mode(name: "no A, B, F", prepared: false, take: false, before: false),
        Mode(name: "nothing kept", prepared: false, take: false, grown: false, prefix: false, tail: false, before: false),
    ]

    private static var serial = 0
    private var windows: [NSWindow] = []

    private func open(_ state: [String: Value]) throws -> LoomMacPageView {
        let document = try LoomCompiler.compile(Self.page, trust: .app), context = LoomUIContext(theme: .light, localize: { $0 })
        var made: LoomMacPageView?
        let destination = Destination { page, _, values, _ in
            let view = LoomMacPageView(page: page, document: document, context: context, values: values, frame: CGRect(x: 0, y: 0, width: 760, height: 800), images: nil, trust: .app)
            try page.attach(view.session) { [weak view] in view?.apply($0, context: context) }
            made = view
        }
        let page = try Page("test", destination, state, LoomApplicationPage.currentEnvironment, nil)
        let view = try XCTUnwrap(made)
        view.ownedPage = page
        view.session.activateSources()
        view.apply(LoomApplicationPage.currentEnvironment, context: nil)
        let window = NSWindow(contentRect: view.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = view
        windows.append(window)
        view.updateNow()
        return view
    }

    private func close(_ view: LoomMacPageView) {
        view.ownedPage?.close()
        windows.removeAll { $0.contentView = nil; $0.close(); return true }
    }

    private func prose(_ length: Int, paragraphs: Bool = false) -> String {
        Self.serial += 1
        var text = "Number \(Self.serial). ", index = Self.serial
        while text.utf16.count < length {
            text += Self.sentences[index % Self.sentences.count]
            index += 1
            if paragraphs, index % 4 == 0 { text += "\n" }
        }
        return String(text.prefix(length))
    }

    private func spans(_ text: String, rich: Bool) -> Value {
        guard rich else { return .list([.record(["text": .string(text)])]) }
        var out: [Value] = [], rest = Substring(text), index = 0
        while !rest.isEmpty {
            let part = rest.prefix(180)
            rest = rest.dropFirst(180)
            var record: [String: Value] = ["text": .string(String(part))]
            if index % 3 == 1 { record["weight"] = .string("bold") }
            if index % 5 == 2 { record["code"] = .bool(true) }
            out.append(.record(record))
            index += 1
        }
        return .list(out)
    }

    private struct Sum {
        var steps: [Double] = [], spent = [UInt64](repeating: 0, count: 8)
        var asked = [Int](repeating: 0, count: 16), gave = [Int](repeating: 0, count: 16), lines = (all: 0, above: 0, known: 0), same = 0
    }

    private func measure(_ name: String, state: () -> [String: Value], steps: (LoomMacPageView) -> [() -> Void]) throws {
        var sums = [Sum](repeating: Sum(), count: Self.modes.count)
        for round in 0 ..< 4 {
            for (index, mode) in Self.modes.enumerated() {
                mode.start()
                try autoreleasepool {
                    let view = try open(state())
                    let work = steps(view)
                    BreakMemory.clear()
                    for step in work {
                        autoreleasepool {
                            let began = DispatchTime.now().uptimeNanoseconds
                            step()
                            view.updateNow()
                            CATransaction.flush()
                            if round > 0 { sums[index].steps.append(Double(DispatchTime.now().uptimeNanoseconds - began) / 1_000_000) }
                        }
                    }
                    if round > 0 {
                        for i in 0 ..< 8 { sums[index].spent[i] += BreakMemory.spent[i] }
                        for i in 0 ..< 16 { sums[index].asked[i] += BreakMemory.asked[i]; sums[index].gave[i] += BreakMemory.gave[i] }
                        sums[index].lines.all += BreakMemory.lines.all
                        sums[index].lines.above += BreakMemory.lines.above
                        sums[index].lines.known += BreakMemory.lines.known
                        sums[index].same += BreakMemory.same
                    }
                    close(view)
                }
            }
        }
        for (mode, sum) in zip(Self.modes, sums) {
            let times = sum.steps.sorted(), count = Double(times.count)
            func ms(_ index: Int) -> String { String(format: "%.3f", Double(sum.spent[index]) / 1_000_000 / count) }
            func part(_ index: Int) -> String { "\(sum.gave[index])/\(sum.asked[index])" }
            print("SPEED \(name) | \(mode.name) | step \(String(format: "%.3f", times[times.count / 2])) p90 \(String(format: "%.3f", times[times.count * 9 / 10])) mean \(String(format: "%.3f", times.reduce(0, +) / count)) | shape \(ms(4)) label \(ms(0)) setter \(ms(1)) compare \(ms(3)) lay \(ms(2)) | steps \(times.count) shapes \(sum.asked[6]) A \(part(2)) B \(part(1)) C \(part(3)) D \(part(4)) E \(part(0)) F \(part(5)) same \(sum.same) lines \(sum.lines.all) above \(sum.lines.above) known \(sum.lines.known)")
        }
    }

    func testCountsAndTimes() throws {
        for length in [200, 2_000, 10_000] {
            try measure("grow plain \(length)", state: { [:] }) { view in
                let whole = prose(length + 600)
                return (0 ..< 50).map { step in { view.session.set("text", .string(String(whole.prefix(length + step * 10)))) } }
            }
            try measure("grow spans \(length)", state: { [:] }) { view in
                let whole = prose(length + 600)
                return (0 ..< 50).map { step in { view.session.set("answer", self.spans(String(whole.prefix(length + step * 10)), rich: false)) } }
            }
            try measure("grow rich \(length)", state: { [:] }) { view in
                let whole = prose(length + 600, paragraphs: true)
                return (0 ..< 50).map { step in { view.session.set("answer", self.spans(String(whole.prefix(length + step * 10)), rich: true)) } }
            }
        }
        for length in [200, 2_000, 10_000] {
            try measure("narrower plain \(length)", state: { ["room": .int(680), "text": .string(self.prose(length))] }) { view in
                (1 ... 30).map { step in { view.session.set("room", .int(680 - step * 9)) } }
            }
            try measure("narrower rich \(length)", state: { ["room": .int(680), "answer": self.spans(self.prose(length, paragraphs: true), rich: true)] }) { view in
                (1 ... 30).map { step in { view.session.set("room", .int(680 - step * 9)) } }
            }
            try measure("wider plain \(length)", state: { ["room": .int(400), "text": .string(self.prose(length))] }) { view in
                (1 ... 30).map { step in { view.session.set("room", .int(400 + step * 9)) } }
            }
        }
        try measure("narrower 40 messages", state: { ["room": .int(680), "many": .list((0 ..< 40).map { .string(self.prose(60 + $0 * 9)) })] }) { view in
            (1 ... 30).map { step in { view.session.set("room", .int(680 - step * 9)) } }
        }
        try measure("wider 40 messages", state: { ["room": .int(400), "many": .list((0 ..< 40).map { .string(self.prose(60 + $0 * 9)) })] }) { view in
            (1 ... 30).map { step in { view.session.set("room", .int(400 + step * 9)) } }
        }
        for length in [200, 2_000, 10_000] {
            try measure("first plain \(length)", state: { [:] }) { view in
                let texts = (0 ..< 20).map { _ in prose(length) }
                return texts.map { text in { view.session.set("text", .string(text)) } }
            }
            try measure("first rich \(length)", state: { [:] }) { view in
                let texts = (0 ..< 20).map { _ in spans(prose(length, paragraphs: true), rich: true) }
                return texts.map { text in { view.session.set("answer", text) } }
            }
        }
    }
}
