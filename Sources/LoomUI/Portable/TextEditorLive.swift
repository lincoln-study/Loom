import Foundation
import LoomCore

final class NativeTextAttributes: LoomEditorAttributes {
    private(set) var values: [Int: LoomEditorAttribute] = [:]
    private var last = 0

    func number(_ fields: [NSAttributedString.Key: Any], adding: inout [LoomEditorAttribute]) -> Int {
        let dictionary = fields as NSDictionary
        if let match = values.values.first(where: { dictionary.isEqual($0.fields as NSDictionary) }) { return match.number }
        let atom = fields[.attachment] != nil
        let next = atom ? number(fields.filter { $0.key != .attachment }, adding: &adding) : nil
        last += 1
        let entry: LoomEditorAttribute = (last, atom, false, 0, next ?? last, last, fields)
        values[last] = entry
        adding.append(entry)
        return last
    }

    func reset(_ empty: inout LoomEditorEmptyTexts?, adding: inout [LoomEditorAttribute]) { values.removeAll() }
    func release(_ numbers: [Int]) { for number in numbers { values[number] = nil } }
}

extension LoomTextEditor {
    public func restyle(_ change: (NSMutableAttributedString) -> Void) {
        guard lines.live else {
            lines.storage.beginEditing()
            change(lines.storage)
            lines.storage.endEditing()
            return
        }
        let copy = TextEditorStorage(string: "")
        copy.setAttributedString(lines.text)
        var changed: NSRange?
        copy.onChange = { range, _, _ in changed = changed.map { NSUnionRange($0, range) } ?? range }
        let before = characterRevision
        change(copy)
        guard let changed, before == characterRevision, copy.length == length else { return }
        _ = applyStep(.edit(.restyle, changed, copy.attributedSubstring(from: changed)))
    }

    func applyStep(_ step: TextEditorStep) -> Bool {
        guard let answer = lines.send(step) else { return false }
        return receive(answer, for: step)
    }

    func receive(_ answer: TextEditorAnswer, for step: TextEditorStep) -> Bool {
        let wasComposing = composing
        (anchor, head, markedRange) = (answer.anchor, answer.head, answer.marked)
        upstreamIndex = answer.upstream ? head : nil
        verticalGoal = answer.goal
        typingAttributes = answer.typing
        typingChanged = false
        openGroup = answer.group.map { ($0 ? .typing : .deleting, head) }
        if case let .selection(id, proposed) = answer.result {
            let before = editState
            let filtered = selectionFilter?(proposed, selection) ?? proposed
            guard before == editState else { return false }
            return applyStep(.filtered(id, clamp(filtered)))
        }
        if case let .question(id, proposed) = answer.result {
            let before = editState
            let allowed = shouldChangeText?(proposed.range, proposed.text) != false
            guard before == editState else { return false }
            let accept = allowed && isEditable
            let applied = applyStep(.answer(id, accept))
            if !accept, answer.change != nil { textDidChange(andSelection: true) }
            return applied
        }
        if case .answer = step, answer.change == nil { return false }
        if let change = answer.change {
            let range = NSRange(location: change.range.location, length: change.text.length)
            if case .edit(.restyle, _, _) = step {
                mutateText { lines.onEdit?(range, 0, false, true) }
                refresh()
                return true
            }
            let revision = characterRevision
            mutateText { lines.onEdit?(range, range.length - change.range.length, true, true) }
            guard characterRevision == revision + 1 else { return false }
        }
        let committed = editState
        if answer.change != nil || composing || wasComposing { textDidChange(andSelection: true) }
        else { selectionDidChange() }
        return committed == editState
    }
}
