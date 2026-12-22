import Foundation
import LoomCore

struct LoomEventPhase: OptionSet {
    let rawValue: UInt

    static let began = LoomEventPhase(rawValue: 0x1)
    static let stationary = LoomEventPhase(rawValue: 0x2)
    static let changed = LoomEventPhase(rawValue: 0x4)
    static let ended = LoomEventPhase(rawValue: 0x8)
    static let cancelled = LoomEventPhase(rawValue: 0x10)
    static let mayBegin = LoomEventPhase(rawValue: 0x20)
}

struct LoomModifierFlags: OptionSet {
    let rawValue: UInt

    static let shift = LoomModifierFlags(rawValue: 1 << 17)
    static let control = LoomModifierFlags(rawValue: 1 << 18)
    static let option = LoomModifierFlags(rawValue: 1 << 19)
    static let command = LoomModifierFlags(rawValue: 1 << 20)

    var names: Value {
        var list: [Value] = []
        if contains(.shift) { list.append("shift") }
        if contains(.command) { list.append("cmd") }
        if contains(.option) { list.append("option") }
        if contains(.control) { list.append("ctrl") }
        return .list(list)
    }
}

struct LoomPinchEvent {
    enum Kind {
        case magnify
        case rotate
    }

    let kind: Kind
    let location: CGPoint
    let phase: LoomEventPhase
    let amount: CGFloat
}

protocol LoomEventMonitor: AnyObject {
    func cancel()
}
