import XCTest
@testable import LoomCore
@testable import LoomUI

final class FoundTextTimes: XCTestCase {
    func testTimeOfAKeystrokeInASearch() throws {
        let sentence = "The state of the station: they moved the meeting to Thursday, so please check your calendar and bring photos"
        func key(_ text: String, _ query: String) -> TextKey {
            var spans: [Value] = [.record(["text": .string(text)])]
            if let found = text.range(of: query, options: .caseInsensitive) {
                spans = [
                    .record(["text": .string(String(text[..<found.lowerBound]))]),
                    .record(["text": .string(String(text[found])), "color": "accent", "background": "accent@0.15", "backgroundPadding": 0]),
                    .record(["text": .string(String(text[found.upperBound...]))]),
                ]
            }
            return TextKey(text: "", font: FontSpec(size: 13), lineLimit: 2, align: .start, strike: false, underline: false, ink: .token("secondary"), spans: .list(spans))
        }
        let system = TextSystem(theme: .light), queries = ["s", "st", "sta", "stat", "state", "stati", "statio", "station"]
        system.sharedBoxes = LoomSharedTextBoxes(limit: 20_000)
        var times: [Double] = []
        for round in 0..<60 {
            let rows = (0..<20).map { "\(round) \($0) \(sentence)" }
            for row in rows { _ = system.box(for: key(row, ""), width: 260) }
            for query in queries {
                let keys = rows.map { key($0, query) }, start = DispatchTime.now().uptimeNanoseconds
                for key in keys { XCTAssertNotNil(system.box(for: key, width: 260)) }
                times.append(Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000)
            }
        }
        times.sort()
        print("SPEED found-text 20 rows, one keystroke, microseconds: median \(times[times.count / 2]), 95% \(times[times.count * 95 / 100]), layouts \(system.layouts)")
    }
}
