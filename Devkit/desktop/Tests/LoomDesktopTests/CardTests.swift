@testable import LoomDesktop
import LoomCore
import XCTest

final class CardTests: XCTestCase {
    private var folder = URL(fileURLWithPath: NSTemporaryDirectory())
    private var size = CGSize(width: 480, height: 640)
    private var time = 0.0
    private var notes: [String] = []

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("inner"), withIntermediateDirectories: true)
        Log.record = { self.notes.append($0) }
    }

    override func tearDownWithError() throws {
        (Desktop.layers, Desktop.screen, Desktop.back, Log.record) = ([], nil, nil, nil)
        try FileManager.default.removeItem(at: folder)
    }

    private func path(_ name: String) -> String { folder.appendingPathComponent(name + ".loom").path }

    private func write(_ name: String, _ source: String) throws { try source.write(toFile: path(name), atomically: true, encoding: .utf8) }

    private func start(_ name: String = "page", _ options: String...) throws {
        Desktop.screen = try Desktop.start(with: Screen(Options([path(name)] + options)))
        draw()
    }

    private func draw(after seconds: Double = 0) {
        time += seconds
        frame(Float(size.width), Float(size.height), 1, time)
    }

    private func move(to p: CGPoint, held: Bool = false) {
        mouse(0, Float(p.x), Float(p.y), held ? 1 : 0, 1, 0)
        draw()
    }

    private func click(_ p: CGPoint) {
        for kind: UInt32 in 0...2 { mouse(kind, Float(p.x), Float(p.y), 0, 1, 0) }
        draw()
    }

    private func tap(_ id: String) throws { click(try XCTUnwrap(Desktop.holder(of: id)).tapPoint(id)) }

    private func press(_ name: String) throws {
        key(0, UInt32(try XCTUnwrap(Screen.keys.firstIndex(of: name), name)), 0)
        draw()
    }

    private func shot(_ name: String, _ steps: String...) throws -> Data {
        let picture = folder.appendingPathComponent("picture.png"), options = try Options([path(name)] + steps + ["--shot", picture.path])
        XCTAssertTrue(try Desktop.run(Desktop.start(with: Screen(options)), options))
        return try Data(contentsOf: picture)
    }

    private func place(_ id: String) throws -> CGRect {
        let document = try XCTUnwrap(Desktop.holder(of: id))
        var found: Element?
        document.runtime.root.forEachDescendant { if $0.style.id == id { found = $0 } }
        let e = try XCTUnwrap(found, id)
        return document.window(e).then(document.placement).bounds(CGRect(origin: .zero, size: e.frame.size))
    }

    private var top: Screen? { Desktop.layers.last?.document }
    private var page: Screen? { Desktop.layers.first?.document }

    private func look(_ key: String) -> Value? { Desktop.card?.window.runtime.value(of: "card")?.fields?[key] }

    private func openModal(_ source: String, _ state: String = "[:]") throws -> CGRect {
        try write("page", """
        state clicks = 0
        state keys = 0
        on key(name) { keys = keys + 1 }
        VStack(spacing: 0, alignment: .leading) {
            Rect().frame(width: 60, height: 30).onTap { emit("open", "modal", \(state)) }.id("open")
            Rect().fillWidth().fillHeight().onTap { clicks = clicks + 1 }.accessibility("Page")
        }
        """)
        try write("modal", "meta presentation = \"modal\"\n" + source)
        try start()
        try tap("open")
        return try XCTUnwrap(Desktop.card).frame
    }

    private func openPopover(_ meta: String = "", trailing: Bool = false, low: Bool = false) throws -> CGRect {
        let control = #"Rect().frame(width: 60, height: 30).onTap { emit("open", "popover") }.id("open")"#
        let rest = "Rect().fillWidth().fillHeight().onTap { clicks = clicks + 1 }\nTextField(\"Text\", text: $text).id(\"text\").frame(width: 200, height: 30)"
        try write("page", """
        state clicks = 0
        state text = ""
        VStack(spacing: 0, alignment: \(trailing ? ".trailing" : ".leading")) {
        \(low ? rest + "\n" + control : control + "\n" + rest)
        }.padding(20)
        """)
        try write("popover", """
        meta presentation = "popover"
        meta width = 200
        meta height = 100
        \(meta)
        state text = ""
        VStack(spacing: 0) {
            TextField("Text", text: $text).id("own").frame(width: 180, height: 30)
            Rect().frame(width: 60, height: 30).onTap { emit("close") }.id("done")
        }
        """)
        try start()
        try tap("open")
        return try XCTUnwrap(Desktop.card).frame
    }

    func testAModalFollowsTheHeightOfItsContent() throws {
        let frame = try openModal("""
        title "Rows"
        meta width = 300
        meta button = "More"
        state rows = 0
        on primary() { rows = rows + 40 }
        ScrollView { VStack(spacing: 0) { for i in range(0, rows) { Rect().frame(height: 30).fillWidth() } } }
        """, #"["rows": 2]"#)
        XCTAssertEqual(frame, CGRect(x: 90, y: 237, width: 300, height: 166))
        XCTAssertEqual([look("title"), look("button"), look("closes"), look("room")], [.string("Rows"), .string("More"), .bool(false), .double(106)])
        click(CGPoint(x: frame.midX, y: frame.maxY - 40))
        XCTAssertEqual(top?.runtime.value(of: "rows"), .int(42))
        XCTAssertEqual(Desktop.card?.frame, CGRect(x: 90, y: 65, width: 300, height: 510))
        size = CGSize(width: 260, height: 2000)
        draw()
        XCTAssertEqual(Desktop.card?.frame, CGRect(x: 12, y: 520, width: 236, height: 960))
        top?.show(["rows": .int(3)])
        draw()
        XCTAssertEqual(Desktop.card?.frame.height, 196)
    }

    func testTheListScrollsUnderTheHeaderAndShowsItsEdge() throws {
        for (meta, edges) in [("", [false, true]), ("meta headerActive = true\n", [true, true]), ("meta headerEdge = false\n", [false, false])] {
            let frame = try openModal("title \"Rows\"\n" + meta + """
            ScrollView { VStack(spacing: 0) { for i in range(0, 40) { Rect().frame(height: 30).fillWidth().id("row \\(i)") } } }
            """)
            XCTAssertEqual(try place("row 0").minY, frame.minY + 46, meta)
            XCTAssertEqual(look("edge"), .bool(edges[0]), meta)
            scroll(Float(frame.midX), Float(frame.midY), 0, -20, true)
            draw()
            draw()
            XCTAssertEqual(try place("row 1").minY, frame.minY + 56, meta)
            XCTAssertEqual(look("edge"), .bool(edges[1]), meta)
        }
    }

    func testAModalWithoutAListStartsBelowItsHeader() throws {
        let body = "VStack(spacing: 0) { Rect().frame(width: 100, height: 80).id(\"body\") }"
        for (meta, top, height) in [("title \"Name\"\n", 56, 136), ("meta closeButton = true\n", 56, 136), ("meta header = true\n", 56, 136), ("title \"Name\"\nmeta header = false\n", 0, 80),
                                    ("title \"Name\"\nmeta headerEdge = false\n", 0, 80), ("meta height = 200\n", 60, 200), ("", 0, 80)] as [(String, CGFloat, CGFloat)] {
            let frame = try openModal(meta + body)
            XCTAssertEqual(frame, CGRect(x: 70, y: (640 - height) / 2, width: 340, height: height), meta)
            XCTAssertEqual(try place("body").minY, frame.minY + top, meta)
        }
        let rows = "ScrollView { VStack(spacing: 0) { for i in range(0, 3) { Rect().frame(height: 30).fillWidth() } } }"
        XCTAssertEqual(try openModal("title \"Name\"\nmeta width = 100\nmeta height = 300\nVStack(spacing: 0) { Rect().frame(height: 80)\n\(rows) }").size, CGSize(width: 280, height: 300))
        XCTAssertEqual(try openModal("title \"Name\"\nmeta width = 100\nmeta height = 300\n\(rows)").size, CGSize(width: 280, height: 136))
    }

    func testThePrimaryButtonFollowsItsState() throws {
        let frame = try openModal("""
        meta button = "Save"
        meta buttonStyle = "destructive"
        meta buttonState = "button"
        meta buttonEnabled = "ready"
        state button = nil
        state ready = true
        state saved = 0
        on primary() { saved = saved + 1 }
        Rect().frame(height: 60)
        """)
        let button = CGPoint(x: frame.midX, y: frame.maxY - 40)
        XCTAssertEqual([look("button"), look("enabled"), look("destructive")], [.string("Save"), .bool(true), .bool(true)])
        click(button)
        XCTAssertEqual(top?.runtime.value(of: "saved"), .int(1))
        top?.show(["button": .record(["title": .string("Send"), "destructive": .bool(false), "enabled": .bool(false)])])
        draw()
        XCTAssertEqual([look("button"), look("enabled"), look("destructive")], [.string("Send"), .bool(true), .bool(false)])
        top?.show(["ready": .bool(false), "button": .record(["enabled": .bool(true)])])
        draw()
        XCTAssertEqual([look("button"), look("destructive")], [.string("Save"), .bool(true)])
        XCTAssertEqual(look("enabled"), .bool(false))
        click(button)
        XCTAssertEqual(top?.runtime.value(of: "saved"), .int(1))
    }

    func testReturnRunsTheReturnKeyOfAModalAndStopsThere() throws {
        _ = try openModal("""
        meta returnKey = "send"
        state sent = 0
        state text = ""
        on send() { sent = sent + 1 }
        VStack(spacing: 0) {
            TextField("Text", text: $text).id("plain").frame(width: 200, height: 30)
            TextField("Text", text: $text).onTap { sent = 10 }.id("own").frame(width: 200, height: 30)
        }
        """)
        for (field, sent) in [(nil, 1), ("plain", 2), ("own", 10)] as [(String?, Int)] {
            if let field { try tap(field) }
            try press("enter")
            XCTAssertEqual(top?.runtime.value(of: "sent"), .int(sent))
        }
        _ = try openModal("Rect().frame(height: 60)")
        try press("enter")
        XCTAssertEqual(page?.runtime.value(of: "keys"), .int(0))
        XCTAssertNotNil(Desktop.card)
        let source = "meta returnKey = \"send\"\nstate sent = 0\non send() { sent = sent + 1 }\nRect().fillWidth().fillHeight().onTap { emit(\"open\", \"popover\") }.id(\"open\")"
        try write("page", source)
        try write("popover", "meta presentation = \"popover\"\n" + source)
        try start()
        try press("enter")
        try tap("open")
        try press("enter")
        XCTAssertEqual(Desktop.layers.map { $0.document.runtime.value(of: "sent") }, [.int(2), .int(0)])
    }

    func testEscapeLeavesAFieldAndThenClosesTheModal() throws {
        _ = try openModal("state text = \"\"\nVStack { TextField(\"Text\", text: $text).id(\"field\") }")
        try tap("field")
        XCTAssertEqual(top?.holdsKeyboard, true)
        try press("escape")
        XCTAssertEqual(top?.holdsKeyboard, false)
        XCTAssertNotNil(Desktop.card)
        weak var closed: Screen?
        closed = top
        try press("escape")
        XCTAssertNil(closed)
        XCTAssertNil(Desktop.card)
        XCTAssertTrue(Desktop.screen === page && page?.top === page)
        XCTAssertEqual(page?.runtime.value(of: "keys"), .int(0))
        try press("left")
        XCTAssertEqual(page?.runtime.value(of: "keys"), .int(1))
    }

    func testAModalTakesTheKeyboardAndThePointerFromThePage() throws {
        try write("page", """
        state text = ""
        state inside = false
        on go() { emit("open", "modal") }
        VStack(spacing: 0) {
            TextField("Text", text: $text).id("text").frame(width: 200, height: 30)
            Rect().frame(width: 60, height: 30).onHover { inside = hovering }.id("box")
        }
        """)
        try write("modal", "meta presentation = \"modal\"\nRect().frame(height: 60)")
        try start()
        try tap("text")
        let box = try place("box")
        move(to: CGPoint(x: box.midX, y: box.midY))
        XCTAssertEqual(page?.showMenu([.record(["title": .string("One")])]) { _ in self.notes.append("closed") }, true)
        XCTAssertEqual([page?.holdsKeyboard, page?.runtime.value(of: "inside")?.isTruthy, page?.send("go")], [true, true, true])
        draw()
        XCTAssertNotNil(Desktop.card)
        XCTAssertEqual([page?.holdsKeyboard, page?.runtime.value(of: "inside")?.isTruthy], [false, false])
        XCTAssertEqual(notes, ["closed"])
    }

    func testAPressBesideAModalClosesItAndNeverReachesThePage() throws {
        let source = "meta closeButton = true\nRect().frame(height: 60)", frame = try openModal(source)
        click(CGPoint(x: frame.midX, y: frame.minY + 28))
        XCTAssertNotNil(Desktop.card)
        click(CGPoint(x: frame.midX, y: frame.maxY + 40))
        XCTAssertNil(Desktop.card)
        XCTAssertEqual(page?.runtime.value(of: "clicks"), .int(0))
        try tap("open")
        click(CGPoint(x: frame.minX + 28, y: frame.minY + 28))
        XCTAssertNil(Desktop.card)
        click(CGPoint(x: frame.midX, y: frame.maxY + 40))
        XCTAssertEqual(page?.runtime.value(of: "clicks"), .int(1))
    }

    func testAPopoverOpensAtItsControlInsideTheWindow() throws {
        XCTAssertEqual(try openPopover(), CGRect(x: 20, y: 54, width: 200, height: 100))
        XCTAssertEqual(try openPopover(trailing: true), CGRect(x: 268, y: 54, width: 200, height: 100))
        XCTAssertEqual(try openPopover(low: true), CGRect(x: 20, y: 486, width: 200, height: 100))
        XCTAssertEqual(look("shadow"), .double(0.3))
        _ = try openPopover("meta background = \"clear\"")
        XCTAssertEqual([look("surface"), look("shadow")], [.string("#00000000"), .double(0)])
        _ = try openPopover("meta background = \"clear\"\nmeta popoverBackground = \"red\"")
        XCTAssertEqual(look("surface"), top.map { .string("#" + String($0.ink("red").packed, radix: 16)) })
        try "{\"direction\": \"rtl\"}".write(to: folder.appendingPathComponent("popover.mock.json"), atomically: true, encoding: .utf8)
        XCTAssertEqual(try openPopover(trailing: true), CGRect(x: 260, y: 54, width: 200, height: 100))
        XCTAssertEqual(try place("own").minX, 270)
        XCTAssertEqual(try openPopover(), CGRect(x: 12, y: 54, width: 200, height: 100))
    }

    func testAPopoverClosesWhenThePointerLeaves() throws {
        let frame = try openPopover(), outside = CGPoint(x: frame.midX, y: frame.maxY + 60)
        for p in [CGPoint(x: frame.midX, y: frame.maxY + 15), CGPoint(x: 50, y: 25)] {
            move(to: p)
            draw(after: 1)
            XCTAssertNotNil(Desktop.card)
        }
        move(to: outside, held: true)
        draw(after: 1)
        XCTAssertNotNil(Desktop.card)
        move(to: outside)
        draw(after: 0.1)
        XCTAssertNotNil(Desktop.card)
        draw(after: 0.15)
        XCTAssertNil(Desktop.card)
        XCTAssertTrue(Desktop.screen === page)
        _ = try openPopover("meta autoclose = false")
        move(to: outside)
        draw(after: 1)
        XCTAssertNotNil(Desktop.card)
        size.width -= 40
        draw()
        XCTAssertNil(Desktop.card)
    }

    func testAPressBesideAPopoverClosesItAndReachesThePage() throws {
        for meta in ["", "meta autoclose = false"] {
            let frame = try openPopover(meta)
            click(CGPoint(x: frame.midX, y: frame.maxY + 60))
            XCTAssertNil(Desktop.card)
            XCTAssertEqual(page?.runtime.value(of: "clicks"), .int(1))
        }
        let frame = try openPopover()
        scroll(Float(frame.midX), Float(frame.maxY + 60), 0, -20, true)
        XCTAssertNil(Desktop.card)
        _ = try openPopover()
        try tap("text")
        XCTAssertNil(Desktop.card)
        XCTAssertEqual(page?.holdsKeyboard, true)
        _ = try openPopover()
        try tap("done")
        XCTAssertNil(Desktop.card)
        XCTAssertEqual(page?.runtime.value(of: "clicks"), .int(0))
    }

    func testAModalReplacesThePopoverThatOpensIt() throws {
        _ = try openPopover("on key(name) { text = name }\non next() { emit(\"open\", \"modal\") }")
        try write("modal", "meta presentation = \"modal\"\nRect().frame(height: 60)")
        try press("escape")
        XCTAssertEqual(top?.runtime.value(of: "text"), .string("escape"))
        XCTAssertEqual(top?.send("next"), true)
        draw()
        XCTAssertEqual([Desktop.layers.count, Desktop.card?.isModal == true ? 1 : 0], [2, 1])
        try press("escape")
        XCTAssertTrue(Desktop.screen === page)
    }

    func testAMenuInAPopoverComesFirst() throws {
        let frame = try openPopover("meta acceptsFocus = true"), outside = CGPoint(x: frame.midX, y: frame.maxY + 60)
        func showMenu() { XCTAssertEqual(top?.showMenu([.record(["title": .string("One")])]) { _ in self.notes.append("closed") }, true) }
        showMenu()
        move(to: outside)
        draw(after: 1)
        XCTAssertNotNil(Desktop.card)
        try press("escape")
        XCTAssertEqual(notes, ["closed"])
        XCTAssertNotNil(Desktop.card)
        try tap("own")
        let popover = top
        XCTAssertEqual(popover?.holdsKeyboard, true)
        showMenu()
        XCTAssertTrue(Desktop.close())
        XCTAssertEqual(notes, ["closed", "closed"])
        XCTAssertEqual(popover?.holdsKeyboard, false)
    }

    func testAPopoverLeavesTheKeyboardToThePage() throws {
        for accepts in [false, true] {
            _ = try openPopover(accepts ? "meta acceptsFocus = true" : "")
            XCTAssertEqual(page?.focus(on: "text"), true)
            draw()
            try tap("own")
            Desktop.screen?.type("ac")
            try press("left")
            Desktop.screen?.type("b")
            draw()
            XCTAssertEqual([page, top].map { $0?.runtime.value(of: "text") }, accepts ? [.string(""), .string("abc")] : [.string("abc"), .string("")])
            try press("escape")
            XCTAssertNil(Desktop.card)
            XCTAssertEqual(page?.holdsKeyboard, !accepts)
        }
    }

    func testOnlyADocumentOfTheSameFolderOpens() throws {
        try write("inner/page", "state name = \"\"\nRect().fillWidth().fillHeight().onTap { emit(\"open\", name) }.id(\"open\")")
        for name in ["outside", "inner/other", "inner/.hidden", "inner/components", "inner/other.default"] { try write(name, "Rect()") }
        try start("inner/page")
        for name in ["../outside", "./other", path("outside"), "other.loom", ".hidden", "components", "other.default", "missing", ""] {
            Desktop.screen?.show(["name": .string(name)])
            draw()
            try tap("open")
            XCTAssertEqual(Desktop.layers.count, 1, name)
            XCTAssertEqual(notes, ["cannot open \(name): its folder has no such document"])
            notes = []
        }
        Desktop.screen?.show(["name": .string("other")])
        draw()
        try tap("open")
        XCTAssertEqual(top?.title, "other")
        XCTAssertNil(Desktop.card)
        XCTAssertTrue(Desktop.screen === top)
        try press("escape")
        XCTAssertTrue(Desktop.screen === page)
    }

    func testADocumentOpensWithWhatItRequires() throws {
        try write("page", """
        state peer = nil
        Rect().fillWidth().fillHeight().onTap { emit("open", "chat", ["peer": peer]) }.id("open")
        """)
        try write("chat", "requires peer, account\nstate peer = nil\nText(\"Chat \\(peer)\").onTap { emit(\"close\") }.id(\"done\")")
        try start()
        try tap("open")
        XCTAssertEqual(Desktop.layers.count, 1)
        XCTAssertEqual(notes, ["chat needs peer"])
        page?.show(["peer": .int(7)])
        draw()
        try tap("open")
        XCTAssertEqual(top?.runtime.value(of: "peer"), .int(7))
        try tap("done")
        XCTAssertEqual(Desktop.layers.count, 1)
        XCTAssertEqual(notes, ["chat needs peer"])
    }

    func testAnOpenedDocumentLooksLikeItsOpener() throws {
        try write("inner/parts", "component Badge(text) { Text(text).id(\"badge\") }")
        let strings = folder.appendingPathComponent("words.strings")
        try "\"Title\" = \"Titel\";\n\"Save\" = \"Sichern\";".write(to: strings, atomically: true, encoding: .utf8)
        try write("page", "Rect().fillWidth().fillHeight().onTap { emit(\"open\", \"modal\") }.id(\"open\")")
        try write("modal", "title \"Title\"\nmeta presentation = \"modal\"\nmeta button = \"Save\"\nVStack { Badge(text: \"New\") }")
        try start("page", "--prelude", path("inner/parts"), "--strings", strings.path)
        page?.repaint(dark: true)
        try tap("open")
        XCTAssertNoThrow(try place("badge"))
        XCTAssertEqual([look("title"), look("button")], [.string("Titel"), .string("Sichern")])
        XCTAssertEqual([top, Desktop.screen].map { $0?.type.palette.isDark }, [true, true])
    }

    func testADocumentStartedByItselfIsShownAsACard() throws {
        try write("modal", "meta presentation = \"modal\"\nmeta width = 500\nRect().frame(height: 60)")
        try start("modal")
        XCTAssertEqual(Desktop.screen?.initialSize, CGSize(width: 580, height: 700))
        size = CGSize(width: 580, height: 700)
        draw()
        XCTAssertEqual(Desktop.card?.frame, CGRect(x: 40, y: 320, width: 500, height: 60))
        try press("escape")
        click(CGPoint(x: 5, y: 5))
        XCTAssertNotNil(Desktop.card)
        try start("modal", "--size", "300x200")
        XCTAssertEqual(Desktop.screen?.initialSize, CGSize(width: 300, height: 200))
        Desktop.layers = []
        try start("modal", "--fixture")
        XCTAssertNil(Desktop.card)
        XCTAssertEqual(Desktop.screen?.title, "modal")
    }

    func testAssistiveTechnologySeesOnlyTheModal() throws {
        _ = try openModal("title \"Name\"\nmeta closeButton = true\nmeta button = \"Save\"\nText(\"Body\")")
        XCTAssertEqual(Desktop.screen?.accessNodes().map(\.label), ["Name", "Close", "Body", "Save"])
        _ = try openPopover()
        let nodes = try XCTUnwrap(Desktop.screen?.accessNodes())
        XCTAssertEqual(nodes.filter { $0.element.style.id == "open" }.count, 1)
        XCTAssertEqual(nodes.filter { $0.element.style.id == "own" }.count, 1)
    }

    func testStepsAndPicturesFindTheElementsOfACard() throws {
        let body = "state taps = 0\nVStack { Rect().fill(taps == 1 ? \"green\" : \"red\").frame(width: 70, height: 50).onTap { taps = taps + 1 }.id(\"box\") }"
        try write("plain", body)
        try write("modal", "meta presentation = \"modal\"\n" + body)
        let plain = try shot("plain", "--tap", "box", "--wait", "1", "--element", "box")
        XCTAssertEqual(try shot("modal", "--tap", "box", "--wait", "1", "--element", "box"), plain)
        XCTAssertEqual(plain[16..<24].map { $0 }, [0, 0, 0, 140, 0, 0, 0, 100])
        XCTAssertEqual(top?.runtime.value(of: "taps"), .int(1))
    }

    func testAClearPopoverDrawsNoBackgroundOfItsOwn() throws {
        let body = "meta presentation = \"popover\"\nmeta popoverBackground = \"red\"\nVStack { Rect().frame(width: 40, height: 40).padding(20).id(\"box\") }"
        try write("clear", "meta background = \"clear\"\n" + body)
        try write("red", "meta background = \"red\"\n" + body)
        XCTAssertEqual(try shot("clear", "--element", "box"), try shot("red", "--element", "box"))
    }
}
