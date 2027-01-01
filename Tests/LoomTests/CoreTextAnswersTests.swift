#if canImport(AppKit) && canImport(CoreText)
import AppKit
import CoreText
import XCTest

final class CoreTextAnswersTests: XCTestCase {
    private let cases = [
        ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} - long title", "111111112222222222"),
        ("long title - \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} \u{5d5}\u{5d6}\u{5d7}\u{5d8}", "00000000000001111111111"),
        ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} long title \u{5d5}\u{5d6}\u{5d7}\u{5d8}", "111111222222222211111"),
        ("long title 123 \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} \u{5d5}\u{5d6}\u{5d7}\u{5d8}", "0000000000000001111111111"),
        ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} \u{5d5}\u{5d6}\u{5d7}\u{5d8} 12345678 90", "1111111111122222222122"),
        ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} 123 \u{5d0}\u{5d1}\u{5d2}", "1111112221111"),
        ("price \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4} 12-34", "00000011111122222"),
        ("Order \u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4}\u{5d5} 2024 - 15", "00000011111111222211122"),
        ("Order \u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4}\u{5d5} 2024 end", "0000001111111122220000"),
        ("\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5}\u{5d6}-ab", "1111111122"),
        ("abcdef 12 \u{5d0}\u{5d1}\u{5d2} \u{5d3}\u{5d4} 34", "0000000000111111122"),
        ("\u{5d0}\u{5d1} 1234567 \u{5d2}\u{5d3}", "1112222222111"),
        ("ab \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5} cd", "000111111000"),
        ("Total \u{5e9}\u{5dc}\u{5d5}\u{5dd} 250", "00000011111222"),
        ("Order \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5}\u{5d6} 12", "0000001111111122"),
        ("Paid to \u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5}\u{5d6} 2024", "00000000111111112222"),
        ("\u{5d4}\u{5d6}\u{5de}\u{5e0}\u{5d4} 20245678 \u{5d1}\u{5d3}\u{5e8}\u{5da} \u{5d0}\u{5dc}\u{5d9}\u{5db}\u{5dd}", "1111112222222211111111111"),
        ("12 \u{5e7}\u{5d1}\u{5e6}\u{5d9}\u{5dd} \u{5e0}\u{5de}\u{5d7}\u{5e7}\u{5d5} \u{5de}\u{5ea}\u{5d5}\u{5da} 34", "2211111111111111111122"),
        ("3 \u{5d4}\u{5d5}\u{5d3}\u{5e2}\u{5d5}\u{5ea} \u{5d7}\u{5d3}\u{5e9}\u{5d5}\u{5ea} 15", "21111111111111122"),
    ]

    private func spaced(_ text: String) -> CTLine {
        let font = CTFontCreateWithName("Helvetica" as CFString, 13, nil)
        let result = NSMutableAttributedString(string: text, attributes: [NSAttributedString.Key(kCTFontAttributeName as String): font])
        for index in 0..<result.length {
            let range = NSRange(location: index, length: 1)
            let width = CTLineGetTypographicBounds(CTLineCreateWithAttributedString(result.attributedSubstring(from: range)), nil, nil, nil)
            result.addAttribute(NSAttributedString.Key(kCTKernAttributeName as String), value: NSNumber(value: 10 - width), range: range)
        }
        return CTLineCreateWithAttributedString(result)
    }

    private func escaped(_ text: String) -> String {
        text.unicodeScalars.map { $0.isASCII ? String($0) : "\\u{" + String($0.value, radix: 16) + "}" }.joined()
    }

    func testPrintTheEllipsisOfMixedLines() {
        let token = spaced("\u{2026}")
        for (text, levels) in cases {
            let source = text as NSString, native = spaced(text)
            XCTAssertEqual(CTLineGetTypographicBounds(native, nil, nil, nil), Double(source.length) * 10, accuracy: 0.01, text)
            func shown(_ width: Double, _ type: CTLineTruncationType) -> String {
                guard let cut = CTLineCreateTruncatedLine(native, width, type, token) else { return "" }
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
                return result
            }
            for width in stride(from: 30, to: source.length * 10, by: 10) {
                let answers = [CTLineTruncationType.end, .middle, .start].map { "\"" + escaped(shown(Double(width) + 0.5, $0)) + "\"" }
                print("CORETEXT (\"\(escaped(text))\", \"\(levels)\", \(width)., [\(answers.joined(separator: ", "))]),")
            }
        }
    }
}
#endif
