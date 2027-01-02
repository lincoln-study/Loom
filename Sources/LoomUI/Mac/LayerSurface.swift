import Foundation
import LoomCore
import LoomCoreAnimationCA

final class LoomSurface {
    var emitter: CAEmitterLayer?
    var spill: CGFloat = 0
    var glass: LoomGlass?
    var hostedGlass: LoomHostedGlassSlot?
    var baked: CALayer?
    var glassGroup: LoomHostedGlassGroupSlot?
    var material: LoomMaterial?
    var variableBlur: LoomVariableBlur?
    var displacement: LoomBackdropDisplacement?
    weak var page: LoomPageLayers?

    deinit {
        guard let page else { return }
        if let hostedGlass { page.recycleHostedGlass(hostedGlass) }
        if let glassGroup { page.recycleGlassGroup(glassGroup) }
    }
}

extension LoomLayer {
    func surfaceIfNeeded() -> LoomSurface {
        if let s = surface { return s }
        let s = LoomSurface()
        surface = s
        return s
    }
}
