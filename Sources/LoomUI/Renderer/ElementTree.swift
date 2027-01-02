import Foundation
import LoomCore
import LoomGeometry

extension Screen {
    public func elementInspector(bounds: CGRect? = nil, isInteractive: @escaping (Element) -> Bool = Screen.interactive) -> LoomElementInspector {
        LoomElementInspector(
            runtime: runtime,
            bounds: bounds ?? CGRect(origin: .zero, size: size),
            activeElement: focused,
            pressed: painter.pressed,
            hovered: pointer.flatMap { hit($0) { !$0.kind.isTransparent }?.element },
            drawnFrameInRoot: { element in
                self.window(element).bounds(CGRect(origin: .zero, size: element.frame.size))
            },
            isInteractive: isInteractive,
            inspectionColor: { ref in
                self.type.palette.ink(ref).map { ink in [ink.r, ink.g, ink.b, ink.a].map { CGFloat($0) } }
            },
            inspectionText: { element, width in
                self.hostedPage?.ruler(element, width).map { ("\($0.face.family) \($0.face.size)", $0.width, $0.lines) }
            }
        )
    }

    public func elementTree(with hosted: [Screen] = []) throws -> Data {
        try JSONSerialization.data(withJSONObject: ([self] + hosted).flatMap { $0.elementInspector().inspectionOfEverything() }, options: [.prettyPrinted, .sortedKeys])
    }
}
