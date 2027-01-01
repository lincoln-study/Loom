import Foundation
@testable import LoomUI

final class GridHistory: LoomEditorText {
    static let limit = 100
    override var live: Bool { true }

    init() { super.init(storage: TextEditorStorage(string: ""), attributes: NativeTextAttributes()) }

    private func identity(_ owner: LoomTextEditor) -> UInt64 { UInt64(UInt(bitPattern: ObjectIdentifier(owner))) }

    override func removeActions(of editor: LoomTextEditor) {
        _ = send(.clearHistory(identity(editor)))
    }

    func register(for owner: GridEditor, _ action: @escaping (LoomTextEditor) -> Void) {
        owner.histories.append(self)
        register(owner: identity(owner)) { [weak owner] in
            if let owner { action(owner) }
        }
    }

    override func record(_ range: NSRange, replacing removed: NSRange, in source: NSAttributedString, selection: NSRange) {
        let text = (source.string as NSString).substring(with: removed)
        var runs: [(NSRange, [NSAttributedString.Key: Any])] = []
        source.enumerateAttributes(in: removed, options: []) { fields, part, _ in
            runs.append((NSRange(location: part.location - removed.location, length: part.length), fields))
        }
        register(owner: editor.map(identity)) { [weak editor] in
            let saved = NSMutableAttributedString(string: text)
            for (part, fields) in runs { saved.setAttributes(fields, range: part) }
            editor?.applyHistory(range: range, text: saved, selection: selection)
        }
    }
}
