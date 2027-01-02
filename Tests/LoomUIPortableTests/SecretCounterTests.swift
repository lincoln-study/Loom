import LoomCompiler
import LoomCore
@testable import LoomUI
import XCTest

final class SecretCounterTests: XCTestCase {
    private func counter(_ source: String, _ check: (LoomTestPage, Element, TextSystem) throws -> Void) throws {
        let runtime = LoomTestPage(document: try LoomCompiler.compile(source), trust: .app)
        try withExtendedLifetime(runtime) { try check(runtime, XCTUnwrap(runtime.root), TextSystem(theme: .light)) }
    }

    private func shown(_ e: Element, _ system: TextSystem) -> String { system.box(e, maxWidth: 400).string as String }

    func testACounterShowsTheTextOfTheHost() throws {
        try counter(#"Text("own").secretText("code", format: "No. %@").counter()"#) { _, e, system in
            XCTAssertEqual(shown(e, system), "")
            XCTAssertTrue(system.setSecretText("1234", for: "code"))
            let first = system.box(e, maxWidth: 400)
            XCTAssertEqual(shown(e, system), "No. 1234")
            XCTAssertGreaterThan(system.measureText(e, maxWidth: 400).width, 0)
            XCTAssertTrue(system.setSecretText("1734", for: "code"))
            XCTAssertEqual(shown(e, system), "No. 1734")
            XCTAssertFalse(system.box(e, maxWidth: 400) === first)
            XCTAssertTrue(system.setSecretText(nil, for: "code"))
            XCTAssertEqual(shown(e, system), "")
        }
    }

    func testOnlyTheLineOfASecretIsMarkedAsSecret() throws {
        try counter(#"Text("1234").secretText("code").counter()"#) { _, e, system in
            XCTAssertTrue(system.setSecretText("1234", for: "code"))
            XCTAssertTrue(system.box(e, maxWidth: 400).key.secret)
        }
        try counter(#"Text("1234").counter()"#) { _, e, system in
            XCTAssertEqual(shown(e, system), "1234")
            XCTAssertFalse(system.box(e, maxWidth: 400).key.secret)
        }
    }

    func testTheLineOfASecretStaysOutOfTheSharedCache() throws {
        for slot in ["code", ""] {
            try counter("Text(\"1234\").secretText(\"\(slot)\").counter()") { _, e, system in
                XCTAssertTrue(system.setSecretText("1234", for: "code"))
                let line = system.box(e, maxWidth: 400).key
                XCTAssertEqual(line.text, "1234")
                XCTAssertEqual(system.cached(line, width: .greatestFiniteMagnitude) != nil, slot.isEmpty)
            }
        }
    }

    func testAPrivateCounterTakesTheMarkOfOtherTexts() throws {
        try counter(#"Text("4711").secure().counter()"#) { _, e, system in
            let line = system.box(e, maxWidth: 400).key
            XCTAssertTrue(line.secret)
            XCTAssertNil(system.cached(line, width: .greatestFiniteMagnitude))
        }
    }

    func testTheSizeAndTheBaselineOfASecretCounterComeFromOneLine() throws {
        try counter(#"Text("").secretText("code").counter()"#) { _, e, system in
            XCTAssertTrue(system.setSecretText("1234", for: "code"))
            let shaped = system.layouts, box = system.box(e, maxWidth: 400)
            XCTAssertGreaterThan(box.size.width, 0)
            XCTAssertGreaterThan(try XCTUnwrap(box.origins.first?.y), 0)
            XCTAssertEqual(system.layouts, shaped + 1)
        }
    }

    func testACounterHasDigitsOfOneWidthUnlessAllItsLettersAre() throws {
        for (look, digits) in [("", true), (".monospaced(false)", true), (".monospaced()", false)] {
            try counter("Text(\"1234\")\(look).counter()") { _, e, system in
                XCTAssertEqual(system.box(e, maxWidth: 400).key.font.digits == true, digits, look)
            }
        }
    }

    func testACounterThatTurnsIntoASecretAndBackDoesNotReuseItsLine() throws {
        for secret in ["1234", "1734"] {
            try counter("state slot = \"\"\nText(\"1234\").secretText(slot).counter()") { runtime, e, system in
                XCTAssertTrue(system.setSecretText(secret, for: "code"))
                for slot in ["", "code", ""] {
                    runtime.set("slot", .string(slot))
                    runtime.flush()
                    XCTAssertEqual(shown(e, system), slot.isEmpty ? "1234" : secret)
                    XCTAssertEqual(system.box(e, maxWidth: 400).key.secret, !slot.isEmpty, slot)
                }
            }
        }
    }
}
