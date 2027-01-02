import AppKit
import XCTest
import LoomApp
@testable import LoomCompiler
@testable import LoomCore
@_spi(LoomDesktop) @_spi(LoomTools) @testable import LoomUI

final class GrowingTextSpeedTests: XCTestCase {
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

    private struct Seeded {
        private var state: UInt64

        init(_ seed: UInt64) { state = seed &+ 0x9E37_79B9_7F4A_7C15 }

        mutating func next() -> UInt64 {
            state &+= 0x9E37_79B9_7F4A_7C15
            var z = state
            z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
            z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
            return z ^ (z >> 31)
        }

        mutating func int(_ range: Range<Int>) -> Int { range.lowerBound + Int(next() % UInt64(range.count)) }

        mutating func sentence(_ range: Range<Int>) -> String {
            (0 ..< int(range)).map { _ in GrowingTextSpeedTests.words[int(0 ..< GrowingTextSpeedTests.words.count)] }.joined(separator: " ")
        }

        mutating func spans(_ count: Int) -> [Value] {
            (0 ..< count).map { index in
                var span: [String: Value] = ["text": .string(sentence(3 ..< 16) + " ")]
                switch index % 7 {
                case 1: span["weight"] = .string("semibold")
                case 2: span["italic"] = .bool(true)
                case 3: span["code"] = .bool(true)
                case 4: span["link"] = .string("https://example.com/\(index)")
                case 5: span["strike"] = .bool(true)
                case 6: span["background"] = .string("accent@0.15")
                default: break
                }
                return .record(LoomRecord(span))
            }
        }
    }

    private static let words = ["the", "meeting", "moved", "to", "Thursday", "so", "please", "check", "your", "calendar", "and", "bring", "photos", "from", "last", "weekend", "because", "everyone", "asked", "about", "that", "bridge", "near", "station", "where", "we", "found", "great", "coffee", "привет", "завтра", "в", "девять", "makemake", "extraordinarily", "long", "words", "wrap", "nicely", "عندما", "نلتقي", "🎉", "👍🏽", "日本語", "テスト", "ok", "yes", "maybe", "later", "tonight"]

    private static func scene(_ name: String) throws -> String {
        let folder = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Fixtures/scenes")
        let kit = try String(contentsOf: folder.appendingPathComponent("kit.loom"), encoding: .utf8), page = try String(contentsOf: folder.appendingPathComponent(name + ".loom"), encoding: .utf8)
        return page.replacingOccurrences(of: "import \"./kit.loom\"", with: kit)
    }

    private func message(_ id: Int, _ random: inout Seeded) -> Value {
        .record(LoomRecord([
            "id": .int(id), "kind": .string("text"), "out": .bool(id % 3 == 0), "head": .bool(true), "tail": .bool(true), "sender": .string("Marta Kowalska"), "hue": .int(id * 37 % 360),
            "text": .string(random.sentence(3 ..< 46)), "quote": .null, "link": .null, "photos": .list([]), "height": .int(200), "file": .string(""), "size": .int(2), "progress": .double(1), "playing": .bool(false),
            "peaks": .list([]), "duration": .string("0:10"), "reactions": .list([]), "edited": .bool(false), "time": .string("12:30"), "day": .string("Today"),
        ]))
    }

    private static var serial = 0
    private var windows: [NSWindow] = []

    private func open(_ state: [String: Value], _ source: String, _ size: CGSize) throws -> LoomMacPageView {
        let document = try LoomCompiler.compile(source, trust: .app), context = LoomUIContext(theme: .light, localize: { $0 })
        var made: LoomMacPageView?
        let destination = Destination { page, _, values, _ in
            let view = LoomMacPageView(page: page, document: document, context: context, values: values, frame: CGRect(origin: .zero, size: size), images: nil, trust: .app)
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

    private func measure(_ name: String, in source: String = GrowingTextSpeedTests.page, size: CGSize = CGSize(width: 760, height: 800), state: () -> [String: Value], steps: (LoomMacPageView) -> [() -> Void]) throws {
        var times: [Double] = []
        for round in 0 ..< 4 {
            try autoreleasepool {
                let view = try open(state(), source, size)
                for step in steps(view) {
                    autoreleasepool {
                        let began = DispatchTime.now().uptimeNanoseconds
                        step()
                        view.updateNow()
                        CATransaction.flush()
                        if round > 0 { times.append(Double(DispatchTime.now().uptimeNanoseconds - began) / 1_000_000) }
                    }
                }
                close(view)
            }
        }
        times.sort()
        let mean = times.reduce(0, +) / Double(times.count)
        print("SPEED \(name): middle \(String(format: "%.3f", times[times.count / 2])) ms, p90 \(String(format: "%.3f", times[times.count * 9 / 10])) ms, mean \(String(format: "%.3f", mean)) ms, least \(String(format: "%.3f", times[0])) ms, steps \(times.count)")
    }

    func testTimes() throws {
        for (name, scene, first) in [("stream burst", "chat-stream-burst", 480), ("stream from the start", "chat-stream-burst", 0)] {
            try measure(name, in: Self.scene(scene), size: CGSize(width: 960, height: 1360), state: {
                var random = Seeded(2)
                return ["messages": .list((1 ... 300).map { message($0, &random) }), "answer": .list([])]
            }) { view in
                (0 ..< 120).map { step -> () -> Void in
                    var random = Seeded(900)
                    let spans = random.spans(180), shown = first + step
                    let value = Value.list(Array(spans.prefix(shown / 4 + 1)) + [.record(["text": .string(random.sentence(1 ..< (2 + shown % 9)))])])
                    return { view.session.set("answer", value) }
                }
            }
        }
        for length in [200, 2_000, 10_000] {
            try measure("grow plain \(length)", state: { [:] }) { view in
                let whole = prose(length + 600)
                return (0 ..< 50).map { step -> () -> Void in
                    let value = Value.string(String(whole.prefix(length + step * 10)))
                    return { view.session.set("text", value) }
                }
            }
            try measure("grow spans \(length)", state: { [:] }) { view in
                let whole = prose(length + 600)
                return (0 ..< 50).map { step -> () -> Void in
                    let value = self.spans(String(whole.prefix(length + step * 10)), rich: false)
                    return { view.session.set("answer", value) }
                }
            }
            try measure("grow rich \(length)", state: { [:] }) { view in
                let whole = prose(length + 600, paragraphs: true)
                return (0 ..< 50).map { step -> () -> Void in
                    let value = self.spans(String(whole.prefix(length + step * 10)), rich: true)
                    return { view.session.set("answer", value) }
                }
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
