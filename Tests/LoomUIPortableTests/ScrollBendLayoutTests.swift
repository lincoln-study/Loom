import Foundation
import LoomGeometry
import XCTest
@testable import LoomUI

final class ScrollBendLayoutTests: XCTestCase {
    private let size = CGSize(width: 300, height: 400)

    private func place(_ y: CGFloat, on strip: LoomScrollBendLayout.Strip) -> (y: CGFloat, z: CGFloat, w: CGFloat) {
        let t = strip.transform
        return (y * t.m22 + t.m42, y * t.m23 + t.m43, y * t.m24 + t.m44)
    }

    func testTheStripsFormAQuarterCircle() {
        let strips = LoomScrollBendLayout(size).strips
        XCTAssertEqual(strips.count, 8)
        for (index, strip) in strips.enumerated() {
            for (y, part) in [(0, index), (strip.bounds.height, index + 1)] as [(CGFloat, Int)] {
                let angle = CGFloat(part) * .pi / 16
                let point = place(y, on: strip)
                XCTAssertEqual(point.y, 25 * sin(angle), accuracy: 1e-9)
                XCTAssertEqual(point.z, 25 * (1 - cos(angle)), accuracy: 1e-9)
                XCTAssertEqual(point.w, 1 + point.z / 240, accuracy: 1e-9)
            }
            XCTAssertEqual(strip.transform.m11, 1, accuracy: 1e-12)
            XCTAssertEqual(strip.transform.m41, 0)
            XCTAssertEqual(strip.position, CGPoint(x: 150, y: 4))
        }
    }

    func testEachStripShowsTheNextSliceOfTheContent() {
        let layout = LoomScrollBendLayout(size)
        XCTAssertEqual(layout.viewport, CGRect(x: 0, y: 0, width: 300, height: 400))
        XCTAssertEqual(layout.clip, CGRect(x: 0, y: 0, width: 300, height: 379))
        XCTAssertEqual(layout.edge, CGRect(x: 0, y: 375, width: 300, height: 25))
        var top = layout.clip.maxY
        for strip in layout.strips {
            XCTAssertEqual(strip.portal.size, size)
            XCTAssertEqual(-strip.portal.minY, top, accuracy: 1e-9)
            XCTAssertEqual(strip.bounds.width, 300)
            top += strip.bounds.height
        }
    }

    func testAViewportShorterThanTheBendHasAnEmptyClip() {
        let layout = LoomScrollBendLayout(CGSize(width: 300, height: 10))
        XCTAssertEqual(layout.clip, CGRect(x: 0, y: 0, width: 300, height: 0))
        XCTAssertEqual(layout.edge.minY, -15)
        XCTAssertEqual(layout.strips.first?.portal.minY, 0)
    }

    func testTheEdgeFadesOut() {
        let alphas = LoomScrollBendLayout.fadeStops.map(LoomScrollBendLayout.fadeAlpha)
        XCTAssertEqual(LoomScrollBendLayout.fadeStops, [0, 0.2, 0.4, 0.6, 0.8, 1])
        for (alpha, expected) in zip(alphas, [1, 0.96, 0.84, 0.64, 0.36, 0] as [CGFloat]) {
            XCTAssertEqual(alpha, expected, accuracy: 1e-9)
        }
    }
}
