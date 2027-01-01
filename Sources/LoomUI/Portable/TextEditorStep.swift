import CLoomBridge
import Foundation
import LoomBridge
import LoomCore

enum TextEditorStep {
    enum History: UInt8 {
        case undo = 13, redo, breakGroup
        case beginGroup = 19, endGroup, continueHistory = 22
    }
    enum Edit: UInt8 { case restyle = 17, replace, propose = 24, reset = 33 }
    case select(LoomEditorPose, Bool)
    case key(LoomInputEvent, Bool)
    case movement(String, deleting: Bool)
    case click(CGPoint, Int, Bool, NSRange?)
    case type(NSRange, String, clause: NSRange?)
    case drop(NSRange, Int, Bool)
    case edit(Edit, NSRange, NSAttributedString)
    case unmark, cancel
    case answer(UInt64, Bool)
    case filtered(UInt64?, NSRange)
    case checkWord(Bool, UInt64)
    case correct(NSRange, String, UInt64)
    case history(History)
    case register(UInt64, owner: UInt64?), clearHistory(UInt64?)

    var payload: (replacement: NSAttributedString?, carriesTyping: Bool) {
        switch self {
        case let .edit(kind, _, text): return (text, kind == .restyle)
        case .type: return (nil, true)
        default: return (nil, false)
        }
    }

    func write(_ tail: inout TextEditorPacket, editor: LoomTextEditor?) -> (UInt8, NSRange, [UInt16]) {
        let ask = editor?.shouldChangeText != nil, filter = editor?.selectionFilter != nil
        let windows = editor?.lines.system == .windows
        switch self {
        case let .key(event, host):
            tail.count(Int(event.keyCode))
            tail.byte(TextEditorKeys.letter(event))
            tail.count(Int(truncatingIfNeeded: event.eventModifiers.rawValue))
            tail.flag(host)
            tail.number(editor?.pageHeight ?? 0)
            tail.flag(windows)
            tail.flag(ask)
            tail.flag(filter)
            return (27, .init(), [])
        case let .movement(name, deleting):
            tail.text(name)
            if !deleting { tail.number(editor?.pageHeight ?? 0) }
            tail.flag(windows)
            tail.flag(deleting ? ask : filter)
            return (deleting ? 29 : 28, .init(), [])
        case let .click(point, count, extend, origin):
            tail.point(point)
            tail.byte(UInt8(count))
            tail.flag(extend)
            tail.some(origin) { $0.range($1) }
            tail.flag(filter)
            return (30, .init(), [])
        case let .select(pose, user):
            tail.count(pose.anchor)
            tail.count(pose.head)
            tail.flag(pose.isUpstream)
            tail.some(pose.hasGoal ? CGPoint(x: pose.x, y: pose.y) : nil) { $0.point($1) }
            return (user && filter ? 32 : 7, .init(), [])
        case let .type(old, string, clause):
            let units = Array(string.utf16)
            tail.flag(old.location != NSNotFound)
            if let clause {
                tail.range(clause.location == NSNotFound ? NSRange(location: units.count, length: 0) : clause)
            }
            tail.flag(ask)
            return (clause == nil ? 9 : 8, old.location == NSNotFound ? .init() : old, units)
        case let .drop(source, target, moving):
            tail.count(target)
            tail.flag(moving)
            return (26, source, [])
        case let .edit(kind, old, value):
            return (kind.rawValue, old, kind == .restyle ? [] : Array(value.string.utf16))
        case .unmark:
            tail.flag(ask)
            return (10, .init(), [])
        case .cancel: return (11, .init(), [])
        case let .answer(id, accepted):
            tail.bits(id)
            tail.flag(accepted)
            return (12, .init(), [])
        case let .filtered(id, selection):
            tail.some(id) { $0.bits($1) }
            tail.bits(UInt64(bitPattern: Int64(selection.location)))
            tail.bits(UInt64(bitPattern: Int64(selection.length)))
            return (31, .init(), [])
        case let .correct(word, guess, token):
            tail.bits(token)
            tail.flag(editor?.isAutomaticQuoteSubstitutionEnabled == true)
            tail.flag(ask)
            return (23, word, Array(guess.utf16))
        case let .checkWord(typed, speller):
            tail.flag(typed)
            tail.bits(speller)
            return (25, .init(), [])
        case let .register(id, owner):
            tail.some(owner) { $0.bits($1) }
            tail.bits(id)
            return (21, .init(), [])
        case let .clearHistory(owner):
            tail.some(owner) { $0.bits($1) }
            return (16, .init(), [])
        case let .history(action): return (action.rawValue, .init(), [])
        }
    }
}

struct TextEditorAnswer {
    #if canImport(Darwin)
    typealias Snapshot = NSMutableAttributedString
    #else
    final class Snapshot: NSMutableAttributedString {
        deinit {
            if length > 0 { setAttributes(nil, range: NSRange(location: 0, length: length)) }
        }
    }
    #endif

    typealias Edit = (range: NSRange, text: NSAttributedString)
    let anchor: Int
    let head: Int
    let upstream: Bool
    let goal: CGPoint?
    let marked: NSRange
    let typing: [NSAttributedString.Key: Any]
    let canUndo: Bool
    let canRedo: Bool
    let group: Bool?
    let level: Int
    let action: UInt64?
    let held: [UInt64]
    let change: Edit?
    enum Result {
        case ignored, handled, command(String), continueHistory
        case selection(UInt64, NSRange), question(UInt64, Edit)
        case spelling(Bool, NSRange, LoomBridgeObject?)
    }
    let result: Result

    init?(_ reader: inout LoomRustReader, fields: (Int) -> [NSAttributedString.Key: Any]?) {
        func edit(_ reader: inout LoomRustReader) -> Edit? {
            guard let range = reader.range(), let units = reader.items(minimum: 2, { $0.integer(2).map(UInt16.init) }),
                  let count = reader.count() else { return nil }
            let text = Snapshot(string: String(decoding: units, as: UTF16.self))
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
              let group = reader.some({ $0.flag() }), let level = reader.count(),
              let action = reader.some({ $0.integer(8) }), let held = reader.items(minimum: 8, { $0.integer(8) }),
              let change = reader.some(edit) else { return nil }
        switch reader.byte() {
        case 0: result = .ignored
        case 1: result = .handled
        case 2:
            guard let name = reader.text() else { return nil }
            result = .command(name)
        case 3:
            guard let id = reader.integer(8), let range = reader.range() else { return nil }
            result = .selection(id, range)
        case 4:
            guard let id = reader.integer(8), let proposed = edit(&reader) else { return nil }
            result = .question(id, proposed)
        case 5:
            guard let pending = reader.flag(), let range = reader.range(), let id = reader.integer(8) else { return nil }
            let token = id == 0 ? nil : try? LoomBridgeObject(.init(id: id, length: 0, state: LOOM_BRIDGE_DONE))
            result = .spelling(pending, range, token)
        case 6: result = .continueHistory
        default: return nil
        }
        guard reader.isAtEnd else { return nil }
        (self.anchor, self.head, self.upstream, self.goal) = (anchor, head, upstream, goal)
        self.marked = marked ?? NSRange(location: NSNotFound, length: 0)
        self.typing = typing
        self.group = group
        self.level = level
        (self.action, self.held) = (action, held)
        (canUndo, canRedo, self.change) = (undo, redo, change)
    }
}
