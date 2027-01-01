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
        _ = applyStep(.restyle(changed, copy.attributedSubstring(from: changed)))
    }

    private func changedByDeletion(_ step: TextEditorStep) -> Bool {
        switch step {
        case .key, .delete: return true
        default: return false
        }
    }

    func applyStep(_ step: TextEditorStep) -> Bool {
        guard let answer = lines.send(step) else { return false }
        return receive(answer, for: step)
    }

    func receive(_ answer: TextEditorAnswer, for step: TextEditorStep) -> Bool {
        (anchor, head, markedRange) = (answer.anchor, answer.head, answer.marked)
        upstreamIndex = answer.upstream ? head : nil
        verticalGoal = answer.goal
        typingAttributes = answer.typing
        typingChanged = false
        if let proposed = answer.proposedSelection {
            let before = editState
            let filtered = selectionFilter?(proposed.range, selection) ?? proposed.range
            guard before == editState else { return false }
            return applyStep(.filtered(proposed.id, clamp(filtered)))
        }
        if let question = answer.question {
            let before = editState
            let allowed = shouldChangeText?(question.edit.range, question.edit.text) != false
            guard before == editState else { return false }
            let accepted = applyStep(.answer(question.id, allowed && isEditable))
            if !accepted, answer.change != nil {
                textDidChange()
                selectionDidChange()
            }
            if accepted, case .insert = step { openGroup = (.typing, head) }
            if accepted, changedByDeletion(step) { openGroup = (.deleting, head) }
            return accepted
        }
        let changed = answer.change
        var styleOnly = false
        switch step {
        case .restyle: styleOnly = true
        case .insert where changed != nil: openGroup = (.typing, head)
        case _ where changed != nil && changedByDeletion(step): openGroup = (.deleting, head)
        case .answer where changed == nil: return false
        default: openGroup = nil
        }
        if let change = changed {
            let range = NSRange(location: change.range.location, length: change.text.length)
            mutateText { lines.onEdit?(range, range.length - change.range.length, !styleOnly, true) }
        }
        if styleOnly {
            needsFullRedraw = true
            refresh()
            return true
        }
        if changed != nil || answer.marked.length > 0 || step.endsComposition { textDidChange() }
        selectionDidChange()
        return true
    }
}

private extension TextEditorStep {
    var endsComposition: Bool {
        if case .unmark = self { return true }
        return false
    }
}
