import CLoomBridge
import Foundation
import LoomCore

extension LoomTextEditor {
    public func mark(_ text: String, selecting selectedRange: NSRange, replacing replacementRange: NSRange) {
        input(text, replacing: replacementRange, selecting: selectedRange)
    }

    func performInput(_ text: String, replacing requested: NSRange, selecting selectedRange: NSRange?) {
        if lines.live {
            let typing = selectedRange == nil && !composing
            if applyStep(.type(requested, text, clause: selectedRange)), typing { substituteAfterTyping(text) }
            return
        }
        let range = requested.location == NSNotFound ? (composing ? markedRange : selection) : clamp(requested)
        if selectedRange != nil {
            if text.isEmpty {
                if composition != nil {
                    cancelComposition()
                } else if range.length > 0 {
                    _ = edit(.other, replacing: range, with: NSAttributedString(string: ""), checks: true)
                }
                return
            }
            if composition == nil {
                breakUndoCoalescing()
                composition = Composition(text: attributedText, selection: selection, attributes: typingAttributes)
            } else if range != markedRange {
                composition?.singleRange = false
            }
        }
        let typed = NSAttributedString(string: text, attributes: composition?.attributes ?? typingAttributes)
        if selectedRange == nil, composition == nil {
            guard typed.length > 0 || range.length > 0 else { return }
            if edit(.typing, replacing: range, with: typed, checks: true) { substituteAfterTyping(typed.string) }
            return
        }
        mutateText { lines.replace(range, with: typed) }
        let inserted = NSRange(location: range.location, length: typed.length)
        guard let selectedRange else {
            setSelection(NSRange(location: NSMaxRange(inserted), length: 0), user: false)
            _ = finishComposition(committed: range == markedRange ? inserted : nil)
            return
        }
        markedRange = inserted
        var clause = clamp(selectedRange, to: typed.length)
        clause.location += range.location
        placeSelection(clause)
        lines.clearUnderlines()
        lines.underline(markedRange, .marked)
        if clause.length > 0 { lines.underline(clause, .clause) }
        textDidChange(andSelection: true)
    }

    public func unmark() {
        _ = finishInput()
    }

    func finishInput() -> Bool {
        commitMarkedText(forDeletion: false) || !lines.live
    }

    func commitMarkedText(forDeletion: Bool) -> Bool {
        guard composing else { return true }
        let before = editState
        guard allowsInputChanges?() != false else { return false }
        if forDeletion || lines.live, !isEditable || editState != before { return false }
        if lines.live {
            let accepted = applyStep(.unmark)
            return accepted && !composing && (!forDeletion || isEditable)
        }
        let accepted = finishComposition(committed: markedRange, forDeletion: forDeletion)
        guard composition == nil else { return false }
        discardInputMethodText()
        return accepted && (!forDeletion || isEditable)
    }

    func discardReplacedComposition() {
        guard compositionWasReplaced else { return }
        compositionWasReplaced = false
        guard composition == nil else { return }
        lines.clearUnderlines()
        discardInputMethodText()
    }

    private func takeComposition() -> Composition? {
        guard let original = composition else { return nil }
        composition = nil
        markedRange = NSRange(location: NSNotFound, length: 0)
        lines.clearUnderlines()
        return original
    }

    private func finishComposition(committed: NSRange?, forDeletion: Bool = false) -> Bool {
        guard let original = takeComposition() else { return false }
        let mark = original.singleRange ? committed.flatMap { $0.location == NSNotFound ? nil : $0 } : nil
        let old = Array(original.text.string.utf16), new = Array(lines.text.string.utf16), shorter = min(old.count, new.count)
        let before = mark.map { min($0.location, shorter) } ?? shorter
        let prefix = (0..<before).first { old[$0] != new[$0] } ?? before
        let after = min(mark.map { max(0, max(0, new.count - $0.location) - $0.length) } ?? shorter, shorter - prefix)
        let suffix = (0..<after).first { old[old.count - 1 - $0] != new[new.count - 1 - $0] } ?? after
        let removed = NSRange(prefix..<old.count - suffix), changed = NSRange(prefix..<new.count - suffix)
        let replaced = original.text.attributedSubstring(from: removed)
        let replacement = lines.text.attributedSubstring(from: changed)
        let hasChanges = !replaced.isEqual(to: replacement)
        if hasChanges, let shouldChangeText {
            let composed = (anchor, head)
            mutateText { lines.replace(changed, with: replaced) }
            placeSelection(original.selection)
            let before = editState
            let accepted = shouldChangeText(removed, replacement)
            if forDeletion, composition != nil { return false }
            let hostEdited = forDeletion && characterRevision != before.revision
            guard accepted, !hostEdited, !forDeletion || selection == before.selection else {
                if mark == nil && !hostEdited { mutateText { lines.setText(original.text) } }
                textDidChange(andSelection: true)
                return false
            }
            mutateText { lines.replace(removed, with: replacement) }
            (anchor, head) = composed
        }
        let committedState = editState
        if hasChanges {
            breakUndoCoalescing()
            history.beginUndoGrouping()
            history.record(changed, replacing: removed, in: original.text, selection: original.selection)
            history.endUndoGrouping()
        }
        textDidChange(andSelection: true)
        return editState == committedState
    }

    func cancelComposition() {
        if lines.live {
            _ = applyStep(.cancel)
        } else if let original = takeComposition() {
            mutateText { lines.setText(original.text) }
            placeSelection(original.selection)
            textDidChange(andSelection: true)
        }
    }

    func processEdit(range: NSRange, delta: Int, characters charactersChanged: Bool, attributes: Bool, report: () -> Void = {}) {
        if charactersChanged {
            characterRevision += 1
            if ownedStorageEdits == 0 || draggedRange != nil || pendingDrag != nil { followEdit(range, delta: delta) }
        }
        if ownedStorageEdits == 0 { refreshExternalEdit() }
        if charactersChanged || attributes { alignParagraphs(around: range) }
        let revision = characterRevision
        report()
        guard charactersChanged, !lines.live || revision == characterRevision else { return }
        let checks = isContinuousSpellCheckingEnabled || isGrammarCheckingEnabled || lines.hasFlags
        if checks {
            lines.hasFlags = loom_checking_record(lines.session, false, true, range.checking, delta, length)
        } else if length == 0, let id = lines.handle?.id {
            lines.hasFlags = loom_checking_record(id, false, false, range.checking, delta, 0)
        }
    }

    private func followEdit(_ range: NSRange, delta: Int) {
        let none = NSRange(location: NSNotFound, length: 0)
        let positions = LoomEditorPositions(anchor: anchor, head: head, caret: dropCaretIndex ?? -1, press: pendingDrag?.index ?? 0,
                                           marked: markedRange.checking, saved: (composition?.selection ?? none).checking,
                                           dragged: (draggedRange ?? none).checking, pending: (pendingDrag?.range ?? none).checking, replacement: range.checking)
        let next = loom_editor_follow(positions, delta, length, composition?.text.length ?? -1, ownedStorageEdits == 0)
        if draggedRange != nil {
            draggedRange = next.dragged.location == NSNotFound ? nil : NSRange(next.dragged)
            if draggedRange == nil { endDrag() }
        }
        if let pending = pendingDrag {
            pendingDrag = next.pending.location == NSNotFound ? nil : (pending.event, NSRange(next.pending), next.press)
        }
        guard ownedStorageEdits == 0 else { return }
        breakUndoCoalescing()
        history.removeActions(of: self)
        (anchor, head) = (next.anchor, next.head)
        if let original = composition {
            markedRange = NSRange(next.marked)
            if markedRange.location == NSNotFound {
                composition = nil
                compositionWasReplaced = true
            } else {
                let text = NSMutableAttributedString(attributedString: original.text)
                text.replaceExactly(in: NSRange(next.replacement), with: lines.text.attributedSubstring(from: range))
                composition?.text = text
                composition?.selection = NSRange(next.saved)
            }
        }
        if dropCaretIndex != nil { dropCaretIndex = next.caret }
        upstreamIndex = nil
        verticalGoal = nil
    }

    private func refreshExternalEdit() {
        paintIsCurrent = false
        needsFullRedraw = true
        guard !externalRefreshPending else { return }
        externalRefreshPending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.externalRefreshPending = false
            self.discardReplacedComposition()
            self.reportAttachmentFrames()
            self.refresh()
        }
    }

    func alignParagraphs(around range: NSRange) {
        guard !lines.live, alignsParagraphsByWritingDirection else { return }
        mutateText { lines.alignParagraphs(around: range, interfaceRightToLeft: interfaceRightToLeft) }
    }

    func applyInterfaceAlignment() {
        guard !lines.live, alignsParagraphsByWritingDirection else { return }
        typingAttributes = lines.aligned(typingAttributes, toRight: interfaceRightToLeft)
        defaultAttributes = lines.aligned(defaultAttributes, toRight: interfaceRightToLeft)
        alignParagraphs(around: lines.whole)
        refresh()
    }
}
