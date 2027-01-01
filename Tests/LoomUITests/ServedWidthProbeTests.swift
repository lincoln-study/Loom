import Foundation
import XCTest
@testable import LoomCore
@testable import LoomUI

final class ServedWidthProbeTests: XCTestCase {
    func testWiderWidthsAreServedOnlyWithTheSameLines() throws {
        let words = ["AVATAR", "office", "fluffy", "To", "We", "caf\u{E9}", "cafe\u{301}", "naive", "x", "12,5", "1984", "A.V.", "don't", "one-two", "photo", "bridge", "b", "WAVE", "station", "\u{5E9}\u{5DC}\u{5D5}\u{5DD}", "\u{639}\u{646}\u{62F}\u{645}\u{627}", "ok\u{1F600}"]
        var state: UInt64 = 5
        func next(_ n: Int) -> Int { state = state &* 6364136223846793005 &+ 1442695040888963407; return Int((state >> 33) % UInt64(n)) }
        let system = TextSystem(theme: .light)
        system.sharedBoxes = nil
        for kern in [0, -0.5, 0.3, 1, 2, 3, 5, 8] as [CGFloat] {
            var places = 0, apart = 0, widest = 0.0, served = 0, wrong = 0
            for _ in 0 ..< 400 {
                let text = (0 ..< 8 + next(30)).map { _ in words[next(next(3) == 0 ? words.count : 19)] }.joined(separator: " ")
                var key = TextKey(text: text, font: FontSpec(), lineLimit: 0, align: .start, strike: false, underline: false)
                key.kern = kern
                let width = CGFloat(60 + next(300)) + CGFloat(next(4)) / 4
                guard let box = system.layout(key, width: width, generation: nil), box.lines.count > 1 else { continue }
                let string = box.string as NSString
                for line in box.lines.dropFirst() {
                    let range = line.characterRange
                    var end = range.location
                    while end < NSMaxRange(range), let c = UnicodeScalar(string.character(at: end)), c.isASCII, CharacterSet.alphanumerics.contains(c) { end += 1 }
                    guard end > range.location, let word = line.glyphExtent(of: NSRange(location: range.location, length: end - range.location)) else { continue }
                    places += 1
                    let difference = Double(abs(line.caret(at: end).primary - line.caret(at: range.location).primary - (word.maxX - word.minX)))
                    if difference > 1e-9 { apart += 1 }
                    widest = max(widest, difference)
                }
                for step in 1 ... 40 {
                    let wider = width + CGFloat(step)
                    guard box.serves(wider), let other = system.layout(key, width: wider, generation: nil) else { continue }
                    served += 1
                    if other.lines.map(\.characterRange) != box.lines.map(\.characterRange) {
                        wrong += 1
                        if wrong < 4 { print("PROBE wrong", kern, text.debugDescription, width, wider) }
                    }
                }
            }
            print("PROBE spacing \(kern): places \(places), other word width \(apart), widest difference \(widest), served \(served), wrongly \(wrong)")
        }
    }
}
