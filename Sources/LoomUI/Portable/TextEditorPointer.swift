import Foundation
import LoomCore
import LoomGeometry

enum LoomDragScroll {
    static var timer: Timer? { didSet { oldValue?.invalidate() } }
    private static let release = LoomView.input.monitor([.primaryDown, .primaryUp, .moved]) { _ in
        timer = nil
        return false
    }

    static func keep(_ step: @escaping () -> Void) {
        _ = release
        let next = Timer(fire: Date(timeIntervalSinceNow: 0.05), interval: 0, repeats: false) { _ in step() }
        RunLoop.main.add(next, forMode: .common)
        timer = next
    }
}

extension LoomTextEditor {
    func press(_ event: LoomInputEvent, at point: CGPoint) -> Bool {
        guard viewport != nil else { return false }
        switch event.eventKind {
        case .primaryDown:
            takeFocus()
            if composing, inputMethodTakes(event) { return true }
            guard finishInput() else { return true }
            select(event, at: point, from: nil)
        case .primaryDragged:
            if let pending = pendingDrag {
                let start = location(of: pending.event)
                if hypot(point.x - start.x, point.y - start.y) >= LoomTextDrop.threshold {
                    pendingDrag = nil
                    beginTextDrag(range: pending.range, event: pending.event)
                }
                return true
            }
            guard let origin = dragOrigin else { return true }
            let outside = !isVisible(point)
            scrollEnclosingView(toward: event)
            autoscrollWithinBounds(toward: point)
            LoomDragScroll.timer = nil
            if outside { LoomDragScroll.keep { [weak self] in self.map { _ = $0.press(event, at: $0.location(of: event)) } } }
            select(event, at: point, from: origin)
        case .primaryUp:
            if composing { _ = inputMethodTakes(event) }
            if let pending = pendingDrag {
                pendingDrag = nil
                let hit = hit(location(of: pending.event))
                moveHead(to: pending.index, extending: false, upstream: hit.isUpstream && hit.index == pending.index)
            }
            LoomDragScroll.timer = nil
            dragOrigin = nil
        default:
            return false
        }
        return true
    }

    private func select(_ event: LoomInputEvent, at point: CGPoint, from origin: NSRange?) {
        let extending = origin == nil && event.eventModifiers.contains(.shift)
        let nativeHit = lines.live ? nil : hit(point)
        let count = origin == nil ? min(3, max(1, event.clickCount)) : dragClicks
        let pending = origin == nil && count == 1 && !extending && pointInSelection(point)
        if nativeHit == nil, !pending {
            guard applyStep(.click(textPoint(point), count, extending, origin)), origin == nil else { return }
            dragClicks = count
            dragOrigin = count == 1 ? NSRange(location: anchor, length: 0) : selection
            return
        }
        let hit = nativeHit ?? hit(point)
        if origin == nil { dragClicks = count }
        if pending {
            pendingDrag = (event, selection, hit.index)
            dragOrigin = nil
            return
        }
        if origin == nil, count == 1 {
            dragOrigin = NSRange(location: extending ? anchor : hit.index, length: 0)
            return moveHead(to: hit.index, extending: extending, upstream: !extending && hit.isUpstream)
        }
        let target: NSRange
        switch count {
        case 2: target = wordRange(at: hit.character)
        case 3: target = paragraphRange(at: hit.index)
        default: target = NSRange(location: hit.index, length: 0)
        }
        guard let origin else {
            dragOrigin = target
            return setSelection(target, user: true)
        }
        placeSelection(NSUnionRange(origin, target), reversed: target.location < origin.location)
        finishSelection(from: origin, user: true)
    }

    func setFocused(_ value: Bool) {
        let changed = focused != value
        focused = value
        if changed { onFocusChange?(value) }
        restartBlink()
        refreshSelection()
    }
}
