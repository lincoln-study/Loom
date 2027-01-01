import LoomGeometry

extension Element {
    var passesRowModifiers: Bool { kind.isTransparent && kind != .forEach }
    public var hasPinnedHeaders: Bool { isLazy && lazyState.pinsHeaders }

    public var pinnedHeader: (row: Element, dy: CGFloat)? {
        guard let pin = headerPin, pin.dy > 0, let row = lazyRows?[pin.index] else { return nil }
        return (row, pin.dy)
    }

    public func stickyViews(in row: Element) -> [Element] {
        guard !stickyNodes.isEmpty else { return [row] }
        var views: [Element] = [], isMixed = false
        func visit(_ e: Element) {
            for child in e.children where !child.style.hidden {
                if child.passesRowModifiers {
                    visit(child)
                } else if stickyNodes.contains(child.node) {
                    views.append(child)
                } else {
                    isMixed = true
                }
            }
        }
        visit(row)
        return isMixed && !views.isEmpty ? views : [row]
    }
}
