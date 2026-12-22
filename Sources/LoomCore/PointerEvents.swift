import Foundation

package struct LoomEventPhase: OptionSet {
    package let rawValue: UInt
    package init(rawValue: UInt) { self.rawValue = rawValue }

    package static let began = LoomEventPhase(rawValue: 0x1)
    package static let stationary = LoomEventPhase(rawValue: 0x2)
    package static let changed = LoomEventPhase(rawValue: 0x4)
    package static let ended = LoomEventPhase(rawValue: 0x8)
    package static let cancelled = LoomEventPhase(rawValue: 0x10)
    package static let mayBegin = LoomEventPhase(rawValue: 0x20)
}

package struct LoomModifierFlags: OptionSet {
    package let rawValue: UInt
    package init(rawValue: UInt) { self.rawValue = rawValue }

    package static let shift = LoomModifierFlags(rawValue: 1 << 17)
    package static let control = LoomModifierFlags(rawValue: 1 << 18)
    package static let option = LoomModifierFlags(rawValue: 1 << 19)
    package static let command = LoomModifierFlags(rawValue: 1 << 20)

    package var names: Value {
        var list: [Value] = []
        if contains(.shift) { list.append("shift") }
        if contains(.command) { list.append("cmd") }
        if contains(.option) { list.append("option") }
        if contains(.control) { list.append("ctrl") }
        return .list(list)
    }
}

package struct LoomPinchEvent {
    package enum Kind {
        case magnify
        case rotate
    }

    package let kind: Kind
    package let location: CGPoint
    package let phase: LoomEventPhase
    package let amount: CGFloat

    package init(kind: Kind, location: CGPoint, phase: LoomEventPhase, amount: CGFloat) {
        self.kind = kind
        self.location = location
        self.phase = phase
        self.amount = amount
    }
}

package struct LoomScrollEvent {
    package let location: CGPoint
    package let phase: LoomEventPhase
    package let momentum: LoomEventPhase
    package let dx: CGFloat
    package let dy: CGFloat
    package let timestamp: TimeInterval
    package let precise: Bool
    package let modifiers: LoomModifierFlags
    package let inverted: Bool

    package init(location: CGPoint, phase: LoomEventPhase, momentum: LoomEventPhase, dx: CGFloat, dy: CGFloat, timestamp: TimeInterval,
                 precise: Bool, modifiers: LoomModifierFlags, inverted: Bool) {
        self.location = location
        self.phase = phase
        self.momentum = momentum
        self.dx = dx
        self.dy = dy
        self.timestamp = timestamp
        self.precise = precise
        self.modifiers = modifiers
        self.inverted = inverted
    }
}

package enum LoomInputEvent {
    case keyDown(escape: Bool, modifiers: LoomModifierFlags)
    case mouseDown(modifiers: LoomModifierFlags, inWindow: Bool)
    case rightMouseDown
    case mouseMoved(dx: CGFloat, dy: CGFloat)
    case scrollWheel(LoomScrollEvent)
    case pinch(LoomPinchEvent)
    case swipe
}

package protocol LoomEventMonitor: AnyObject {
    func cancel()
}
