import LoomCore
import LoomUI

struct EditorCompilation {
    let source: String
    let document: Document

    static func stateValue(_ text: String, trust: LoomTrust) throws -> Value? {
        let document = try LoomCompilation.document("state v = \(text)\nText(\"\")", prelude: nil, libraries: nil, trust: trust)
        guard document.state.count == 1, document.state[0].name == "v" else { return nil }
        return document.state[0].initial
    }

    init(_ source: String, configuration: LoomEditorConfiguration) throws {
        self.source = source
        document = try LoomCompilation.document(source, prelude: configuration.prelude, libraries: configuration.context.libraries, trust: configuration.trust,
                                                modules: configuration.moduleResolver, sourceID: configuration.sourceID)
    }
}
