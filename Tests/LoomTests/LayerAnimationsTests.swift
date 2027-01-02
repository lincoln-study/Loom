import Foundation
import LoomCore
import LoomCoreAnimation
import LoomGeometry
import XCTest

final class LayerAnimationsTests: XCTestCase {
    func testEveryKindOfPropertyHasAValue() {
        let blue = LoomColor.loomSRGB(red: 0, green: 0, blue: 1, alpha: 1), move = LoomTransform(translationX: 10, y: 4)
        let cases: [(Any, LoomAnimatedValue)] = [
            (3, .number(3)), (Float(1), .number(1)), (2.0, .number(2)), (CGPoint(x: 0, y: 4), .point(CGPoint(x: 0, y: 4))), (CGSize(width: 2, height: 0), .size(CGSize(width: 2, height: 0))),
            (CGRect(x: 0, y: 0, width: -10, height: 0), .rect(CGRect(x: 0, y: 0, width: -10, height: 0))), (blue, .color(blue)), (move, .transform(LoomTransform3D(affine: move))),
            ([0.0, 1], .numbers([0, 1])), ([blue, blue], .colors([blue, blue])),
        ]
        for (value, expected) in cases { XCTAssertEqual(LoomAnimatedValue(value), expected) }
        XCTAssertNil(LoomAnimatedValue("text"))
    }
}
