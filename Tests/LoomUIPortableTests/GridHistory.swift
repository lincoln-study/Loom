import Foundation
@testable import LoomUI

final class GridHistory: TextEditorHistory {
    private typealias Action = (ObjectIdentifier?, () -> Void)
    static let limit = 100
    weak var editor: LoomTextEditor?
    private var past: [[Action]] = []
    private var future: [[Action]] = []
    private var current: [Action] = []
    private var undoing = false
    private var applying = false
    private(set) var groupingLevel = 0

    var canUndo: Bool { editor?.allowsHistoryChanges?() != false && (!past.isEmpty || editor?.openGroup != nil) }
    var canRedo: Bool { editor?.allowsHistoryChanges?() != false && !future.isEmpty }

    func beginUndoGrouping() { groupingLevel += 1 }

    func endUndoGrouping() {
        guard groupingLevel > 0 else { return }
        groupingLevel -= 1
        guard groupingLevel == 0, !current.isEmpty else { return }
        if undoing { future.append(current) } else { past.append(current) }
        if past.count > Self.limit { past.removeFirst() }
        current = []
    }

    func register(for owner: GridEditor, _ action: @escaping (LoomTextEditor) -> Void) {
        owner.histories.append(self)
        register(owner: owner) { [weak owner] in
            if let owner { action(owner) }
        }
    }

    func register(owner: LoomTextEditor? = nil, _ action: @escaping () -> Void) {
        if !applying { future.removeAll() }
        beginUndoGrouping()
        current.append((owner.map(ObjectIdentifier.init), action))
        endUndoGrouping()
    }

    func record(_ range: NSRange, replacing removed: NSRange, in source: NSAttributedString, selection: NSRange) {
        let text = (source.string as NSString).substring(with: removed)
        var runs: [(NSRange, [NSAttributedString.Key: Any])] = []
        source.enumerateAttributes(in: removed, options: []) { fields, part, _ in
            runs.append((NSRange(location: part.location - removed.location, length: part.length), fields))
        }
        register(owner: editor) { [weak editor] in
            let saved = NSMutableAttributedString(string: text)
            for (part, fields) in runs { saved.setAttributes(fields, range: part) }
            editor?.applyHistory(range: range, text: saved, selection: selection)
        }
    }

    func undo() { apply(true) }
    func redo() { apply(false) }

    private func apply(_ undo: Bool) {
        guard !applying, editor?.allowsHistoryChanges?() != false else { return }
        editor?.breakUndoCoalescing()
        guard let actions = undo ? past.popLast() : future.popLast() else { return }
        (applying, undoing) = (true, undo)
        beginUndoGrouping()
        for action in actions.reversed() { action.1() }
        endUndoGrouping()
        (applying, undoing) = (false, false)
        editor?.onHistoryApplied?()
    }

    func removeAllActions() {
        past = []
        future = []
        current = []
    }

    func removeActions(of editor: LoomTextEditor) {
        let id = ObjectIdentifier(editor)
        current.removeAll { $0.0 == id }
        past = past.map { $0.filter { $0.0 != id } }.filter { !$0.isEmpty }
        future = future.map { $0.filter { $0.0 != id } }.filter { !$0.isEmpty }
    }
}
