import LoomCore

struct NodeMarks {
    private let marks: [Bool]

    init(_ document: Document, _ keys: Set<PropKey>) {
        let marks = document.nodes.map { $0.props.contains { keys.contains($0.key) } }
        self.marks = marks.contains(true) ? marks : []
    }

    var isEmpty: Bool { marks.isEmpty }

    func contains(_ node: Int32) -> Bool { marks.indices.contains(Int(node)) && marks[Int(node)] }
}
