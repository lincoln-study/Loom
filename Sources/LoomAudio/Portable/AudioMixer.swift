import Foundation
import LoomCore
import LoomSIMD
import LoomUI

public protocol LoomAudioDevice: AnyObject {
    var isRendering: Bool { get }
    func start() -> Bool
    func pause()
}

public final class LoomAudioMixer: LoomAudioDriver {
    static let rampFrames = 256
    static let blockFrames = 512

    public static var makeDevice: ((LoomAudioMixer) -> LoomAudioDevice?)?

    let offline: Bool
    var reconfigured: (() -> Void)?
    var resumed: (() -> Void)?
    private(set) var isRunning = false
    private(set) var rendered: [Float] = []
    private var device: LoomAudioDevice?
    private let lock = NSLock()
    private var graphs: [LoomAudioMixerGraph] = []

    init(offline: Bool) {
        self.offline = offline
    }

    var failed: Bool { false }

    func makeGraph() -> LoomAudioGraph { LoomAudioMixerGraph(self) }

    func start() -> Bool {
        if !offline {
            if device == nil { device = Self.makeDevice?(self) }
            guard device?.start() == true else { return false }
        }
        isRunning = true
        return true
    }

    func pause() {
        isRunning = false
        device?.pause()
    }

    func stop() {
        pause()
        device = nil
    }

    func isRendering() -> Bool { isRunning && (offline || device?.isRendering == true) }

    func renderOffline(_ frames: Int) -> Int? {
        if rendered.count != frames * 2 { rendered = [Float](repeating: 0, count: frames * 2) }
        render(into: &rendered)
        return frames
    }

    public func deviceLost() {
        isRunning = false
        device = nil
        reconfigured?()
    }

    public func render(into output: inout [Float]) {
        lock.lock()
        defer { lock.unlock() }
        for index in output.indices { output[index] = 0 }
        for graph in graphs { graph.mix(into: &output) }
        for index in output.indices { output[index] = min(1, max(-1, output[index])) }
    }

    func add(_ graph: LoomAudioMixerGraph) {
        locked { graphs.append(graph) }
    }

    func remove(_ graph: LoomAudioMixerGraph) {
        locked { graphs.removeAll { $0 === graph } }
    }

    func locked<T>(_ body: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return body()
    }
}

struct LoomAudioRamp {
    private(set) var current: Float
    private var target: Float
    private var step: Float = 0
    private var left = 0

    init(_ value: Float) {
        current = value
        target = value
    }

    mutating func move(to value: Float) {
        guard value != target else { return }
        target = value
        left = LoomAudioMixer.rampFrames
        step = (value - current) / Float(left)
    }

    mutating func jump(to value: Float) {
        self = LoomAudioRamp(value)
    }

    mutating func next() -> Float {
        guard left > 0 else { return current }
        left -= 1
        current = left == 0 ? target : current + step
        return current
    }
}

final class LoomAudioMixerGraph: LoomAudioGraph {
    private unowned let mixer: LoomAudioMixer
    private var players: [LoomAudioMixerPlayer] = []
    private var master = LoomAudioRamp(1)
    private var effects = LoomAudioRamp(1)
    private var music = LoomAudioRamp(1)
    private var maximumDistance: Float = 60
    private var rolloff: Float = 1
    private var listener = LoomAudioListener(position: .zero, forward: SIMD3(0, 0, -1), up: SIMD3(0, 1, 0))
    private var effectsBlock = [SIMD2<Float>](repeating: .zero, count: LoomAudioMixer.blockFrames)
    private var musicBlock = [SIMD2<Float>](repeating: .zero, count: LoomAudioMixer.blockFrames)

    init(_ mixer: LoomAudioMixer) {
        self.mixer = mixer
    }

    func locked<T>(_ body: () -> T) -> T { mixer.locked(body) }

    func attach() { mixer.add(self) }

    func detach() {
        mixer.remove(self)
        locked {
            for player in players { player.isAttached = false }
            players.removeAll()
        }
    }

    func setVolumes(master: Float, effects: Float, music: Float) {
        locked {
            self.master.move(to: master)
            self.effects.move(to: effects)
            self.music.move(to: music)
        }
    }

    func setDistance(maximum: Float, rolloff: Float) {
        locked { (maximumDistance, self.rolloff) = (maximum, rolloff) }
    }

    func setListener(_ listener: LoomAudioListener) {
        locked { self.listener = listener }
    }

    func makePlayer(_ kind: LoomAudioVoiceKind) -> LoomAudioPlayer {
        let player = LoomAudioMixerPlayer(kind, graph: self)
        locked { players.append(player) }
        return player
    }

    func mix(into output: inout [Float]) {
        let frames = output.count / 2
        var start = 0
        while start < frames {
            let count = min(LoomAudioMixer.blockFrames, frames - start)
            Self.clear(&effectsBlock, count)
            Self.clear(&musicBlock, count)
            for player in players {
                if player.kind == .music {
                    player.mix(into: &musicBlock, count: count, gains: SIMD2(1, 1))
                } else {
                    player.mix(into: &effectsBlock, count: count, gains: gains(for: player))
                }
            }
            addBlocks(count, to: &output, at: start)
            start += count
        }
    }

    private static func clear(_ block: inout [SIMD2<Float>], _ count: Int) {
        for index in 0..<count { block[index] = .zero }
    }

    private func addBlocks(_ count: Int, to output: inout [Float], at start: Int) {
        let (effectsBlock, musicBlock) = (effectsBlock, musicBlock)
        var (effects, music, master) = (effects, music, master)
        for index in 0..<count {
            let frame = (effectsBlock[index] * effects.next() + musicBlock[index] * music.next()) * master.next()
            output[(start + index) * 2] += frame.x
            output[(start + index) * 2 + 1] += frame.y
        }
        (self.effects, self.music, self.master) = (effects, music, master)
    }

    private func gains(for player: LoomAudioMixerPlayer) -> SIMD2<Float> {
        guard player.kind == .spatial else { return Self.balance(player.panned) }
        let offset = player.placed - listener.position
        let distance = simd_length(offset)
        guard distance > 1e-4 else { return Self.equalPower(0) }
        let right = simd_cross(listener.forward, listener.up)
        let length = simd_length(right)
        let side = length > 1e-6 ? simd_dot(offset, right) / (distance * length) : 0
        let reach = min(max(distance, 1), max(1, maximumDistance))
        return Self.equalPower(side) / (1 + rolloff * (reach - 1))
    }

    static func balance(_ pan: Float) -> SIMD2<Float> { SIMD2(min(1, 1 - pan), min(1, 1 + pan)) }

    static func equalPower(_ side: Float) -> SIMD2<Float> {
        let angle = (min(1, max(-1, side)) + 1) * .pi / 4
        return SIMD2(cos(angle), sin(angle))
    }
}

final class LoomAudioMixerPlayer: LoomAudioPlayer {
    let kind: LoomAudioVoiceKind
    var isAttached = true
    private unowned let graph: LoomAudioMixerGraph
    private var reader: LoomAudioReader?
    private var playing = false
    private var level: Float = 1
    private var speed: Float = 1
    private var left = LoomAudioRamp(0)
    private var right = LoomAudioRamp(0)
    private var fresh = true
    fileprivate private(set) var panned: Float = 0
    fileprivate private(set) var placed = SIMD3<Float>.zero

    init(_ kind: LoomAudioVoiceKind, graph: LoomAudioMixerGraph) {
        self.kind = kind
        self.graph = graph
    }

    var volume: Float {
        get { graph.locked { level } }
        set { graph.locked { level = newValue } }
    }

    var pan: Float {
        get { graph.locked { panned } }
        set { graph.locked { panned = newValue } }
    }

    var rate: Float {
        get { graph.locked { speed } }
        set { graph.locked { speed = newValue } }
    }

    var position: SIMD3<Float> {
        get { graph.locked { placed } }
        set { graph.locked { placed = newValue } }
    }

    var usesHRTF = false
    var isPlaying: Bool { graph.locked { playing } }
    var bufferBytes: Int { graph.locked { reader?.bufferBytes ?? 0 } }

    func load(_ clip: LoomAudioClip, loop: Bool, from offset: Double) {
        let made = LoomAudioReader(clip, loop: loop, from: offset, mono: kind == .spatial)
        graph.locked {
            reader = made
            playing = false
            fresh = true
        }
    }

    func play() { graph.locked { playing = true } }
    func pause() { graph.locked { playing = false } }

    func stop() {
        graph.locked {
            playing = false
            reader = nil
        }
    }

    func service() {}

    func mix(into block: inout [SIMD2<Float>], count: Int, gains: SIMD2<Float>) {
        guard playing, let reader else { return }
        let target = gains * level
        if fresh {
            left.jump(to: target.x)
            right.jump(to: target.y)
            fresh = false
        } else {
            left.move(to: target.x)
            right.move(to: target.y)
        }
        reader.add(count, to: &block, rate: Double(kind == .spatial ? speed : 1), left: &left, right: &right)
    }
}

final class LoomAudioReader {
    static let chunk = 1024
    private static let reach = 3

    private let clip: LoomAudioClip
    private let mono: Bool
    private let ratio: Double
    private var fraction = 0.0
    private var head: LoomAudioReadHead
    private var window: [[Float]]
    private var start = 0
    private var end = 1
    private var ended = false

    init(_ clip: LoomAudioClip, loop: Bool, from offset: Double, mono: Bool) {
        self.clip = clip
        self.mono = mono
        ratio = Double(clip.sourceRate) / LoomAudioEngine.sampleRate
        head = LoomAudioReadHead(clip, loop: loop, from: offset)
        window = [[Float]](repeating: [Float](repeating: 0, count: Self.chunk + Self.reach), count: clip.channels)
        _ = refill()
        guard loop else { return }
        for channel in window.indices { window[channel][0] = window[channel][1] }
    }

    var bufferBytes: Int { window.count * (Self.chunk + Self.reach) * 4 }

    func add(_ count: Int, to block: inout [SIMD2<Float>], rate: Double, left: inout LoomAudioRamp, right: inout LoomAudioRamp) {
        let step = ratio * rate
        var index = 0
        while index < count {
            while start + Self.reach >= end {
                guard refill() else { return }
            }
            index = addRun(from: index, to: count, of: &block, step: step, left: &left, right: &right)
        }
    }

    private func addRun(from first: Int, to count: Int, of block: inout [SIMD2<Float>], step: Double, left: inout LoomAudioRamp, right: inout LoomAudioRamp) -> Int {
        let (near, far) = (window[0], window[window.count - 1])
        let last = end - Self.reach, stereo = window.count > 1 && !mono
        var (index, place, part) = (first, start, fraction)
        while index < count, place < last {
            let time = Float(part)
            let value = Self.curve(near, place, time)
            block[index] += SIMD2(value, stereo ? Self.curve(far, place, time) : value) * SIMD2(left.next(), right.next())
            part += step
            if part >= 1 {
                let whole = Int(part)
                part -= Double(whole)
                place += whole
            }
            index += 1
        }
        (start, fraction) = (place, part)
        return index
    }

    @inline(__always)
    private static func curve(_ samples: [Float], _ place: Int, _ t: Float) -> Float {
        let (a, b, c, d) = (samples[place], samples[place + 1], samples[place + 2], samples[place + 3])
        let first = (c - a) * 0.5
        let second = a - b * 2.5 + c * 2 - d * 0.5
        let third = (d - a) * 0.5 + (b - c) * 1.5
        return ((third * t + second) * t + first) * t + b
    }

    private func refill() -> Bool {
        let used = min(start, end), kept = end - used
        for channel in window.indices {
            for index in 0..<kept { window[channel][index] = window[channel][used + index] }
        }
        (start, end) = (start - used, kept)
        guard let part = head.take(Self.chunk) else {
            guard !ended else { return false }
            ended = true
            for channel in window.indices { (window[channel][kept], window[channel][kept + 1]) = (0, 0) }
            end += 2
            return true
        }
        for channel in window.indices { clip.read(channel: channel, from: part.lowerBound, count: part.count, into: &window[channel], at: kept) }
        if mono, window.count > 1 {
            for index in kept..<(kept + part.count) { window[0][index] = (window[0][index] + window[1][index]) * 0.5 }
        }
        end += part.count
        return true
    }
}
