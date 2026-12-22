import Foundation
import LoomCore

extension LoomView: LoomScrollHost {
    static let installScrollLibrary: Void = LoomScrollRequest.installActions()

    func cancelReveal(of scroll: Element) {
        (scroll.renderObject as? ScrollLayer)?.cancelReveal()
    }

    func scrollVertically(_ e: Element, to offset: CGFloat, animated: Bool) {
        scroll(e, toOffset: offset, animated: animated)
    }
}

extension LoomView: LoomLazyAppearanceHost {
    func applyPendingChanges() {
        update(force: false)
    }
}
