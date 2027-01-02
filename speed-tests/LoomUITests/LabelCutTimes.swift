import AppKit
import XCTest
@testable import LoomCore
@testable import LoomUI

final class LabelCutTimes: XCTestCase {
    func testTimeOfMeasuringAndCuttingLabels() throws {
        var theme = LoomTheme.light
        theme.nativeFonts["nativeCaption"] = NSFont.systemFont(ofSize: 13)
        func key(_ number: Int, _ kind: String) -> TextKey {
            let name = "Anna \(number) Petrova", rest = " sent \(number % 97) photos from the meeting at the station and a long note for everybody"
            let font = kind == "native" ? FontSpec(style: "nativeCaption") : FontSpec(size: 14)
            return TextKey(text: kind == "spans" ? "" : name + rest, font: font, lineLimit: 1, align: .start, strike: false, underline: false,
                           spans: kind == "spans" ? .list([.record(["text": .string(name), "weight": .string("bold")]), .record(["text": .string(rest), "color": .string("secondary")])]) : .null)
        }
        func now() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1_000 }
        func median(_ values: [Double]) -> Int { Int(values.sorted()[values.count / 2]) }
        for kind in ["spans", "plain", "native"] {
            var measured: [Double] = [], cut: [Double] = [], whole: [Double] = [], turns: [Double] = []
            for round in 0..<14 {
                let keys = (0..<1_000).map { key(round * 1_000 + $0, kind) }, system = TextSystem(theme: theme), other = TextSystem(theme: theme)
                system.sharedBoxes = LoomSharedTextBoxes(limit: 10_000)
                other.sharedBoxes = LoomSharedTextBoxes(limit: 10_000)
                let start = now()
                for key in keys { XCTAssertFalse(try XCTUnwrap(system.box(for: key, width: .greatestFiniteMagnitude)).truncated) }
                let middle = now()
                for key in keys { XCTAssertTrue(try XCTUnwrap(system.box(for: key, width: 180)).truncated) }
                let end = now()
                for key in keys {
                    XCTAssertFalse(try XCTUnwrap(other.box(for: key, width: .greatestFiniteMagnitude)).truncated)
                    XCTAssertTrue(try XCTUnwrap(other.box(for: key, width: 180)).truncated)
                }
                let last = now()
                guard round > 1 else { continue }
                measured.append(middle - start); cut.append(end - middle); whole.append(end - start); turns.append(last - end)
            }
            print("SPEED \(kind) 1000, microseconds: measure \(median(measured)) cut \(median(cut)) whole \(median(whole)) label by label \(median(turns))")
        }
    }
}
