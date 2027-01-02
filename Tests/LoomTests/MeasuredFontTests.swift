#if canImport(AppKit) && canImport(CoreText)
import XCTest
@testable import LoomCore

final class MeasuredFontTests: XCTestCase {
    private typealias Question = (_ source: Value, _ font: Value, _ fonts: LoomEnvironment?) -> Value

    private let questions: [(name: String, ask: Question)] = [
        ("measure", { VM.library("text.measure", [$0, $1], env: $2) }),
        ("wrapped", { VM.library("text.measure", [$0, $1, 60], env: $2) }),
        ("cut", { VM.library("text.size", [$0, $1, 60, 1], env: $2) }),
        ("drawing", { LoomTextMeasure.query("text.drawingSize", [$0, $1], environment: $2) }),
        ("container", { LoomTextMeasure.query("text.containerSize", [$0, $1], environment: $2) }),
        ("wrapped container", { LoomTextMeasure.query("text.containerSize", [$0, $1, 60], environment: $2) }),
        ("frames", { VM.library("text.frames", [$0, $1, 60, 2], env: $2) }),
        ("clusters", { VM.library("text.clusters", [$0, $1, 60], env: $2) }),
        ("cut clusters", { VM.library("text.clusters", [$0, $1, 60, 1], env: $2) }),
    ]

    private let unstyled: [(name: String, ask: Question)] = [
        ("lines", { VM.library("text.lines", [$0, $1, 60], env: $2) }),
        ("ink", { VM.library("text.ink", [$0, $1, 2], env: $2) }),
        ("font", { VM.library("text.font", [$1], env: $2) }),
    ]

    private let sources: [Value] = [
        .null, "Telegram Desktop", "Привет, **мир** и другие", "", 12, "office", "caf\u{e9}", "cafe\u{301}", "\u{5e9}\u{5dc}\u{5d5}\u{5dd} 12", "👨‍👩‍👧 family", "one\ntwo",
        [], [["text": "12"], ["text": " files", "size": 20]], ["plain", ["text": " styled", "style": "title"]], [["text": "caf\u{e9}"]], [["text": "cafe\u{301}"]],
    ]

    private let fonts: [Value] = [
        .null, 13, 13.0, 13.5, 500, "15", true, .double(.nan), .double(.infinity), [], [:],
        ["size": 13], ["size": 13.0], ["size": "13"], ["size": .null], ["size": 0], ["size": .double(.nan)], ["size": 13, "color": "accent"],
        ["size": 13, "weight": "bold"], ["weight": "bold"], ["size": 13, "weight": 700], ["size": 13, "design": "monospaced"], ["size": 13, "design": "default"],
        ["size": 13, "monospaced": true], ["size": 13, "digits": true], ["size": 13, "digits": false], ["size": 13, "features": ["tnum"]], ["size": 13, "features": ["bad tag"]],
        ["size": 13, "name": "Menlo-Regular"], ["size": 13, "kern": 2], ["size": 13, "kern": .double(.nan)], ["size": 13, "truncation": "middle"], ["size": 13, "truncation": "end"],
        ["size": 13, "markdown": "bold"], ["style": "title"], ["style": "title", "size": 13], ["style": "title", "weight": "bold"], ["style": "body", "size": 13], ["style": "", "size": 13], ["style": .null, "size": 13],
    ]

    override func tearDown() {
        LoomTextMeasure.setHostFont(nil)
        super.tearDown()
    }

    func testRememberedAnswersAreThoseOfANewMeasurement() {
        for provider in [Fonts(), nil] {
            for (name, ask) in questions + unstyled {
                let measured = sources.map { source in
                    fonts.map { font -> Value in
                        LoomTextMeasure.setHostFont(nil)
                        return ask(source, font, provider)
                    }
                }
                LoomTextMeasure.setHostFont(nil)
                for _ in 0..<2 {
                    for (source, answers) in zip(sources, measured) {
                        XCTAssertEqual(fonts.map { ask(source, $0, provider) }, answers, "\(name) of \(source)")
                    }
                }
            }
        }
    }

    func testANamedStyleIsMeasuredAgainWhenItsFontChanges() {
        let provider = Fonts()
        for (name, ask) in questions {
            provider.family = "Georgia"
            let first = ask("ill", ["style": "title"], provider)
            provider.family = "Menlo"
            let second = ask("ill", ["style": "title"], provider)
            XCTAssertNotEqual(first, second, name)
            LoomTextMeasure.setHostFont(nil)
            XCTAssertEqual(ask("ill", ["style": "title"], provider), second, name)
        }
    }
}
#endif
