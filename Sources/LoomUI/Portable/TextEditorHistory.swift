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
extension LoomEditorText {
    func record(_ range: NSRange, replacing removed: NSRange, in source: NSAttributedString, selection: NSRange) {}
}
#else
enum TextEditorUndoStack {
    static let limit = 100
}
#endif
