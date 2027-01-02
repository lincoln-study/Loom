import Foundation
import LoomGeometry

package struct LoomGlyphGroup: Equatable {
    package let location: Int
    package let glyphs: Range<Int>
}

package struct LoomGlyphGroups: Sequence, IteratorProtocol {
    private let indices: [Int]
    private let text: NSString
    private var position = 0

    package init(_ indices: [Int], in text: NSString) {
        self.indices = indices
        self.text = text
    }

    package mutating func next() -> LoomGlyphGroup? {
        guard position < indices.count else { return nil }
        let first = position, index = indices[first]
        let character = index >= 0 && index < text.length ? text.rangeOfComposedCharacterSequence(at: index) : NSRange(location: index, length: 1)
        position += 1
        while position < indices.count, NSLocationInRange(indices[position], character) { position += 1 }
        return LoomGlyphGroup(location: character.location, glyphs: first ..< position)
    }
}

extension LoomLineExtent {
    package init(of glyphs: ArraySlice<LoomRunGlyph>) {
        var minX = CGFloat.greatestFiniteMagnitude, maxX = -CGFloat.greatestFiniteMagnitude
        for glyph in glyphs {
            minX = min(minX, glyph.x)
            maxX = max(maxX, glyph.x + glyph.advance)
        }
        self.init(minX: minX, maxX: maxX)
    }
}
