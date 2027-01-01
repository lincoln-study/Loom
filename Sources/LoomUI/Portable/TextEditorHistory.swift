import Foundation

protocol TextEditorHistory: AnyObject {
    var editor: LoomTextEditor? { get set }
    var canUndo: Bool { get }
    var canRedo: Bool { get }
    var groupingLevel: Int { get }
    func beginUndoGrouping()
    func endUndoGrouping()
    func undo()
    func redo()
    func record(_ range: NSRange, replacing removed: NSRange, in source: NSAttributedString, selection: NSRange)
    func removeAllActions()
    func removeActions(of editor: LoomTextEditor)
}

#if LOOM_PORTABLE
extension LoomTypesetEditor {
    public var isApplyingHistory: Bool { editedText.isApplying }

    public func registerUndo(_ action: @escaping () -> Void) {
        if !isApplyingHistory { breakUndoCoalescing() }
        editedText.register(action)
    }

    public func clearHistory() {
        breakUndoCoalescing()
        history.removeAllActions()
    }
}
#else
enum TextEditorUndoStack {
    static let limit = 100
}
#endif
