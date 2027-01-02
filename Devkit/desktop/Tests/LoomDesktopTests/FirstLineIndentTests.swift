@testable import LoomDesktop
@testable import LoomRenderer
import LoomCore
import XCTest

final class FirstLineIndentTests: DesktopTextTestCase {
    func testAStreamedTextUncoversFromItsDrawnEdge() throws {
        for rightToLeft in [false, true] {
            let stage = try PaintStage("""
                state word = "one"
                Text(word).color("#000000").textAlign(.trailing).firstLineIndent(39).frame(width: 220).contentTransition("stream")
                """, CGSize(width: 220, height: 40), paper: Ink(1, 1, 1))
            stage.session.engine.rightToLeft = rightToLeft
            func inkWidth(_ time: Double) throws -> Double {
                let image = try XCTUnwrap(TestPNG.decode(stage.shot(time)))
                let columns = (0..<image.width).filter { x in
                    (0..<image.height).contains { y in image.rgb(x, y).r < 128 }
                }
                return Double(try XCTUnwrap(columns.last) - XCTUnwrap(columns.first) + 1)
            }
            let before = try inkWidth(0)
            stage.set("word", .string("one two"))
            XCTAssertEqual(try inkWidth(1), before, accuracy: 3, "\(rightToLeft)")
            XCTAssertGreaterThan(try inkWidth(2), before + 3, "\(rightToLeft)")
        }
    }
}
