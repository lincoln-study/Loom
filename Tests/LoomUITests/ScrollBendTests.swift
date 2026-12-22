import AppKit
import XCTest
@testable import LoomCompiler
@testable import LoomCore
@testable import LoomUI

final class ScrollBendTests: XCTestCase {
    func testUnavailableGlassTemplatesLeaveTheScrollContentFlat() {
        let available = LoomGlassTemplates.available
        LoomGlassTemplates.available = false
        defer { LoomGlassTemplates.available = available }
        let scroll = ScrollLayer()
        scroll.bendsBottom = true
        XCTAssertTrue(scroll.content.superlayer === scroll)
        XCTAssertTrue(ScrollLayer.holding(scroll.content) === scroll)
    }

    func testTheStripsMatchCoreAnimation() {
        func parts(_ t: CATransform3D) -> [CGFloat] {
            [t.m11, t.m12, t.m13, t.m14, t.m21, t.m22, t.m23, t.m24, t.m31, t.m32, t.m33, t.m34, t.m41, t.m42, t.m43, t.m44]
        }
        let step = CGFloat.pi / 16
        for (index, strip) in LoomScrollBendLayout(CGSize(width: 300, height: 400)).strips.enumerated() {
            let angle = CGFloat(index) * step
            var expected = CATransform3DIdentity
            expected.m34 = 1 / 240
            expected = CATransform3DTranslate(expected, 0, sin(angle) * 25, (1 - cos(angle)) * 25)
            expected = CATransform3DRotate(expected, angle + step / 2, 1, 0, 0)
            for (part, value) in zip(parts(CATransform3D(strip.transform)), parts(expected)) {
                XCTAssertEqual(part, value, accuracy: 1e-12)
            }
        }
    }

    func testBendingKeepsTheScrollContentAttached() throws {
        try XCTSkipIf(LoomLensRuntime.portalType == nil, "Scroll bending needs a supported portal layer")
        let source = """
        state bent = true
        ScrollView {
            VStack(spacing: 0) {
                for i in range(60) { Text("Row \\(i)").frame(height: 40).fillWidth() }
            }
        }.bendsBottom(bent)
        """
        let view = LoomView(document: try LoomCompiler.compile(source), frame: NSRect(x: 0, y: 0, width: 300, height: 400))
        view.updateNow()
        let scroll = try XCTUnwrap(view.firstScroll())
        let layer = try XCTUnwrap(scroll.renderObject as? ScrollLayer)
        XCTAssertTrue(layer.bendsBottom)
        XCTAssertFalse(layer.content.superlayer === layer)
        XCTAssertTrue(ScrollLayer.holding(layer.content) === layer)
        view.runtime.set("bent", .bool(false))
        view.updateNow()
        XCTAssertTrue(layer.content.superlayer === layer)
        XCTAssertTrue(ScrollLayer.holding(layer.content) === layer)
    }
}
