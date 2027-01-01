import Foundation

package enum LoomGlyphCaretRules {
    static func isPlain(_ unit: UInt16) -> Bool {
        (0x20...0x7E).contains(unit) || (0xA0...0xAC).contains(unit) || (0xAE...0x2FF).contains(unit) || (0x400...0x481).contains(unit) || (0x2010...0x2027).contains(unit)
    }

    package static func keepsGlyphs(recoloredAt borders: [Int], in text: String) -> Bool {
        let utf8 = text.utf8, count = utf8.count
        if borders.contains(where: { $0 <= 0 || $0 >= count }) { return false }
        if utf8.allSatisfy({ (0x20...0x7E).contains($0) }) { return true }
        let sorted = borders.count > 1 ? borders.sorted() : borders, units = text.utf16
        var at = 0, ltr = false, previous: UInt16 = 0, index = 0, cursor = units.startIndex
        while cursor < units.endIndex {
            let unit = units[cursor], next = units.index(after: cursor)
            while at < sorted.count && sorted[at] == index { guard isPlain(previous), isPlain(unit) else { return false }; at += 1 }
            switch unit {
            case 0x0A: ltr = false
            case 0x41...0x5A, 0x61...0x7A, 0xC0...0xD6, 0xD8...0xF6, 0xF8...0x24F, 0x400...0x481: ltr = true
            case 0x200D where previous >= 0x2600 && next < units.endIndex && units[next] >= 0x2600: break
            case 0...0x1F, 0x7F...0x9F, 0xAD, 0x300...0x36F, 0x483...0x489, 0x61C, 0x180E, 0x200B...0x200F, 0x2028...0x202E, 0x2060...0x206F, 0x20D0...0x20FF, 0xFEFF, 0xFFF9...0xFFFC: return false
            case 0x590...0x8FF, 0xD802, 0xD803, 0xD83A, 0xD83B, 0xFB1D...0xFDFF, 0xFE70...0xFEFE: if !ltr { return false }
            default: break
            }
            (previous, index, cursor) = (unit, index + 1, next)
        }
        return at == sorted.count
    }
}
