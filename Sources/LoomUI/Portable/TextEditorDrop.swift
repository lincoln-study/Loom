import CLoomBridge
import Foundation
import LoomCore
import LoomGeometry

extension LoomTextEditor {
    func finishTextDrag(movedAway: Bool) {
        defer { draggedRange = nil }
        guard let range = draggedRange, movedAway, range.location >= 0, range.length >= 0, range.length <= length, range.location <= length - range.length else { return }
        _ = edit(.other, replacing: range, with: NSAttributedString(string: ""), checks: true)
    }

    func beginTextDrag(range: NSRange, event: LoomInputEvent) {
        guard viewport != nil else { return }
        draggedRange = range
        startDrag(range, event: event)
    }

    public func endDrag() {
        guard dropCaretIndex != nil else { return }
        dropCaretIndex = nil
        refreshSelection()
    }

    func dropAction(at point: CGPoint, offer: LoomDropOffer? = nil, fromSelf: Bool, modifiers: LoomModifierFlags = []) -> LoomTextDropAction {
        let target = index(at: point)
        if fromSelf, draggedRange.map({ let end = $0.location.addingReportingOverflow($0.length); return $0.location < 0 || $0.length < 0 || end.overflow || (target > $0.location && target < end.partialValue) }) ?? true { endDrag(); return .none }
        if dropCaretIndex != target {
            dropCaretIndex = target
            refreshSelection()
        }
        let offer = offer ?? LoomDropOffer(copy: true, move: modifiers.isDisjoint(with: [.option, .command]), generic: false)
        return fromSelf && offer.move ? .move : offer.copy ? .copy : offer.generic ? .generic : .none
    }

    func drop(_ action: LoomTextDropAction, at point: CGPoint, fromSelf: Bool, text: () -> NSAttributedString? = { nil }) -> Bool {
        endDrag()
        guard action != .none else { return false }
        guard finishInput() else { return false }
        let index = self.index(at: point), source = fromSelf ? draggedRange : nil
        if fromSelf { guard let source, source.location >= 0, source.length >= 0, source.length <= length, source.location <= length - source.length else { return false } }
        let inserted: NSAttributedString, selected: NSRange
        if let source {
            draggedRange = nil
            guard let range = lines.placement(.drop(source, index, action == .move)) else { return false }
            selected = range
            inserted = lines.text.attributedSubstring(from: source)
        } else {
            guard let text = text() else { return false }
            inserted = text
            selected = NSRange(location: index, length: text.length)
        }
        let destination = NSRange(location: selected.location, length: 0)
        if let source, action == .move {
            guard editAsOneStep({
                guard edit(.other, replacing: source, with: NSAttributedString(string: ""), checks: true) else { return false }
                let revision = characterRevision
                if edit(.other, replacing: destination, with: inserted, checks: true) { return true }
                guard !lines.live || revision == characterRevision else { return false }
                _ = edit(.other, replacing: NSRange(location: source.location, length: 0), with: inserted, checks: false)
                setSelection(source, user: false)
                return false
            }) else { return false }
        } else if !edit(.other, replacing: destination, with: inserted, checks: true) { return false }
        setSelection(selected, user: true)
        takeFocus()
        return true
    }

    public func plainString(in range: NSRange) -> String {
        let clamped = clamp(range)
        return InlineAttachmentRun.plain(string, in: clamped, lines.attachments(in: clamped))
    }

    func exportedText(in range: NSRange) -> NSAttributedString {
        let text = NSMutableAttributedString(attributedString: lines.text.attributedSubstring(from: range))
        InlineAttachmentRun.replacing(lines.attachments(in: range), from: range.location) { range, string in
            var attributes = text.attributes(at: range.location, effectiveRange: nil)
            attributes.removeValue(forKey: .attachment)
            text.replaceExactly(in: range, with: NSAttributedString(string: string, attributes: attributes))
        }
        return text
    }
}

#if LOOM_PORTABLE
import LoomNavigation

extension LoomTypesetEditor {
    @discardableResult
    func cancelTextDrag(in shown: LoomView? = nil) -> Bool {
        guard draggedRange != nil || pendingDrag != nil else { return false }
        if LoomPortableInput.shared.pressedText === (shown ?? view) { LoomPortableInput.shared.pressedText = nil }
        (isPressed, pendingDrag, draggedRange) = (false, nil, nil)
        endDrag()
        return true
    }

    @_spi(LoomDesktop) public func hoverExternalText(at point: CGPoint) -> Bool {
        guard isEditable else { return false }
        return dropAction(at: point, offer: .init(copy: true, move: false, generic: true), fromSelf: false) != .none
    }

    @_spi(LoomDesktop) public func dropExternalText(_ text: String, at point: CGPoint) -> Bool {
        guard isEditable, !text.isEmpty else {
            endDrag()
            return false
        }
        let action = dropAction(at: point, offer: .init(copy: true, move: false, generic: true), fromSelf: false)
        return drop(action, at: point, fromSelf: false) { NSAttributedString(string: text, attributes: typingAttributes) }
    }
}
#endif
