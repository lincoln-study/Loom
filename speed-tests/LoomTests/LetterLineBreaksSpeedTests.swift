#if canImport(AppKit) && canImport(CoreText)
import AppKit
import CoreText
import XCTest
@testable import LoomCore

final class LetterLineBreaksSpeedTests: XCTestCase {
    private func milliseconds(_ runs: Int, _ work: () -> Void) -> String {
        let times = (0 ..< runs).map { _ -> Double in
            let start = DispatchTime.now().uptimeNanoseconds
            work()
            return Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000
        }.sorted()
        return String(format: "middle %.3f ms, least %.3f ms", times[runs / 2], times[0])
    }

    func testTimesOfLongParagraphs() {
        let parts = [("without spaces", "abcdefghij"), ("words", "The quick brown fox jumps over the lazy dog, "), ("Chinese", "这是一条很长的消息，")]
        for (name, part) in parts {
            for length in [2_000, 16_000, 50_000] {
                let string = String(String(repeating: part, count: length / part.count + 1).prefix(length)), source = Value.string(string)
                let text = NSAttributedString(string: string, attributes: [.font: NSFont.systemFont(ofSize: 13)])
                let runs = length > 2_000 ? 5 : 41
                var asked = 0, laid = 0
                if length <= 16_000 {
                    let askedTime = milliseconds(runs) { asked = LoomTextMeasure.lineValues(source, font: .int(13), maxWidth: .int(360)).asList?.count ?? -1 }
                    print("SPEED \(name), \(length) letters, text.lines: \(askedTime), \(asked) lines")
                }
                let laidTime = milliseconds(runs) {
                    laid = LoomTypesetter.lines(text, maxWidth: 360, lineLimit: nil, truncation: .end, mark: LoomTypesetter.Mark(token: CTLine.tokenKey))?.lines.count ?? -1
                }
                print("SPEED \(name), \(length) letters, label: \(laidTime), \(laid) lines")
                let breaker = LoomTypesetter.Breaker(text)
                let firstTime = milliseconds(runs) {
                    var start = 0
                    for _ in 0 ..< 8 where start < text.length { start += breaker.count(at: start, width: 360) }
                }
                print("SPEED \(name), \(length) letters, first 8 lines with count(at:width:): \(firstTime)")
            }
        }
    }
}
#endif
