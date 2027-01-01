#if LOOM_PORTABLE
import Foundation
import LoomCore
import LoomNavigation

public protocol LoomDocumentTextInput: LoomDocumentTextInputBase {
    var string: String { get }
    func paste(_ text: String)
    func select(_ range: NSRange)
    func performCommand(_ name: String) -> Bool
}

public extension LoomDocumentTextInput {
    var selectedText: String {
        if let editor = self as? LoomTextEditor { return editor.exportedText(in: editor.selection).string }
        let text = accessibility
        return text.string(for: text.selection) ?? ""
    }
}

extension LoomTypesetEditor {
    public func performCommand(_ name: String) -> Bool {
        guard let commandHandler else { return performAction(name, sender: nil) }
        let before = editState
        var performed: Bool?
        let handled = commandHandler(name) {
            guard performed == nil, before == editState else { return }
            performed = performAction(name, sender: nil)
        }
        return performed ?? (handled || before != editState || performAction(name, sender: nil))
    }

    public func paste(_ text: String) {
        let before = editState
        let insert = {
            guard self.editState == before, self.isEditable else { return }
            _ = self.insertPasted(NSAttributedString(string: text, attributes: self.typingAttributes))
        }
        if let pasteHandler { pasteHandler(insert) } else { insert() }
    }
}

extension LoomView {
    public var isComposingText: Bool { documentTextInput.map { $0.markedRange.location != NSNotFound } ?? surface.isComposingText }

    func takesKey(_ event: LoomInputEvent) -> Bool {
        guard let input = documentTextInput else { return false }
        let isComposing = input.markedRange.location != NSNotFound
        let editor = input as? LoomTypesetEditor
        let before = editor?.editState
        if !isComposing, input.handleKey(event) { return true }
        if let before, let editor, before != editor.editState { return true }
        if isComposing, ["delete", "escape"].contains(LoomKeyNames.navigation(event.keyCode)) {
            let current = NSRange(location: NSNotFound, length: 0)
            input.mark("", selecting: current, replacing: current)
            return true
        }
        let command: String
        if let editor {
            let step = TextEditorStep.key(event, editor.commandHandler != nil || !editor.isEditable)
            guard let answer = editor.lines.send(step) else { return false }
            switch answer.result {
            case .ignored: return false
            case let .command(name): command = name
            default:
                _ = editor.receive(answer, for: step)
                return true
            }
        } else {
            guard let name = TextEditorKeys.command(for: event) else { return false }
            command = name
        }
        if !input.performCommand(command), command == "copy:", !copySelectedText() { _ = selectedText.map(LoomTypesetEditor.copiesText) }
        return true
    }
}

public extension LoomHostWindow {
    private var focusedField: Element? {
        (focusTarget as? LoomViewInput)?.element.flatMap { [.textField, .searchField, .tokenField].contains($0.kind) ? $0 : nil }
    }

    var hasEditableTextResponder: Bool {
        if let editor = (focusTarget as? LoomView)?.documentTextInput as? LoomTextEditor { return editor.isEditable }
        return focusedField?.style.disabled == false
    }

    var hasTextResponder: Bool { focusedField != nil || hasEditableTextResponder }

    var fieldTakesArrows: Bool {
        let editor = (focusTarget as? LoomView)?.documentTextInput as? LoomTextEditor
        return focusTarget is LoomViewInput || editor.map { $0.isEditable && !$0.string.isEmpty } == true
    }
}

extension LoomViewWindow {
    public var focusedTextInput: LoomView? { (focusTarget as? LoomView).flatMap { $0.documentTextInput == nil ? nil : $0 } }

    public var pressedTextInput: LoomView? { LoomPortableInput.shared.pressedText.flatMap { $0.window === self ? $0 : nil } }

    public var isPressingText: Bool { pressedTextInput != nil }

    public func textInput(at point: CGPoint) -> LoomView? { chain(from: root.hitTest(point)).lazy.compactMap { $0 as? LoomView }.first { $0.documentTextInput != nil } }

    public func cancelTextDrag() -> Bool {
        isPressingText && (LoomPortableInput.shared.pressedText?.documentTextInput as? LoomTypesetEditor)?.cancelTextDrag() == true
    }

    func takesTextPress(_ event: LoomInputEvent) -> Bool? {
        guard event.eventKind == .primaryDragged || event.eventKind == .primaryUp, isPressingText else { return nil }
        let view = LoomPortableInput.shared.pressedText
        if event.eventKind == .primaryUp { LoomPortableInput.shared.pressedText = nil; view?.opensKeyboard? = true }
        return view?.takesOffered(event) == true
    }
}
#endif
