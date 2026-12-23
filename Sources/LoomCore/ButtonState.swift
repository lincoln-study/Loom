public enum LoomCursor: String, CaseIterable {
    case arrow, pointingHand, iBeam, iBeamVertical, crosshair, openHand, closedHand
    case resizeLeft, resizeRight, resizeLeftRight, resizeUp, resizeDown, resizeUpDown
    case resizeNorthWestSouthEast, resizeNorthEastSouthWest
    case operationNotAllowed, dragCopy, dragLink, contextualMenu, disappearingItem

    private static let aliases = ["pointer": "pointingHand", "text": "iBeam"]

    public init?(name: String) {
        self.init(rawValue: LoomCursor.aliases[name] ?? name)
    }
}

public struct LoomStateContent: Equatable {
    public let image: String?
    public let tint: ColorRef?

    init(image: String, tint: ColorRef?) {
        self.image = image.isEmpty ? nil : image
        self.tint = image.isEmpty ? tint : nil
    }
}

public extension Element {
    var stateOwner: Element? {
        var candidate: Element? = self
        while let element = candidate {
            if element.kind == .button || element.style.onTap != nil { return element }
            candidate = element.parent
        }
        return nil
    }

    func stateContent(of owner: Element, pressed: Bool, hovered: Bool) -> LoomStateContent? {
        guard !owner.style.disabled, pressed || hovered else { return nil }
        return pressed ? LoomStateContent(image: style.pressImage, tint: style.pressTint) : LoomStateContent(image: style.hoverImage, tint: style.hoverTint)
    }

    func hoverFill(feedback: Bool) -> ColorRef? {
        guard !style.disabled else { return nil }
        return style.hoverColor ?? (feedback && style.pressColor == nil ? .token("highlight") : nil)
    }

    func dimsOnPress(feedback: Bool) -> Bool {
        !feedback && style.pressColor == nil && style.hoverColor == nil && style.ripple == nil && style.pressOpacity < 1
    }
}

package extension Element {
    var takesButtonFeedback: Bool {
        !style.disabled && (kind == .button || (style.onTap != nil && style.accessibilityRole == "button"))
    }
}
