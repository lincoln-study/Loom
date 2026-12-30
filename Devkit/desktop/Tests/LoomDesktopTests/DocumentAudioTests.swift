@testable import LoomDesktop
@testable import LoomRenderer
import LoomAudio
import LoomAudioPayload
import LoomCompiler
import LoomNavigation
@testable import LoomUI
import XCTest

final class DocumentAudioTests: ScreenTestCase {
    private final class Tone: LoomAudioAssetSource {
        let audioAssetScope = UUID().uuidString
        var audioAllowed = true
        private let data = LoomAudioPayload(sampleRate: 8000, channels: 1, frames: 800, samples: [Float](repeating: 0.5, count: 800)).encoded()

        func audioPayloadData(named name: String) -> Data? { name == "tone" ? data : nil }
    }

    override var size: CGSize { CGSize(width: 200, height: 100) }
    private let engine = #"Rect().frame(width: 200, height: 100).sound("builtin:engine", loop: true)"#

    override func setUp() { LoomAudio.install() }

    override func tearDown() { Desktop.screen = nil }

    private func show(_ body: String) throws -> Screen {
        let screen = try make(body)
        Desktop.screen = screen
        screen.clock.uptime = { 0 }
        screen.frame(size, scale: 1, time: 0)
        return screen
    }

    private func staged(_ body: String, sounds: LoomAudioAssetSource? = nil) throws -> (stage: DesktopStage, view: LoomView) {
        let before = LoomView.makeSurface, window = LoomViewWindow(size: size)
        addTeardownBlock { LoomView.makeSurface = before }
        DesktopStage.install()
        let stage = try DesktopStage(window, title: "Sound")
        Desktop.screen = stage.screen
        let view = LoomView(document: try LoomCompiler.compile(body), context: LoomUIContext(theme: .light, localize: { $0 }), frame: window.root.bounds, trust: .app)
        view.sounds = sounds
        window.root.addSubview(view)
        for _ in 0..<3 { stage.draw(in: size) }
        return (stage, view)
    }

    private func isSilent(after seconds: Double = 0.1) -> Bool {
        _ = loudest(within: seconds)
        return loudest(within: 0.1) == 0
    }

    func testATapPlaysASound() throws {
        let screen = try show("""
        import audio
        Rect().frame(width: 200, height: 100).onTap { audio.play("builtin:blip") }
        """)
        XCTAssertEqual(loudest(within: 0.1), 0)
        screen.click(CGPoint(x: 50, y: 50))
        screen.frame(size, scale: 1, time: 0.1)
        XCTAssertGreaterThan(loudest(within: 0.3), 0.1)
    }

    func testASoundStopsWhenItsPageIsClosed() throws {
        var screen: Screen? = try show(engine)
        XCTAssertGreaterThan(loudest(within: 0.2), 0.01)
        weak var closed = screen
        Desktop.screen = nil
        screen = nil
        XCTAssertNil(closed)
        XCTAssertTrue(isSilent())
    }

    func testASoundStopsWhenItsPageIsReplaced() throws {
        let (stage, view) = try staged(engine)
        XCTAssertGreaterThan(loudest(within: 0.2), 0.01)
        view.update(context: LoomUIContext(theme: .light, localize: { $0 }), document: try LoomCompiler.compile("Text(\"Quiet\")"))
        stage.draw(in: size)
        XCTAssertTrue(isSilent())
    }

    func testAProgramGivesASoundAndTakesItBack() throws {
        let tone = try Tone()
        let (stage, view) = try staged("""
        state step = 0
        Rect().frame(width: 200, height: 100 - step).sound("tone", loop: true)
        """, sounds: tone)
        XCTAssertGreaterThan(loudest(within: 0.4), 0.1)
        tone.audioAllowed = false
        XCTAssertTrue(isSilent(after: 0.4))
        tone.audioAllowed = true
        view.publish("step", .int(1))
        view.updateNow()
        XCTAssertGreaterThan(loudest(within: 0.4), 0.1)
        withExtendedLifetime(stage) {}
    }

    func testAnotherScreenPausesTheSound() throws {
        let screen = try show(engine)
        XCTAssertGreaterThan(loudest(within: 0.2), 0.01)
        Desktop.screen = nil
        XCTAssertTrue(isSilent(after: 0.4))
        Desktop.screen = screen
        XCTAssertGreaterThan(loudest(within: 0.4), 0.01)
    }

    func testAnEmbeddedDocumentIsSilentWhileItIsNotShown() throws {
        let child = try make("Rect().frame(width: 50, height: 50).sound(\"builtin:hum\", loop: true)")
        let screen = try show("""
        state open = false
        VStack { if open { Media("screen:child").frame(width: 50, height: 50) } }
        """)
        screen.embedded = { $0 == "screen:child" ? child : nil }
        for (frame, open) in [true, false, true].enumerated() {
            screen.change(0) { $0.set("open", .bool(open)) }
            screen.frame(size, scale: 1, time: Double(frame + 1))
            XCTAssertEqual(isSilent(after: 0.4), !open, "\(frame)")
        }
    }

    func testAScrolledViewIsPlacedWhereItIsSeen() throws {
        let screen = try show("""
        ScrollView { VStack(spacing: 0) { Rect().frame(width: 200, height: 300); Rect().frame(width: 50, height: 50).id("horn") } }.frame(width: 200, height: 100)
        """)
        let horn = try XCTUnwrap(screen.element(withId: "horn"))
        let before = screen.absoluteFrame(horn)
        screen.runtime.root.forEachDescendant { if $0.kind == .scroll { $0.scrollOffset.y = 250 } }
        if screen.runtime.root.kind == .scroll { screen.runtime.root.scrollOffset.y = 250 }
        XCTAssertEqual(before.minY, 300)
        XCTAssertEqual(screen.absoluteFrame(horn).minY, 50)
    }
}
