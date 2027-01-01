import Foundation

struct InlineAttachmentBox: Equatable {
    let size: CGSize
    let baselineOffset: CGFloat

    var bounds: CGRect { CGRect(x: 0, y: -baselineOffset, width: size.width, height: size.height) }
    var baseline: CGPoint { CGPoint(x: 0, y: -baselineOffset) }

    func frame(line: CGRect, glyph: CGPoint, inset: CGFloat, top: CGFloat) -> CGRect {
        CGRect(x: line.minX + glyph.x + inset, y: line.minY + glyph.y - size.height + top, width: size.width, height: size.height)
    }
}

struct InlineAttachmentRun {
    let range: NSRange
    let text: String
    var value: AnyObject? = nil
    var box: InlineAttachmentBox? = nil

    static func replacing(_ runs: [InlineAttachmentRun], from start: Int, _ replace: (NSRange, String) -> Void) {
        for run in runs.reversed() {
            replace(NSRange(location: run.range.location - start, length: run.range.length), String(repeating: run.text, count: run.range.length))
        }
    }

    static func plain(_ text: String, in range: NSRange, _ runs: [InlineAttachmentRun]) -> String {
        let substring = (text as NSString).substring(with: range)
        guard !runs.isEmpty else { return substring }
        let result = NSMutableString(string: substring)
        replacing(runs, from: range.location) { result.replaceExactly(in: $0, with: $1) }
        return result as String
    }
}

#if LOOM_PORTABLE
import LoomApp
import LoomCore

public final class LoomTextInlineAttachment: LoomAttributeValue {
    public let identifier: String
    public let size: CGSize
    public let baselineOffset: CGFloat
    public let text: String
    public let payload: Any?
    public let picture: LoomPixelImage?
    private let bounds: (([NSAttributedString.Key: Any]) -> CGRect)?

    public init(identifier: String, size: CGSize, baselineOffset: CGFloat = 0, text: String, payload: Any? = nil) {
        self.identifier = identifier
        self.size = size
        self.baselineOffset = baselineOffset
        self.text = text
        self.payload = payload
        (picture, bounds) = (nil, nil)
        super.init()
    }

    public init(payload: Any, picture: LoomPixelImage?, bounds: @escaping ([NSAttributedString.Key: Any]) -> CGRect) {
        (identifier, size, baselineOffset, text) = ("", .zero, 0, "\u{FFFC}")
        (self.payload, self.picture, self.bounds) = (payload, picture, bounds)
        super.init()
    }

    var box: InlineAttachmentBox { InlineAttachmentBox(size: size, baselineOffset: baselineOffset) }

    func box(in fields: [NSAttributedString.Key: Any]) -> InlineAttachmentBox {
        (bounds?(fields)).map { InlineAttachmentBox(size: $0.size, baselineOffset: -$0.minY) } ?? box
    }
}
#endif
