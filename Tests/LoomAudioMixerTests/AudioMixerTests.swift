import Foundation
import LoomAudioPayload
@testable import LoomAudio
import LoomUI
import XCTest

private final class SlowOutput: LoomAudioDevice {
    var isRendering = false
    func start() -> Bool { true }
    func pause() {}
}

final class AudioMixerTests: XCTestCase {
    private let mixer = LoomAudioMixer(offline: true)
    private lazy var engine = LoomAudioEngine(offline: true, driver: mixer)
    private lazy var session = LoomAudioSession(engine: engine)

    private func render(_ seconds: Double) -> (left: [Float], right: [Float]) {
        var left: [Float] = [], right: [Float] = []
        var remaining = Int(seconds * LoomAudioEngine.sampleRate)
        while remaining > 0 {
            let count = min(LoomAudioEngine.offlineChunk, remaining)
            XCTAssertTrue(engine.pump(frames: count))
            for index in 0..<count {
                left.append(mixer.rendered[index * 2])
                right.append(mixer.rendered[index * 2 + 1])
            }
            session.update()
            remaining -= count
        }
        return (left, right)
    }

    private func level(_ samples: [Float]) -> Float {
        (samples.reduce(0) { $0 + $1 * $1 } / Float(max(1, samples.count))).squareRoot()
    }

    private func crossings(_ samples: [Float]) -> Int { zip(samples, samples.dropFirst()).filter { $0 < 0 && $1 >= 0 }.count }

    private func tone(_ name: String = "tone", hertz: Double = 440, seconds: Double = 1, rate: Int = 48000, amplitude: Float = 0.5) -> LoomAudioClip {
        let samples = (0..<Int(seconds * Double(rate))).map { amplitude * Float(sin(2 * .pi * hertz * Double($0) / Double(rate))) }
        return LoomAudioClip(name: name, samples: samples, channels: 1, sourceRate: rate)
    }

    func testASoundPlaysOnBothSidesAndEnds() {
        XCTAssertTrue(session.play(tone(seconds: 0.5)))
        let sound = render(0.5)
        XCTAssertEqual(level(sound.left), 0.354, accuracy: 0.01)
        XCTAssertEqual(sound.left, sound.right)
        XCTAssertEqual(level(render(0.2).left), 0, accuracy: 0.001)
        XCTAssertEqual(session.activeVoices, 0)
    }

    func testAClipAtAnotherRateKeepsItsPitchAndLength() {
        session.play(tone(hertz: 1000, rate: 22050))
        let sound = render(1.1).left
        XCTAssertEqual(crossings(sound), 1000, accuracy: 2)
        XCTAssertEqual(level(Array(sound[4800..<43200])), 0.354, accuracy: 0.01)
        XCTAssertEqual(level(Array(sound[48100...])), 0, accuracy: 0.001)
    }

    func testPitchChangesTheFrequencyAndTheLength() {
        session.play(tone(hertz: 500), pitch: 2)
        let sound = render(1).left
        XCTAssertEqual(crossings(Array(sound[..<24000])), 500, accuracy: 2)
        XCTAssertEqual(level(Array(sound[24100...])), 0, accuracy: 0.001)
    }

    func testPanMovesASoundToOneSide() {
        session.play(tone(), pan: 1)
        let sound = render(0.2)
        XCTAssertEqual(level(sound.left), 0, accuracy: 0.001)
        XCTAssertEqual(level(sound.right), 0.354, accuracy: 0.01)
    }

    func testAPositionalSoundFollowsTheListener() {
        session.setListener3D(LoomAudioListener(position: .zero, forward: SIMD3(0, 0, -1), up: SIMD3(0, 1, 0)))
        session.play(tone("near", seconds: 2), at: SIMD3(1, 0, 0), spatial3D: true)
        let right = render(0.2)
        XCTAssertGreaterThan(level(right.right), 0.3)
        XCTAssertLessThan(level(right.left), 0.01)
        session.setListener3D(LoomAudioListener(position: SIMD3(5, 0, 0), forward: SIMD3(0, 0, -1), up: SIMD3(0, 1, 0)))
        _ = render(0.05)
        let left = render(0.2)
        XCTAssertLessThan(level(left.right), 0.01)
        XCTAssertEqual(level(left.left), 0.354 / 4, accuracy: 0.01)
    }

    func testALoopHasNoGapOrClick() {
        session.play(tone(hertz: 480, seconds: 0.1), key: "loop", loop: true)
        let sound = render(1).left
        let largest = zip(sound, sound.dropFirst()).map { abs($1 - $0) }.max() ?? 1
        XCTAssertLessThan(largest, 0.5 * 2 * .pi * 480 / 48000 * 1.05)
        XCTAssertEqual(level(sound), 0.354, accuracy: 0.005)
        session.stop(key: "loop", fade: 0.1)
        _ = render(0.2)
        XCTAssertEqual(level(render(0.1).left), 0)
        XCTAssertFalse(session.isPlaying("loop"))
    }

    private func frameByFrame(_ clip: LoomAudioClip, loop: Bool, from first: Int, mono: Bool, step: Double, count: Int) -> [SIMD2<Float>] {
        let left = clip.samples(channel: 0), right = clip.samples(channel: clip.channels - 1), end = left.count
        func frame(_ index: Int) -> SIMD2<Float> {
            guard loop || (first..<end).contains(index) else { return .zero }
            let index = max(first, index) % end
            return mono ? SIMD2(repeating: (left[index] + right[index]) * 0.5) : SIMD2(left[index], right[index])
        }
        var (place, part) = (first, 0.0)
        var sound: [SIMD2<Float>] = []
        while sound.count < count, loop || place < end {
            let (a, b, c, d) = (frame(place - 1), frame(place), frame(place + 1), frame(place + 2))
            let one = (c - a) * 0.5
            let two = a - b * 2.5 + c * 2 - d * 0.5
            let three = (d - a) * 0.5 + (b - c) * 1.5
            let time = Float(part)
            sound.append(((three * time + two) * time + one) * time + b)
            part += step
            while part >= 1 { (place, part) = (place + 1, part - 1) }
        }
        return sound + [SIMD2<Float>](repeating: .zero, count: count - sound.count)
    }

    func testAVoiceSoundsTheSameInRunsAsFrameByFrame() {
        var seed: UInt32 = 1
        for (length, rate, pitch) in [(1, 48000, 1.0), (2, 44100, 3.7), (3, 96000, 0.8), (700, 48000, 1), (1024, 44100, 1), (1025, 48000, 1.3), (3000, 22050, 0.25), (9000, 96000, 4)] {
            for channels in 1...2 {
                let samples = (0..<(length * channels)).map { _ in
                    seed = seed &* 1_664_525 &+ 1_013_904_223
                    return Float(seed >> 8) / 8_388_608 - 1
                }
                let clip = LoomAudioClip(name: "noise", samples: samples, channels: channels, sourceRate: rate)
                for (loop, mono, first) in [(false, false, 0), (false, true, length / 2), (false, false, length), (true, true, 0), (true, false, length / 2), (true, false, length)] {
                    let reader = LoomAudioReader(clip, loop: loop, from: (Double(first) + 0.5) / Double(rate), mono: mono)
                    var (left, right) = (LoomAudioRamp(0), LoomAudioRamp(1))
                    left.move(to: 0.9)
                    right.move(to: 0.2)
                    var (slowLeft, slowRight) = (left, right)
                    var sound: [SIMD2<Float>] = []
                    for count in [1, 6, 400, 293, 512] {
                        var run = [SIMD2<Float>](repeating: .zero, count: count)
                        reader.add(count, to: &run, rate: pitch, left: &left, right: &right)
                        sound += run
                    }
                    let expected = frameByFrame(clip, loop: loop, from: first, mono: mono, step: Double(rate) / LoomAudioEngine.sampleRate * pitch, count: sound.count)
                        .map { $0 * SIMD2(slowLeft.next(), slowRight.next()) }
                    XCTAssertEqual(sound, expected, "\(length) frames at \(rate), \(channels) channels, loop \(loop), mono \(mono), from \(first)")
                }
            }
        }
    }

    func testMusicCrossfades() {
        session.playMusic(tone("first", hertz: 300, seconds: 4), fade: 0)
        XCTAssertEqual(level(render(0.2).left), 0.354, accuracy: 0.01)
        session.playMusic(tone("second", hertz: 900, seconds: 4), fade: 0.5)
        _ = render(0.6)
        let after = render(0.5).left
        XCTAssertEqual(crossings(after), 450, accuracy: 2)
        XCTAssertEqual(level(after), 0.354, accuracy: 0.01)
        XCTAssertEqual(session.currentMusic, "second")
    }

    func testPauseKeepsThePlaceOfASound() {
        session.play(tone(seconds: 0.4))
        _ = render(0.2)
        session.setUserPaused(true)
        XCTAssertEqual(level(render(1).left), 0)
        session.setUserPaused(false)
        XCTAssertGreaterThan(level(render(0.15).left), 0.3)
        _ = render(0.1)
        XCTAssertEqual(level(render(0.1).left), 0, accuracy: 0.001)
    }

    func testManySoundsStayInRange() {
        for index in 0..<16 { session.play(tone("t\(index)", amplitude: 0.9), limit: 16) }
        let sound = render(0.2).left
        XCTAssertLessThanOrEqual(sound.map(abs).max() ?? 2, 1)
        session.close()
        XCTAssertEqual(level(render(0.1).left), 0)
    }

    private func withSlowOutput(_ body: (SlowOutput, LoomAudioSession) -> Void) {
        let output = SlowOutput()
        LoomAudioMixer.makeDevice = { _ in output }
        defer { LoomAudioMixer.makeDevice = nil }
        let session = LoomAudioSession(engine: LoomAudioEngine(offline: false, driver: LoomAudioMixer(offline: false)))
        body(output, session)
        session.close()
    }

    private func pass(_ seconds: Double, until done: () -> Bool = { false }) {
        let end = Date(timeIntervalSinceNow: seconds)
        while !done(), Date() < end { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01)) }
    }

    private func playing(_ session: LoomAudioSession) -> [String] {
        (session.voices + session.decks).filter { $0.player.isPlaying }.compactMap { $0.clip?.name }
    }

    func testSoundsThatWaitForASlowOutputPlayWhole() {
        withSlowOutput { output, session in
            XCTAssertTrue(session.play(tone("shot", seconds: 0.3)))
            session.playMusic(tone("song", seconds: 0.3), fade: 0, loop: false)
            pass(0.6)
            session.reapIdle()
            output.isRendering = true
            pass(2) { !playing(session).isEmpty }
            session.reapIdle()
            XCTAssertEqual(playing(session), ["shot", "song"])
            XCTAssertEqual(session.decks[session.deck].began, session.engine.now, accuracy: 0.25)
            pass(2) {
                session.reapIdle()
                return playing(session).isEmpty
            }
            XCTAssertEqual(playing(session), [])
            XCTAssertFalse(session.hasActivity)
        }
    }

    func testAPauseDuringTheWaitCountsOnce() {
        withSlowOutput { output, session in
            session.play(tone("shot", seconds: 2))
            pass(0.3)
            session.setUserPaused(true)
            pass(0.6)
            session.setUserPaused(false)
            pass(0.3)
            output.isRendering = true
            pass(2) { !playing(session).isEmpty }
            XCTAssertEqual(playing(session), ["shot"])
            XCTAssertEqual(session.voices[0].ends - session.engine.now, 2.05, accuracy: 0.2)
        }
    }

    func testALoopStoppedDuringTheWaitEndsWithoutTheOutput() {
        withSlowOutput { output, session in
            session.play(tone("engine"), key: "engine", loop: true)
            pass(0.05)
            session.stop(key: "engine", fade: 0.1)
            pass(0.3)
            session.reapIdle()
            XCTAssertFalse(session.hasActivity)
            output.isRendering = true
            pass(0.1)
            XCTAssertEqual(playing(session), [])
        }
    }

    func testAOneShotIsDroppedWhenTheOutputStaysSilent() {
        withSlowOutput { _, session in
            session.play(tone("shot", seconds: 0.1))
            pass(4) { session.engine.droppedStarts == 1 }
            XCTAssertEqual(session.engine.droppedStarts, 1)
            pass(2) { !session.hasActivity }
            XCTAssertFalse(session.hasActivity)
        }
    }

    private func loseOutput(_ session: LoomAudioSession) {
        (session.engine.driver as? LoomAudioMixer)?.deviceLost()
    }

    func testALostOutputKeepsAOneShotOnlyWhileItWaits() {
        withSlowOutput { output, session in
            session.play(tone("shot", seconds: 0.5))
            session.play(tone("engine"), key: "engine", loop: true)
            session.playMusic(tone("song"), fade: 0)
            pass(0.3)
            loseOutput(session)
            output.isRendering = true
            pass(2) { playing(session).count == 3 }
            XCTAssertEqual(playing(session), ["shot", "engine", "song"])
            loseOutput(session)
            pass(0.1)
            XCTAssertEqual(playing(session), ["engine", "song"])
        }
    }

    func testALostOutputDoesNotExtendTheWaitOfAOneShot() {
        withSlowOutput { _, session in
            session.play(tone("shot", seconds: 0.1))
            pass(1.2)
            loseOutput(session)
            XCTAssertEqual(session.activeVoices, 1)
            pass(1.4) { session.engine.droppedStarts == 1 }
            XCTAssertEqual(session.engine.droppedStarts, 1)
        }
    }

    func testAPausedOrClosedSessionKeepsNoOneShotWhenTheOutputIsLost() {
        for close in [false, true] {
            withSlowOutput { output, session in
                session.play(tone("shot", seconds: 0.5))
                pass(0.1)
                if close { session.close() } else { session.setUserPaused(true) }
                loseOutput(session)
                session.setUserPaused(false)
                output.isRendering = true
                pass(0.2)
                XCTAssertEqual(playing(session), [])
                XCTAssertEqual(session.activeVoices, 0)
            }
        }
    }

    func testWithoutADeviceSoundsAreSilentAndLoopsStayWanted() {
        let live = LoomAudioEngine(offline: false, driver: LoomAudioMixer(offline: false))
        let session = LoomAudioSession(engine: live)
        XCTAssertFalse(session.play(tone()))
        XCTAssertFalse(live.isRunning)
        session.close()
    }
}
