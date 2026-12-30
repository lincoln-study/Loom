@testable import LoomAudio
import LoomCore
import AVFoundation
import CLoomBridge
import LoomCompiler
import LoomUI
import QuartzCore
import XCTest

final class SoundCardTests: XCTestCase {
    private let room = SoundRoom()
    private var places = SoundRoom.places
    private var session: UInt64 = 0
    private let engine = #"Rect().frame(width: 240, height: 160).sound("builtin:engine", loop: true)"#

    override func setUpWithError() throws {
        SoundCard.shared = nil
        LoomAudio.install()
        let answer = LoomStandardLibrary.scopedPluginQueries["audio.source"]
        LoomStandardLibrary.scopedPluginQueries["audio.source"] = { [weak self] args, view in
            if let session = args.first?.asInt { self?.session = UInt64(session) }
            return answer?(args, view) ?? .null
        }
        _ = loom_mixer_sources(&places, places.count)
        try room.engine.enableManualRenderingMode(.offline, format: SoundRoom.stereo, maximumFrameCount: 4096)
    }

    override func tearDown() { LoomAudio.install() }

    private func show(_ source: String) throws -> LoomView {
        let view = LoomView(document: try LoomCompiler.compile(source), frame: CGRect(x: 0, y: 0, width: 240, height: 160), trust: .app)
        view.updateNow()
        return view
    }

    private func levels(_ seconds: Double = 0.3) throws -> (mix: [Float], room: [Float]) {
        let block = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: SoundRoom.stereo, frameCapacity: 480))
        var heard: (mix: [Float], room: [Float]) = ([0, 0], [0, 0]), mix = [Float](repeating: 0, count: 960)
        for _ in 0..<Int(seconds * 100) {
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
            _ = loom_page_audio(session, false, true, true)
            _ = loom_mixer_render(0, &mix, mix.count)
            for (index, sample) in mix.enumerated() { heard.mix[index % 2] += sample * sample }
            let count = loom_mixer_sources(&places, places.count)
            guard #available(macOS 10.15, *), count > 1 else { continue }
            room.place(places.prefix((count - 1) * 3))
            guard try room.engine.renderOffline(480, to: block) == .success, let sides = block.floatChannelData else { continue }
            for side in 0..<2 {
                for frame in 0..<Int(block.frameLength) { heard.room[side] += sides[side][frame] * sides[side][frame] }
            }
        }
        return heard
    }

    func testAnActionPlaysASoundInTheMix() throws {
        let view = try show("""
        import audio
        on hit() { audio.play("builtin:coin") }
        Rect().frame(width: 240, height: 160)
        """)
        XCTAssertEqual(try levels(0.1).mix, [0, 0])
        XCTAssertTrue(view.handle("hit"))
        let heard = try levels()
        XCTAssertGreaterThan(heard.mix[0], 0.1)
        XCTAssertEqual(heard.room, [0, 0])
    }

    func testABinauralSoundComesFromItsSideThroughTheNodeOfApple() throws {
        guard #available(macOS 10.15, *) else { return }
        for x in [-8, 8] {
            try autoreleasepool {
                let view = try show("""
                Scene3D(camera: .perspective(position: [0, 0, 1], target: [0, 0, 0])) {
                    Mesh(.box).position([\(x), 0, 0]).sound("builtin:coin", loop: true)
                }.frame(width: 240, height: 160).audio(spatial: "hrtf")
                """)
                let heard = try levels()
                let (near, far) = x < 0 ? (heard.room[0], heard.room[1]) : (heard.room[1], heard.room[0])
                XCTAssertEqual(heard.mix, [0, 0])
                XCTAssertGreaterThan(near, far * 1.5)
                XCTAssertGreaterThan(far, 0)
                withExtendedLifetime(view) {}
            }
            _ = try levels(0.1)
            XCTAssertEqual(try levels(0.1).room, [0, 0])
        }
    }

    func testThePageDoesNotWaitForTheCard() throws {
        let card = SoundCard()
        SoundCard.shared = card
        defer { SoundCard.shared = nil }
        let view = try show("""
        import audio
        on hit() { audio.play("builtin:coin") }
        Rect().frame(width: 240, height: 160).sound("builtin:engine", loop: true).audio(volume: 0)
        """)
        var longest = 0.0
        func timed(_ work: () -> Void) -> Double {
            let began = CACurrentMediaTime()
            work()
            let passed = CACurrentMediaTime() - began
            longest = max(longest, passed)
            return passed
        }
        func waitForTheCard() -> Bool {
            let end = CACurrentMediaTime() + 3
            while CACurrentMediaTime() < end {
                if card.queue.sync(execute: { card.output?.isRunning == true }) { return true }
                _ = timed { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.002)) }
            }
            return false
        }
        XCTAssertTrue(view.handle("hit"))
        guard waitForTheCard() else { throw XCTSkip("no audio output on this machine") }
        card.queue.sync { card.output?.stopHardware() }
        longest = 0
        XCTAssertLessThan(timed { _ = view.handle("hit") }, 0.025)
        XCTAssertTrue(waitForTheCard())
        XCTAssertLessThan(longest, 0.1)
    }

    func testASoundStopsWhenItsPageIsReplacedOrClosed() throws {
        let quiet = try LoomCompiler.compile("Text(\"Quiet\")")
        for closes in [false, true] {
            var view: LoomView? = try autoreleasepool { try show(engine) }
            XCTAssertGreaterThan(try levels().mix[0], 0)
            autoreleasepool {
                if closes { view = nil } else { view?.update(context: LoomUIContext(theme: .light, localize: { $0 }), document: quiet) }
            }
            _ = try levels(0.1)
            XCTAssertEqual(try levels().mix, [0, 0], "\(closes)")
        }
    }

    func testPrintWhatAppleTurns() throws {
        guard #available(macOS 10.15, *) else { return }
        for name in ["engine", "coin", "hit"] {
            for x in [-8, 8] {
                try autoreleasepool {
                    let view = try show("""
                    Scene3D(camera: .perspective(position: [0, 0, 1], target: [0, 0, 0])) {
                        Mesh(.box).position([\(x), 0, 0]).sound("builtin:\(name)", loop: true)
                    }.frame(width: 240, height: 160).audio(spatial: "hrtf")
                    """)
                    for window in 0..<3 {
                        let heard = try levels(0.1)
                        print("ROOM page \(name) x \(x) window \(window) left \(heard.room[0]) right \(heard.room[1]) mix \(heard.mix) place \(places.prefix(6)) lanes \(loom_mixer_sources(&places, places.count) - 1)")
                    }
                    withExtendedLifetime(view) {}
                }
                print("ROOM after \(name) x \(x) \(try levels(0.2).room)")
            }
        }
        for frequency in [27.5, 55, 110, 220, 440, 1000, 2000, 4000, 8000] {
            for x in [Float(-1), 1] {
                let engine = AVAudioEngine(), node = AVAudioEnvironmentNode()
                try engine.enableManualRenderingMode(.offline, format: SoundRoom.stereo, maximumFrameCount: 4096)
                engine.attach(node)
                engine.connect(node, to: engine.mainMixerNode, format: SoundRoom.stereo)
                var frame = 0
                let voice = AVAudioSourceNode(format: SoundRoom.mono) { _, _, frames, list in
                    guard let samples = list.pointee.mBuffers.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
                    for index in 0..<Int(frames) {
                        samples[index] = Float(sin(2 * Double.pi * frequency * Double(frame) / 48_000)) * 0.2
                        frame += 1
                    }
                    return noErr
                }
                voice.renderingAlgorithm = .HRTFHQ
                engine.attach(voice)
                engine.connect(voice, to: node, fromBus: 0, toBus: 31, format: SoundRoom.mono)
                voice.position = AVAudio3DPoint(x: x, y: 0, z: 0)
                try engine.start()
                let block = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: SoundRoom.stereo, frameCapacity: 480))
                var sums: [Float] = [0, 0]
                for _ in 0..<50 {
                    guard try engine.renderOffline(480, to: block) == .success, let sides = block.floatChannelData else { continue }
                    for side in 0..<2 {
                        for index in 0..<Int(block.frameLength) { sums[side] += sides[side][index] * sides[side][index] }
                    }
                }
                engine.stop()
                print("ROOM apple \(frequency) Hz x \(x) left \(sums[0]) right \(sums[1])")
            }
        }
    }
}
