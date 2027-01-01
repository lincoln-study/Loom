import CLoomBridge
import Foundation
import LoomBridge
import LoomCore

enum TextEditorStep {
    case select(Int, Int, Bool, CGPoint?, Bool)
    case filtered(UInt64, NSRange)
    case key(LoomInputEvent, Bool, CGFloat, Bool, Bool)
    case move(String, CGFloat, Bool)
    case delete(String, Bool)
    case click(CGPoint, Int, Bool, NSRange?, Bool)
    case mark(NSRange, String, NSRange)
    case insert(NSRange, String, Bool)
    case erase(NSRange, Bool)
    case drop(NSRange, Int, Bool, Bool)
    case propose(NSRange, NSAttributedString)
    case unmark(Bool)
    case cancel
    case answer(UInt64, Bool)
    case checkWord(Bool, UInt64)
    case undo
    case redo
    case breakGroup
    case clearHistory
    case beginGroup
    case endGroup
    case register(UInt64)
    case continueHistory
    case restyle(NSRange, NSAttributedString)
    case replace(NSRange, NSAttributedString, Bool)

    var carriesTyping: Bool {
        switch self {
        case .restyle, .mark, .insert: return true
        default: return false
        }
    }

    var replacement: NSAttributedString? {
        switch self {
        case let .replace(_, text, _), let .restyle(_, text), let .propose(_, text): return text
        default: return nil
        }
    }

    func write(_ packet: inout TextEditorPacket, tail: inout TextEditorPacket, system: LoomSystem) {
        var range = NSRange()
        var units: [UInt16] = []
        switch self {
        case let .key(event, host, height, ask, filter):
            let modifiers = event.eventModifiers
            let text = modifiers.contains(.command) ? event.charactersIgnoringModifiers?.utf8 : nil
            packet.byte(27)
            tail.count(Int(event.keyCode))
            tail.byte(text?.count == 1 ? text?.first ?? 0 : 0)
            tail.count(Int(truncatingIfNeeded: modifiers.rawValue))
            tail.flag(host)
            tail.number(height)
            tail.flag(system == .windows)
            tail.flag(ask)
            tail.flag(filter)
        case let .move(name, height, filter):
            packet.byte(28)
            tail.text(name)
            tail.number(height)
            tail.flag(system == .windows)
            tail.flag(filter)
        case let .delete(name, ask):
            packet.byte(29)
            tail.text(name)
            tail.flag(system == .windows)
            tail.flag(ask)
        case let .click(point, count, extend, origin, filter):
            packet.byte(30)
            tail.point(point)
            tail.byte(UInt8(min(3, max(1, count))))
            tail.flag(extend)
            tail.some(origin) { $0.range($1) }
            tail.flag(filter)
        case let .filtered(id, selection):
            packet.byte(31)
            range = selection
            tail.count(Int(truncatingIfNeeded: id))
            tail.count(Int(id >> 32))
        case let .select(anchor, head, upstream, goal, filter):
            packet.byte(filter ? 32 : 7)
            tail.count(anchor)
            tail.count(head)
            tail.flag(upstream)
            tail.some(goal) { $0.point($1) }
        case let .mark(old, string, clause):
            packet.byte(8)
            if old.location != NSNotFound { range = old }
            units = Array(string.utf16)
            tail.flag(old.location != NSNotFound)
            tail.range(clause.location == NSNotFound ? NSRange(location: units.count, length: 0) : clause)
        case let .insert(old, string, ask):
            packet.byte(9)
            if old.location != NSNotFound { range = old }
            units = Array(string.utf16)
            tail.flag(old.location != NSNotFound)
            tail.flag(ask)
        case let .drop(source, target, moving, ask):
            packet.byte(26)
            range = source
            tail.count(target)
            tail.flag(moving)
            tail.flag(ask)
        case let .erase(old, ask):
            packet.byte(23)
            range = old
            tail.flag(ask)
        case let .propose(old, text):
            packet.byte(24)
            units = Array(text.string.utf16)
            range = old
        case let .unmark(ask):
            packet.byte(10)
            tail.flag(ask)
        case .cancel: packet.byte(11)
        case let .answer(id, accepted):
            packet.byte(12)
            tail.count(Int(truncatingIfNeeded: id))
            tail.count(Int(id >> 32))
            tail.flag(accepted)
        case let .checkWord(typed, speller):
            packet.byte(25)
            tail.flag(typed)
            tail.count(Int(truncatingIfNeeded: speller))
            tail.count(Int(speller >> 32))
        case .undo: packet.byte(13)
        case .redo: packet.byte(14)
        case .breakGroup: packet.byte(15)
        case .clearHistory: packet.byte(16)
        case .beginGroup: packet.byte(19)
        case .endGroup: packet.byte(20)
        case let .register(id):
            packet.byte(21)
            tail.count(Int(truncatingIfNeeded: id))
            tail.count(Int(id >> 32))
        case .continueHistory: packet.byte(22)
        case let .restyle(old, _):
            packet.byte(17)
            range = old
        case let .replace(old, value, remember):
            packet.byte(18)
            range = old
            units = Array(value.string.utf16)
            tail.flag(remember)
        }
        packet.range(range)
        packet.units(units)
    }
}

struct TextEditorAnswer {
    typealias Edit = (range: NSRange, text: NSAttributedString)
    let anchor: Int
    let head: Int
    let upstream: Bool
    let goal: CGPoint?
    let marked: NSRange
    let typing: [NSAttributedString.Key: Any]
    let canUndo: Bool
    let canRedo: Bool
    let action: UInt64?
    let held: [UInt64]
    let change: Edit?
    let correction: (pending: Bool, range: NSRange, token: LoomBridgeObject?)?
    let question: (id: UInt64, edit: Edit)?
    let proposedSelection: (id: UInt64, range: NSRange)?
    enum Key { case ignored, handled, command(String) }
    let key: Key

    init?(_ reader: inout LoomRustReader, step: TextEditorStep, fields: (Int) -> [NSAttributedString.Key: Any]?) {
        func edit(_ reader: inout LoomRustReader) -> Edit? {
            guard let range = reader.range(), let units = reader.items(minimum: 2, { $0.integer(2).map(UInt16.init) }),
                  let count = reader.count() else { return nil }
            let text = NSMutableAttributedString(string: String(decoding: units, as: UTF16.self))
            var start = 0
            for _ in 0..<count {
                guard let length = reader.count(), length <= text.length - start, let number = reader.count(),
                      let values = fields(number) else { return nil }
                text.setAttributes(values, range: NSRange(location: start, length: length))
                start += length
            }
            return start == text.length ? (range, text) : nil
        }
        guard let anchor = reader.count(), let head = reader.count(), let upstream = reader.flag(),
              let goal = reader.some({ $0.point() }), let marked = reader.some({ $0.range() }),
              let number = reader.count(), let typing = fields(number), let undo = reader.flag(), let redo = reader.flag(),
              let action = reader.some({ $0.integer(8) }), let held = reader.items(minimum: 8, { $0.integer(8) }),
              let change = reader.some(edit),
              let proposed = reader.some({ input -> (UInt64, NSRange)? in
                  guard let id = input.integer(8), let range = input.range() else { return nil }
                  return (id, range)
              }), let question = reader.some({ input -> (UInt64, Edit)? in
                  guard let id = input.integer(8), let proposed = edit(&input) else { return nil }
                  return (id, proposed)
              }) else { return nil }
        proposedSelection = proposed
        switch step {
        case .key, .move, .delete, .click:
            switch reader.byte() {
            case 0: key = .ignored
            case 1: key = .handled
            case 2:
                guard let name = reader.text() else { return nil }
                key = .command(name)
            default: return nil
            }
        default: key = .handled
        }
        if case .checkWord = step {
            guard let pending = reader.flag(), let range = reader.range(), let id = reader.integer(8) else { return nil }
            let token = id == 0 ? nil : try? LoomBridgeObject(.init(id: id, length: 0, state: LOOM_BRIDGE_DONE))
            correction = (pending, range, token)
        } else {
            correction = nil
        }
        guard reader.isAtEnd else { return nil }
        (self.anchor, self.head, self.upstream, self.goal) = (anchor, head, upstream, goal)
        self.marked = marked ?? NSRange(location: NSNotFound, length: 0)
        self.typing = typing
        (self.action, self.held) = (action, held)
        (canUndo, canRedo, self.change, self.question) = (undo, redo, change, question)
    }
}
