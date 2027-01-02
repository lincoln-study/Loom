import Foundation
import LoomCore

struct TextSelection {
    static let look = 0, drag = -1, grow = -2, keep = -3, set = -4

    public weak var element: Element?
    let text: String
    let range: Range<Int>
    let others: Int

    var isEmpty: Bool { range.isEmpty && others < 2 }
    var selected: String { LoomShownTextSelection.copy(in: text, utf8: range) ?? "" }
}

protocol ScreenTextHost: AnyObject {
    var holdsHostedTextSelection: Bool { get }
    func takesCopy(_ text: String, ofSelection: Bool) -> Bool
    func keepsTextSelection(in selected: Element, pressing element: Element) -> Bool
    func pressed(onText: Bool, extending: Bool)
    func takePointerFocus()
    func opensTextMenu(_ element: Element, at local: CGPoint, _ pointed: PointedText, anywhere: Bool) -> Bool?
}

struct PointedText {
    let text: String
    var isOnLetters = false, isInside = false, isConcealed = false, hasLinks = false, touchesSpoiler = false
    var link: (target: String, header: String?, range: Range<Int>?, frame: CGRect)?
}

extension String {
    func bytes(_ range: NSRange) -> Range<Int>? {
        guard range.location >= 0, let range = Range(range, in: self) else { return nil }
        let start = utf8.distance(from: utf8.startIndex, to: range.lowerBound)
        return start..<start + utf8.distance(from: range.lowerBound, to: range.upperBound)
    }

    func units(_ bytes: Range<Int>) -> NSRange {
        let start = utf8.index(utf8.startIndex, offsetBy: bytes.lowerBound)
        return NSRange(start..<utf8.index(start, offsetBy: bytes.count), in: self)
    }
}
