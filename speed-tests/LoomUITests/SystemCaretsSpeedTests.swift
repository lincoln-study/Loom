#if canImport(AppKit) && canImport(CoreText)
import AppKit
import CoreText
import XCTest
@testable import LoomCore
@testable import LoomUI

final class SystemCaretsSpeedTests: XCTestCase {
    private func nanoseconds(_ work: () -> Void) -> Double {
        let times = (0 ..< 9).map { _ -> Double in
            let start = DispatchTime.now().uptimeNanoseconds
            work()
            return Double(DispatchTime.now().uptimeNanoseconds - start)
        }.sorted()
        return times[4]
    }

    func testTimesOfHighlightSpans() throws {
        let system = TextSystem(theme: .light)
        system.sharedBoxes = nil
        let sentence = "The meeting moved to the station near the bridge so please bring photos and coffee for everyone. "
        for length in [12, 40, 96, 480] {
            for mark in ["", "عندما "] {
                let text = String(String(repeating: sentence, count: 5).prefix(length)) + mark
                let key = TextKey(text: text, font: FontSpec(), lineLimit: 1, align: .start, strike: false, underline: false)
                let box = try XCTUnwrap(system.layout(key, width: 10_000, generation: nil)), line = box.lines[0]
                let range = NSRange(location: length / 2, length: 4)
                var sum: CGFloat = 0
                let time = nanoseconds { for _ in 0 ..< 2_000 { sum += box.visualSpans(range, in: line)[0].upperBound } }
                print("SPEED \(length) letters\(mark.isEmpty ? "" : " and Arabic"), one highlight: \(Int(time / 2_000)) ns, at \(sum / 18_000)")
            }
        }
        for count in [3, 30] {
            let key = TextKey(text: String(repeating: sentence, count: count), font: FontSpec(), lineLimit: 0, align: .start, strike: false, underline: false)
            let laid = nanoseconds { for step in 0 ..< 50 { _ = system.layout(key, width: 300 + CGFloat(step), generation: nil) } }
            let asked = nanoseconds { for step in 0 ..< 50 { _ = system.layout(key, width: 300 + CGFloat(step), generation: nil)?.serves(301 + CGFloat(step)) } }
            print("SPEED \(count) sentences, layout: \(Int(laid / 50)) ns, layout and the widest width it serves: \(Int(asked / 50)) ns")
            var lines = 0
            let marked = nanoseconds {
                lines = 0
                for step in 0 ..< 50 {
                    guard let box = system.layout(key, width: 300 + CGFloat(step), generation: nil) else { continue }
                    for line in box.lines {
                        let part = NSIntersectionRange(NSRange(location: line.characterRange.location + 4, length: 4), line.characterRange)
                        guard part.length > 0 else { continue }
                        _ = box.visualSpans(part, in: line)
                        lines += 1
                    }
                }
            }
            print("SPEED \(count) sentences, layout and the first highlight of each line: \(Int(marked / 50)) ns, \(lines / 50) highlights")
        }
    }
}
#endif
