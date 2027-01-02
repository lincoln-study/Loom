import LoomCompiler
@testable import LoomCore
import XCTest

final class ElementInspectionTests: XCTestCase {
    private final class Measurer: TextMeasurer {
        func measureText(_ element: Element, maxWidth: CGFloat) -> CGSize { CGSize(width: 20, height: 12) }
        func imageSize(_ element: Element) -> CGSize { .zero }
    }

    private final class Host {
        let session: LoomLayoutSession
        private(set) lazy var runtime = session.runtime
        let bounds = CGRect(x: 0, y: 0, width: 100, height: 80)
        var activeElement: Element?, pressed: Element?, hovered: Element?
        var frames: [String: CGRect] = [:]
        var fullWidth: CGFloat? = 80
        var lines = 1
        var measured: [CGFloat?] = []

        init(_ source: String) throws {
            session = LoomLayoutSession(document: try LoomCompiler.compile(source, sourceID: "scene.loom"), measurer: Measurer(), trust: .app)
            _ = session.layout(in: bounds.size)
        }

        func drawnFrameInRoot(_ element: Element) -> CGRect { frames[element.style.id] ?? element.frame }
        func isInteractive(_ element: Element) -> Bool { element.style.onTap != nil }
        func inspectionColor(_ ref: ColorRef) -> [CGFloat]? { ref == .token("text") ? [0, 0.5, 1, 1] : nil }
        func inspectionText(_ element: Element, _ width: CGFloat?) -> (font: String, fullWidth: CGFloat?, lines: Int) {
            measured.append(width)
            return ("Test 12.0", fullWidth, lines)
        }

        var inspector: LoomElementInspector {
            LoomElementInspector(runtime: runtime, bounds: bounds, activeElement: activeElement, pressed: pressed, hovered: hovered, drawnFrameInRoot: drawnFrameInRoot,
                                 isInteractive: isInteractive, inspectionColor: inspectionColor, inspectionText: inspectionText)
        }

        func element(_ id: String) throws -> Element { try XCTUnwrap(runtime.root.style.id == id ? runtime.root : runtime.root.descendant(id: id)) }

        func row(_ element: Element, question: String? = nil, frame: CGRect? = nil, fields: [String: Any] = [:]) -> [String: Any] {
            var item = fields
            inspector.inspect(element, frame: frame ?? drawnFrameInRoot(element), path: "@0.1", question: question, item: &item)
            return item
        }
    }

    @MainActor func testColorQuestionSkipsMeasuringTextAndSourceIsAttached() async throws {
        let host = try Host(#"VStack { VStack { Text("row").frame(width: 50, height: 12).id("row") }.id("inside") }.id("outer")"#)
        let row = try host.element("row")
        host.activeElement = row
        let color = host.row(row, question: "Which COLOUR?")
        XCTAssertNil(color["focused"])
        XCTAssertTrue(host.measured.isEmpty)
        XCTAssertNotNil(host.row(row, question: "What size?")["source"])
        XCTAssertEqual(host.row(row)["focused"] as? Bool, true)
    }

    @MainActor func testSecureRowsDoNotExposeLabelsAndKnownSecretsAreRedactedElsewhere() async throws {
        let host = try Host(secureFields)
        let field = try host.element("field")
        XCTAssertTrue(field.style.secure)
        XCTAssertNil(host.row(field, fields: ["secure": true])["label"])
        let caption = try host.element("caption")
        let secure = host.row(caption, fields: ["secure": true])
        XCTAssertNil(secure["label"])
        XCTAssertNil(secure["measurement"])
        XCTAssertTrue(host.measured.isEmpty)
        XCTAssertEqual(host.row(caption)["label"] as? String, "<redacted>")
    }

    func testProbeFlattensGeometryAndDropsOnlyRowsOutsideDecodeLimits() {
        let frame = [2, 3, 5, 7]
        let rows: [[String: Any]] = [["frame": frame], ["large": String(repeating: "a", count: 192001)], ["id": "last"]]
        XCTAssertEqual(inspectionValues(rows), [
            .record(["frame": .list(frame.map(Value.int)), "x": .int(2), "y": .int(3), "width": .int(5), "height": .int(7)]),
            .record(["id": .string("last")])
        ])
    }

    @MainActor private func tree(_ host: Host, _ query: ElementInspectionQuery) -> [String] {
        host.inspector.inspectionTree(query).map { "\($0["depth"]!) \($0["id"] as? String ?? "\($0["kind"]!)")" }
    }

    private let secureFields = """
    state pin = "sample-code"
    state name = "\(String(repeating: "x", count: 300))"
    VStack {
        TextField("Code", text: $pin).secure().accessibility(label: "private label").id("field")
        Text("Sample").accessibility(label: pin).id("caption")
        TextField("Name", text: $name).id("name")
    }
    """
    private let nested = """
    VStack {
        if true { Text("a").id("a") }
        VStack { Text("b").id("b") Text("c").hidden(true).id("c") }.id("box")
        Text("d").opacity(0.5).onTap { }.id("d")
    }.id("root")
    """

    @MainActor func testTheTreeSkipsTransparentLevelsAndHiddenElements() async throws {
        let host = try Host(nested)
        XCTAssertEqual(tree(host, .init(limit: 50)), ["0 root", "1 a", "1 box", "2 b", "1 d"])
        XCTAssertEqual(tree(host, .init(limit: 50, details: true)), ["0 root", "1 a", "1 box", "2 b", "2 c", "1 d"])
        XCTAssertEqual(tree(host, .init(limit: 3)), ["0 root", "1 a", "1 box"])
        XCTAssertTrue(tree(host, .init(limit: 0)).isEmpty)
        let rows = host.inspector.inspectionTree(.init(limit: 50))
        XCTAssertEqual(rows.last?["tappable"] as? Bool, true)
        XCTAssertNil(rows.first?["path"])
    }

    @MainActor func testOneElementIsFoundByIdOrPathAndAQuestionStopsAtIt() async throws {
        let host = try Host(nested)
        XCTAssertEqual(tree(host, .init(limit: 50, details: true, element: "box")), ["0 box", "1 b", "1 c"])
        let path = try XCTUnwrap(host.inspector.inspectionTree(.init(limit: 50, details: true, element: "box")).first?["path"] as? String)
        XCTAssertEqual(tree(host, .init(limit: 50, details: true, element: path)), ["0 box", "1 b", "1 c"])
        XCTAssertEqual(tree(host, .init(limit: 50, details: true, element: "box", question: "size?")), ["0 box"])
        XCTAssertTrue(tree(host, .init(limit: 50, details: true, element: "nope")).isEmpty)
    }

    @MainActor func testASpentBudgetMarksTheLastRow() async throws {
        let host = try Host("VStack { for i in range(40) { Text(\"row \\(i)\").id(\"r\\(i)\") } }.id(\"root\")")
        let short = host.inspector.inspectionTree(.init(limit: 100, details: true, tokens: 256))
        XCTAssertGreaterThan(short.count, 1)
        XCTAssertLessThan(short.count, 41)
        XCTAssertEqual(short.last?["more"] as? Bool, true)
        XCTAssertNil(short.first?["more"])
        let whole = host.inspector.inspectionOfEverything()
        XCTAssertEqual(whole.count, 41)
        XCTAssertNil(whole.last?["more"])
    }

    @MainActor func testSecretsStayOutOfTheTreeAndTextIsCut() async throws {
        let host = try Host(secureFields)
        let rows = host.inspector.inspectionTree(.init(limit: 50, details: true))
        let pin = try XCTUnwrap(rows.first { $0["id"] as? String == "field" }), name = try XCTUnwrap(rows.first { $0["id"] as? String == "name" })
        XCTAssertEqual(pin["secure"] as? Bool, true)
        XCTAssertEqual(pin["text"] as? String, "<redacted>")
        XCTAssertNil(pin["value"])
        XCTAssertEqual(rows.first { $0["id"] as? String == "caption" }?["label"] as? String, "<redacted>")
        XCTAssertEqual((name["text"] as? String)?.count, 256)
        XCTAssertNotNil(name["value"])
        XCTAssertEqual((host.inspector.inspectionTree(.init(limit: 50)).last?["text"] as? String)?.count, 300)
    }

    func testInspectionLimits() {
        var rows = Array(repeating: [String: Any](), count: 5001)
        ElementInspectionLimits.markTruncated(&rows, limit: 5001)
        XCTAssertEqual(rows.count, 5000)
        XCTAssertEqual(rows.last?["more"] as? Bool, true)
        XCTAssertEqual(ElementInspectionQuery(limit: 1, tokens: 1).budget, 768)
        XCTAssertEqual(ElementInspectionQuery(limit: 1, tokens: 70000).budget, 192000)
        XCTAssertEqual(ElementInspectionQuery(limit: 1, tokens: 1, analysis: true).budget, 8 << 20)
        XCTAssertEqual(ElementInspectionLimits.coordinate(.infinity), 0)
        XCTAssertEqual(ElementInspectionLimits.coordinate(-2000000), -1000000)
    }
}
