import AppKit

struct Seeded: RandomNumberGenerator {
    var state: UInt64

    mutating func next() -> UInt64 {
        state = state &* 6364136223846793005 &+ 1442695040888963407
        return state ^ (state >> 29)
    }
}

struct InlineAttachmentBox: Equatable {
    let size: CGSize
    let baselineOffset: CGFloat

    var bounds: CGRect { CGRect(x: 0, y: -baselineOffset, width: size.width, height: size.height) }
    var baseline: CGPoint { CGPoint(x: 0, y: -baselineOffset) }
}

final class LoomTextInlineAttachment: NSTextAttachment {
    let identifier: String
    let size: CGSize
    let baselineOffset: CGFloat
    let text: String

    init(identifier: String, size: CGSize, baselineOffset: CGFloat = 0, text: String) {
        self.identifier = identifier
        self.size = size
        self.baselineOffset = baselineOffset
        self.text = text
        super.init(data: nil, ofType: nil)
        bounds = box.bounds
        attachmentCell = LoomInlineAttachmentCell(box)
    }

    var box: InlineAttachmentBox { InlineAttachmentBox(size: size, baselineOffset: baselineOffset) }

    required init?(coder: NSCoder) { return nil }

    override func attachmentBounds(for textContainer: NSTextContainer?, proposedLineFragment lineFrag: CGRect, glyphPosition position: CGPoint, characterIndex charIndex: Int) -> CGRect {
        box.bounds
    }

    override func image(forBounds imageBounds: CGRect, textContainer: NSTextContainer?, characterIndex charIndex: Int) -> NSImage? {
        nil
    }
}

final class LoomInlineAttachmentCell: NSTextAttachmentCell {
    private let box: InlineAttachmentBox

    init(_ box: InlineAttachmentBox) {
        self.box = box
        super.init(imageCell: nil)
    }

    required init(coder: NSCoder) {
        box = InlineAttachmentBox(size: .zero, baselineOffset: 0)
        super.init(coder: coder)
    }

    override func cellSize() -> NSSize { box.size }
    override func cellBaselineOffset() -> NSPoint { box.baseline }
}
