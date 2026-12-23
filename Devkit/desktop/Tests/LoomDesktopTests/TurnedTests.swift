@testable import LoomDesktop
import CLoomHost
import LoomCompiler
import XCTest

final class TurnedTests: XCTestCase {
    private func shot(_ body: String) throws -> Data {
        let screen = try Screen(document: LoomCompiler.compile("ZStack { \(body) }.fillWidth().fillHeight()"), title: "", size: CGSize(width: 160, height: 120), state: [:])
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".png")
        defer { try? FileManager.default.removeItem(at: file) }
        XCTAssertTrue(try Desktop.run(screen, Options(["turned.loom", "--shot", file.path])))
        return try Data(contentsOf: file)
    }

    func testTextTurnsAndMirrors() throws {
        for view in ["Text(\"Turned\").font(24)", "HStack { Text(\"A\") Rect().fill(\"red\").frame(width: 30, height: 20) }", "Text(\"Turned\").mask(\"gradient\")"] {
            let straight = try shot(view), shots = try [".rotation(180)", ".rotation(90)", ".rotation(20)", ".scale(x: -1, y: 1)", ".scale(x: 1, y: -1)"].map { try shot(view + $0) }
            XCTAssertEqual(Set(shots + [straight]).count, 6, view)
            XCTAssertEqual(straight, try shot(view + ".rotation(0)"), view)
        }
    }

    func testAGradientTurnsWithItsView() throws {
        let box = "Rect().gradient(colors: [\"#ff0000\", \"#ff0000\", \"#0000ff\", \"#0000ff\"], stops: [0, 0.5, 0.5, 1], angle: 0).frame(width: 80, height: 40)"
        func halves(_ stack: String, _ colors: [String], _ size: String) throws -> Data {
            try shot("\(stack)(spacing: 0) { \(colors.map { "Rect().fill(\"\($0)\").frame(\(size))" }.joined(separator: " ")) }")
        }
        let reversed = try halves("HStack", ["#0000ff", "#ff0000"], "width: 40, height: 40")
        for half in [".rotation(180)", ".scale(x: -1, y: 1)", ".transform(matrix: [-1, 0, 0, -1, 0, 0])"] { XCTAssertEqual(try shot(box + half), reversed, half) }
        XCTAssertEqual(try shot(box + ".rotation(90)"), try halves("VStack", ["#ff0000", "#0000ff"], "width: 40, height: 40"))
    }

    func testAShadowTurnsWithItsView() throws {
        let plate = "Rect().fill(\"red\").frame(width: 80, height: 20).shadow(radius: 6, y: 8)"
        XCTAssertNotEqual(try shot(plate + ".rotation(180)"), try shot(plate))
        XCTAssertNotEqual(try shot("ZStack { \(plate) }.rotation(30)"), try shot("Rect().fill(\"red\").frame(width: 80, height: 20).rotation(30)"))
    }

    func testARoundedClipTurnsWithItsChildren() throws {
        let clipped = "ZStack { Rect().fill(\"red\").frame(width: 80, height: 80) }.cornerRadius(20).clip().rotation(45)"
        let square = "ZStack { Rect().fill(\"red\").frame(width: 80, height: 80) }.clip().rotation(45)"
        XCTAssertNotEqual(try shot(clipped), try shot(square))
        func framed(_ modifier: String) -> String { "ZStack { Text(\"MMMMMM\").font(60).background(\"red\").rotation(180) }.frame(width: 80, height: 60)\(modifier).clip()" }
        XCTAssertNotEqual(try shot(framed(".cornerRadius(24)")), try shot(framed("")))
    }

    func testAViewThatCannotBeTurnedAsAWholeTurnsItsChildren() throws {
        let label = "Text(\"Turned\").font(24)", emoji = "Text(\"🙂\").opacity(0.01)"
        XCTAssertNotEqual(try shot("VStack { \(label) \(emoji) }.rotation(180)"), try shot("VStack { \(emoji) \(label) }"))
    }

    func testASqueezedViewKeepsItsDetailInFewSizes() {
        guard loom_glass_supported() else { return }
        func size(_ t: Affine) -> Double {
            var canvas = Canvas(), size = 0.0
            canvas.t = t
            _ = canvas.turned(Area(left: 0, top: 0, right: 100, bottom: 100)) { inner, _ in size = inner.t.a }
            return size
        }
        for (across, down, expected) in [(1.0, 0.3, 1.0), (1.02, 0.2, 1), (0.1, 0.5, 0.5), (0.3, 0.7, 11 / 16), (4, 1, 2), (1e-3, 2e-3, 1 / 16)] {
            XCTAssertEqual(size(.scale(across, down)), expected)
            XCTAssertEqual(size(Affine.scale(across, down).then(.rotation(1))), expected)
        }
        XCTAssertEqual(size(Affine.scale(0.3, 0.3).then(.rotation(1))), 0.3, accuracy: 1 / 4096)
    }

    func testAPlaceIsKeptInTheWindowThroughTurns() {
        var canvas = Canvas()
        canvas.t = Affine.rotation(.pi / 2).then(.translation(50, 10))
        let window = canvas.t.apply(7, 3)
        var seen: [(x: Double, y: Double)] = []
        _ = canvas.turned(Area(left: 0, top: 0, right: 100, bottom: 100)) { inner, visible in
            XCTAssertTrue(inner.t.isStraight)
            XCTAssertEqual(visible.left, -10, accuracy: 1e-6)
            XCTAssertEqual(visible.top, -50, accuracy: 1e-6)
            seen.append(inner.place.apply(7, 3))
            var nested = inner
            nested.t = Affine.scale(-1, 1).then(inner.t)
            _ = nested.turned(visible) { deepest, _ in seen.append(deepest.place.apply(-7, 3)) }
            seen.append(inner.unturned.t.apply(7, 3))
        }
        XCTAssertNil(canvas.unturned.frame)
        for point in seen {
            XCTAssertEqual(point.x, window.x, accuracy: 1e-6)
            XCTAssertEqual(point.y, window.y, accuracy: 1e-6)
        }
        XCTAssertEqual(seen.count, loom_glass_supported() ? 3 : 0)
        XCTAssertFalse(Canvas().turned(Area(left: 0, top: 0, right: 1, bottom: 1)) { _, _ in XCTFail() })
    }
}
