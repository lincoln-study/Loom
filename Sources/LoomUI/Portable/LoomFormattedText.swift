#if LOOM_PORTABLE
import Foundation
import LoomCore

public final class LoomFormattedText {
    public struct Line {
        public let paragraph: Int
        public let range: NSRange
        public let frame: CGRect
        public let baseline: CGFloat
    }

    private let layout: TextEditorLines
    private var hidden: [NSRange] = []
    public var onEdit: (() -> Void)?

    public init(_ text: NSAttributedString, width: CGFloat, attributes: LoomEditorAttributes? = nil) {
        layout = TextEditorLines(width: min(width, TextEditorLines.unlimited), formatted: true, attributes: attributes)
        layout.setText(text)
        layout.onEdit = { [weak self] _, _, _, _ in self?.onEdit?() }
    }

    public var text: NSMutableAttributedString { layout.storage }

    public var width: CGFloat {
        get { layout.width }
        set { layout.width = min(newValue, TextEditorLines.unlimited) }
    }

    public var height: CGFloat { layout.used.isNull ? 0 : layout.used.maxY }

    public func invalidate() { layout.invalidate() }

    public func hide(_ ranges: [NSRange]) {
        hidden = ranges
        layout.setInk(nil, in: layout.whole)
        for range in ranges { layout.setInk(.clear, in: NSIntersectionRange(range, layout.whole)) }
    }

    public func segments(of range: NSRange) -> [CGRect] {
        guard range.length == 0 else { return layout.places(NSIntersectionRange(range, layout.whole)).segments.map(\.bounds) }
        return [layout.places(NSRange(location: min(range.location, text.length), length: 0)).stem]
    }

    public func visitLines(_ visit: (Line) -> Bool) {
        let characters = text.string as NSString
        var paragraph = NSRange(location: 0, length: 0)
        for line in layout.rows {
            if line.row.location >= NSMaxRange(paragraph) { paragraph = characters.paragraphRange(for: NSRange(location: line.row.location, length: 0)) }
            guard visit(Line(paragraph: paragraph.location, range: line.row, frame: line.used, baseline: line.baseline)) else { return }
        }
    }

    public func index(at point: CGPoint) -> Int { layout.hit(point).nearest }

    public func paint(at origin: CGPoint) -> LoomContextPaint {
        let lines = text.length > 0 ? layout.drawing(in: layout.used, scale: 1) : nil, pictures = pictures
        return lines == nil && pictures.isEmpty ? .group([]) : .text(LoomContextText(lines, pictures: pictures, at: origin))
    }

    private var pictures: [LoomContextTexts.Picture] {
        layout.attachmentFrames().compactMap { place in
            guard let image = place.attachment.picture, !hidden.contains(where: { NSLocationInRange(place.range.location, $0) }) else { return nil }
            return (image, place.frame)
        }
    }
}
#endif
