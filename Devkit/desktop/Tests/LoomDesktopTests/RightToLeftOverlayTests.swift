@testable import LoomDesktop
@testable import LoomRenderer
import LoomCompiler
import LoomCore
import XCTest

final class RightToLeftOverlayTests: DesktopTextTestCase {
    override var size: CGSize { CGSize(width: 420, height: 300) }

    private func shot(_ source: String, _ options: [String], rightToLeft: Bool) throws -> TestPNG.Picture {
        try XCTUnwrap(TestPNG.decode(pictureData(make(source, rightToLeft: rightToLeft), ["--scale", "1"] + options)))
    }

    private func room(_ picture: TestPNG.Picture, _ area: CGRect) throws -> (left: Int, right: Int) {
        let page = picture.rgb(Int(area.minX) + 1, Int(area.minY) + 1)
        let columns = (Int(area.minX)..<Int(area.maxX)).filter { x in
            (Int(area.minY)..<Int(area.maxY)).contains { y in
                let pixel = picture.rgb(x, y)
                return abs(pixel.r - page.r) + abs(pixel.g - page.g) + abs(pixel.b - page.b) > 60
            }
        }
        return (try XCTUnwrap(columns.first) - Int(area.minX), Int(area.maxX) - 1 - (try XCTUnwrap(columns.last)))
    }

    func testTheLinesOfATooltipFollowTheirOwnLanguage() throws {
        let hebrew = "\u{05D4}\u{05D5}\u{05D3}\u{05E2}\u{05D4}", texts = [
            (Array(repeating: hebrew, count: 12).joined(separator: " ") + "\\n" + hebrew, true),
            (Array(repeating: "message", count: 9).joined(separator: " ") + "\\n\(hebrew) ok", false),
        ]
        for (text, startsRight) in texts {
            for rightToLeft in [false, true] {
                let source = "ZStack(alignment: .topLeading) { Rect().fill(\"#ffffff\").fillWidth().fillHeight().tooltip(\"\(text)\") }.fillWidth().fillHeight()"
                let picture = try shot(source, ["--hover", "20,20", "--wait", "1.5"], rightToLeft: rightToLeft)
                let screen = try open("VStack { HStack { Text(\"\(text)\").font(size: 11).lineLimit(20).id(\"text\") }.frame(maxWidth: 300) }"), label = try XCTUnwrap(screen.element(withId: "text"))
                let lines = try screen.letters(label, 0..<text.replacingOccurrences(of: "\\n", with: "\n").utf8.count), last = try XCTUnwrap(lines.last)
                XCTAssertGreaterThan(lines.count, 1)
                let line = CGRect(x: 28, y: 44 + last.minY, width: label.frame.width, height: last.height)
                let room = try room(picture, line.insetBy(dx: -4, dy: 1))
                XCTAssertEqual(startsRight ? room.right : room.left, 4, accuracy: 3, text)
                XCTAssertGreaterThan(startsRight ? room.left : room.right, 40, text)
            }
        }
    }
}
