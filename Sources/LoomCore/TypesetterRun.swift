import Foundation

public struct LoomTextSpacer: Hashable {
    public let width: CGFloat
    public let ascent: CGFloat
    public let descent: CGFloat

    public init(width: CGFloat, ascent: CGFloat, descent: CGFloat) {
        self.width = width
        self.ascent = ascent
        self.descent = descent
    }
}

public enum LoomTypesetter {}
