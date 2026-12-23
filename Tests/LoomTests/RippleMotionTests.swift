import Foundation
import LoomCompiler
import LoomCore
import XCTest

final class RippleMotionTests: XCTestCase {
    func testTheWaveReachesTheFarthestCorner() throws {
        let bounds = CGRect(x: 10, y: 20, width: 200, height: 40)
        let presses: [(point: CGPoint, corner: CGPoint)] = [
            (CGPoint(x: 40, y: 30), CGPoint(x: 210, y: 60)), (CGPoint(x: 200, y: 30), CGPoint(x: 10, y: 60)),
            (CGPoint(x: 40, y: 55), CGPoint(x: 210, y: 20)), (CGPoint(x: 200, y: 55), CGPoint(x: 10, y: 20)),
        ]
        for (point, corner) in presses {
            let reach = hypot(corner.x - point.x, corner.y - point.y)
            XCTAssertEqual(LoomRippleMotion.radius(from: point, in: bounds), reach, accuracy: 0.0001)
            let wave = try XCTUnwrap(LoomRippleMotion.wave(from: point, in: bounds))
            XCTAssertEqual(wave.midX, point.x, accuracy: 0.0001)
            XCTAssertEqual(wave.midY, point.y, accuracy: 0.0001)
            XCTAssertEqual(wave.width, reach * 2, accuracy: 0.0001)
            XCTAssertEqual(wave.height, reach * 2, accuracy: 0.0001)
        }
    }

    func testAnEmptyViewHasNoWaveAndATinyOneKeepsAPoint() throws {
        XCTAssertNil(LoomRippleMotion.wave(from: .zero, in: CGRect(x: 0, y: 0, width: 0, height: 40)))
        XCTAssertNil(LoomRippleMotion.wave(from: .zero, in: CGRect(x: 0, y: 0, width: 40, height: 0)))
        let tiny = try XCTUnwrap(LoomRippleMotion.wave(from: CGPoint(x: 0.25, y: 0.25), in: CGRect(x: 0, y: 0, width: 0.5, height: 0.5)))
        XCTAssertEqual(tiny, CGRect(x: -0.75, y: -0.75, width: 2, height: 2))
    }

    func testTheWaveKeepsGrowingWhileItFades() {
        XCTAssertEqual(LoomRippleMotion.growDuration, 0.65)
        XCTAssertEqual(LoomRippleMotion.fadeDuration, 0.2)
        XCTAssertEqual(LoomRippleMotion.growTiming, .bezier(0.22, 1, 0.36, 1))
    }

    func testARippleKeepsTheViewsColourAndADisabledViewHasNone() throws {
        let runtime = LoomRuntime(document: try LoomCompiler.compile("""
        VStack {
            Rect().ripple(.accent).onTap { emit("own") }.id("own")
            Rect().onTap { emit("plain") }.id("plain")
            Rect().ripple(.accent).onTap { emit("off") }.disabled(true).id("off")
        }
        """))
        _ = runtime.flush()
        let accent: ColorRef? = ColorRef.token("accent"), track: ColorRef? = ColorRef.token("track")
        let fills: [String: (quiet: ColorRef?, feedback: ColorRef?)] = ["own": (accent, accent), "plain": (nil, track), "off": (nil, nil)]
        var checked = 0
        runtime.root.forEachDescendant { e in
            guard let expected = fills[e.style.id] else { return }
            checked += 1
            XCTAssertEqual(e.rippleFill(feedback: false), expected.quiet, e.style.id)
            XCTAssertEqual(e.rippleFill(feedback: true), expected.feedback, e.style.id)
        }
        XCTAssertEqual(checked, fills.count)
    }
}
