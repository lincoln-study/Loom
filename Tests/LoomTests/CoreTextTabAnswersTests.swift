#if canImport(AppKit) && canImport(CoreText)
import AppKit
import CoreText
import XCTest

final class CoreTextTabAnswersTests: XCTestCase {
    private func spaced(_ text: String) -> NSAttributedString {
        let font = CTFontCreateWithName("Menlo" as CFString, 13, nil)
        let result = NSMutableAttributedString(string: text, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
        let source = text as NSString
        for index in 0..<result.length where source.character(at: index) != 9 {
            let range = NSRange(location: index, length: 1)
            let width = CTLineGetTypographicBounds(CTLineCreateWithAttributedString(result.attributedSubstring(from: range)), nil, nil, nil)
            result.addAttribute(NSAttributedString.Key(kCTKernAttributeName as String), value: NSNumber(value: 10 - width), range: range)
        }
        return result
    }

    private func escaped(_ text: String) -> String {
        text.unicodeScalars.map { $0.value == 9 ? "\\t" : $0.isASCII ? String($0) : "\\u{" + String($0.value, radix: 16) + "}" }.joined()
    }

    private func rounded(_ value: Double) -> Double { (value * 100).rounded() / 100 }

    func testPrintThePlacesOfTabs() {
        var lines: [String] = []
        for text in ["ab \u{5d0} \t \u{5d1}", "ab\t\u{5d0}\u{5d1}\t\u{5d2}", "\u{5d0}\u{5d1}\tcd\t\u{5d2}", "a\tb\tc"] {
            let string = spaced(text), line = CTLineCreateWithAttributedString(string)
            var places: [String] = []
            for run in CTLineGetGlyphRuns(line) as! [CTRun] {
                let count = CTRunGetGlyphCount(run)
                var indices = [CFIndex](repeating: 0, count: count)
                var positions = [CGPoint](repeating: .zero, count: count), advances = [CGSize](repeating: .zero, count: count)
                CTRunGetStringIndices(run, CFRange(), &indices)
                CTRunGetPositions(run, CFRange(), &positions)
                CTRunGetAdvances(run, CFRange(), &advances)
                for index in 0..<count { places.append("(\(indices[index]), \(rounded(Double(positions[index].x))), \(rounded(Double(advances[index].width))))") }
            }
            let typesetter = CTTypesetterCreateWithAttributedString(string)
            let breaks = stride(from: 20.5, to: 120, by: 10).map { "(\($0), \(CTTypesetterSuggestLineBreak(typesetter, 0, $0)))" }
            lines.append("CORETAB (\"\(escaped(text))\", [\(places.joined(separator: ", "))], [\(breaks.joined(separator: ", "))]),")
        }
        print("\n" + lines.joined(separator: "\n"))
    }

    func testPrintTheEllipsisBesideTwoNumbers() {
        let token = CTLineCreateWithAttributedString(spaced("\u{2026}"))
        let near = Array(stride(from: 25.5, to: 46, by: 1)) + Array(stride(from: 190.5, to: 220, by: 1))
        let cases: [(String, [Double])] = [
            ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} \u{5d5}\u{5d6}\u{5d7}\u{5d8} 12345678 90", near),
            ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} 12 34", Array(stride(from: 30.5, to: 110, by: 5))),
            ("\u{5d0}\u{5d1}\u{5d2} 1234 56 78", Array(stride(from: 30.5, to: 140, by: 5))),
            ("\u{5d0}\u{5d1} 12 34 \u{5d2}\u{5d3}", Array(stride(from: 30.5, to: 110, by: 5))),
        ]
        var lines: [String] = []
        for (text, widths) in cases {
            let source = text as NSString, native = CTLineCreateWithAttributedString(spaced(text))
            lines.append("COREWIDTH (\"\(escaped(text))\", \(rounded(CTLineGetTypographicBounds(native, nil, nil, nil)))),")
            for width in widths {
                let answers = [CTLineTruncationType.end, .middle, .start].map { type -> String in
                    guard let cut = CTLineCreateTruncatedLine(native, width, type, token) else { return "\"\"" }
                    var result = ""
                    for run in CTLineGetGlyphRuns(cut) as! [CTRun] {
                        let count = CTRunGetGlyphCount(run)
                        var indices = [CFIndex](repeating: 0, count: count), glyphs = [CGGlyph](repeating: 0, count: count)
                        CTRunGetStringIndices(run, CFRange(), &indices)
                        CTRunGetGlyphs(run, CFRange(), &glyphs)
                        let face = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName as String] as! CTFont
                        var dots = CGGlyph(0), unit: UniChar = 0x2026
                        CTFontGetGlyphsForCharacters(face, &unit, &dots, 1)
                        for (index, glyph) in zip(indices, glyphs) {
                            result += glyph == dots ? "\u{2026}" : source.substring(with: NSRange(location: index, length: 1))
                        }
                    }
                    return "\"" + escaped(result) + "\""
                }
                lines.append("CORETEXT (\"\(escaped(text))\", \(width), [\(answers.joined(separator: ", "))]),")
            }
        }
        print("\n" + lines.joined(separator: "\n"))
    }
}
#endif
