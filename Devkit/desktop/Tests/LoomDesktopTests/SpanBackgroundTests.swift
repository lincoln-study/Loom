@testable import LoomDesktop
@testable import LoomRenderer
import LoomCompiler
import LoomCore
import XCTest

final class SpanBackgroundTests: DesktopTextTestCase {
    override var size: CGSize { CGSize(width: 320, height: 160) }

    private func laidOut(_ body: String) throws -> (screen: Screen, label: Element) {
        let screen = try open("ZStack(alignment: .topLeading) { \(body) }.font(size: 14).padding(20)")
        var label: Element?
        screen.change(0) { $0.root.forEachDescendant { if $0.kind == .text { label = $0 } } }
        return (screen, try XCTUnwrap(label))
    }

    private func shot(_ body: String) throws -> Data { try pictureData(laidOut(body).screen, ["--scale", "2"]) }

    private func line(_ body: String) throws -> (rect: CGRect, baseline: Double) {
        let (screen, label) = try laidOut(body), text = try XCTUnwrap(screen.hostedPage?.textStyles(label)).text
        return (try XCTUnwrap(screen.letters(label, 0..<text.utf8.count).first), Double(try screen.baseline(label)))
    }

    private func assertPicture(_ spans: String, _ plain: String, _ place: UInt = #line, boxes: (CGRect, Double) -> [(CGRect, radius: Double)]) throws {
        let (rect, baseline) = try line(plain)
        let shapes = boxes(rect, baseline).map { box, radius in
            "Rectangle().fill(.red).cornerRadius(\(radius)).frame(width: \(Double(box.width)), height: \(Double(box.height))).offset(x: \(Double(box.minX)), y: \(Double(box.minY)))"
        }
        let expected = try shot(shapes.joined(separator: "\n") + "\n" + plain)
        XCTAssertNotEqual(expected, try shot(plain), line: place)
        XCTAssertEqual(try shot(spans), expected, line: place)
    }

    func testBackgroundsAreDrawnWhereLoomUIDrawsThem() throws {
        try assertPicture("Text { Span(\"accent\").background(.red) }", "Text(\"accent\")") { line, _ in
            [(CGRect(x: 0, y: line.minY - 1, width: line.width + 4, height: line.height + 2), 4)]
        }
        try assertPicture("Text { Span(\"accent\").badge(.red) }", "Text(\"accent\")") { line, _ in
            [(CGRect(x: 0, y: line.minY - 1, width: line.width + 3, height: line.height + 2), (line.height + 2) / 2)]
        }
        try assertPicture("Text { Span(\"Hiking club\").pill(.red) }", "Text(\"Hiking club\")") { line, baseline in
            let glyphs = Double(line.height).rounded(.down), width = Double(line.width).rounded(.up) + 20
            let top = baseline - (glyphs - (glyphs * 0.12).rounded(.down) * 2) - 2
            return [(CGRect(x: (Double(line.width) - width) / 2, y: top, width: width, height: glyphs + 5), (glyphs + 5) / 2)]
        }
        try assertPicture("Text(spans: [[\"text\": \"One line\", \"background\": \"red\", \"block\": true]])", "Text(\"One line\")") { line, baseline in
            let height = Double(line.height).rounded(.down) + 5, ascent = (baseline - Double(line.minY)).rounded(.down)
            return [(CGRect(x: -5, y: baseline - ascent - 1, width: Double(line.width) + 10, height: height), height / 2)]
        }
    }
}
