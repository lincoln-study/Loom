import LoomCompiler
import LoomCore
import XCTest

final class ButtonStateTests: XCTestCase {
    private var runtime: LoomRuntime?

    private func elements(_ source: String) throws -> (String) throws -> Element {
        let runtime = LoomRuntime(document: try LoomCompiler.compile(source))
        _ = runtime.flush()
        self.runtime = runtime
        var found: [String: Element] = [:]
        runtime.root.forEachDescendant { found[$0.style.id] = $0 }
        return { try XCTUnwrap(found[$0], $0) }
    }

    func testTheNearestButtonOrTappableViewOwnsTheState() throws {
        let element = try elements("""
        VStack {
            HStack {
                Image("star").id("icon")
                Button { Text("Go").id("title") }.onTap { emit("go") }.id("button")
                Rect().onTap { emit("rect") }.id("rect")
            }.onTap { emit("row") }.id("row")
            Text("Free").id("free")
        }
        """)
        let owners: [String: String] = ["icon": "row", "title": "button", "button": "button", "rect": "rect", "row": "row"]
        for (id, owner) in owners { XCTAssertEqual(try element(id).stateOwner?.style.id, owner, id) }
        XCTAssertNil(try element("free").stateOwner)
    }

    func testAStateImageReplacesTheTintAndAPressWinsOverHover() throws {
        let element = try elements("""
        VStack {
            Button {
                Image("star").hoverImage("lit").pressImage("down").hoverTint(.accent).pressTint(.text).id("images")
                Image("star").hoverTint(.accent).pressTint(.text).id("tints")
            }.onTap { emit("go") }.id("button")
            Button {
                Image("star").hoverImage("lit").pressImage("down").id("off")
            }.onTap { emit("go") }.disabled(true).id("disabled")
        }
        """)
        let button = try element("button"), images = try element("images"), tints = try element("tints")
        let accent = ColorRef.token("accent"), text = ColorRef.token("text")
        for (pressed, hovered, image, tint) in [(true, false, "down", text), (true, true, "down", text), (false, true, "lit", accent)] {
            let shown = try XCTUnwrap(images.stateContent(of: button, pressed: pressed, hovered: hovered))
            XCTAssertEqual(shown.image, image)
            XCTAssertNil(shown.tint)
            let tinted = try XCTUnwrap(tints.stateContent(of: button, pressed: pressed, hovered: hovered))
            XCTAssertNil(tinted.image)
            XCTAssertEqual(tinted.tint, tint)
        }
        XCTAssertNil(images.stateContent(of: button, pressed: false, hovered: false))
        let off = try element("off"), disabled = try element("disabled")
        XCTAssertNil(off.stateContent(of: disabled, pressed: true, hovered: false))
        XCTAssertNil(off.stateContent(of: disabled, pressed: false, hovered: true))
    }

    func testAHoverFillKeepsTheViewsOwnColours() throws {
        let element = try elements("""
        VStack {
            Rect().hoverColor(.accent).onTap { emit("a") }.id("own")
            Rect().pressColor(.accent).onTap { emit("b") }.id("press")
            Rect().onTap { emit("c") }.id("plain")
            Rect().hoverColor(.accent).onTap { emit("d") }.disabled(true).id("disabled")
        }
        """)
        for feedback in [false, true] {
            XCTAssertEqual(try element("own").hoverFill(feedback: feedback), ColorRef.token("accent"))
            XCTAssertNil(try element("press").hoverFill(feedback: feedback))
            XCTAssertNil(try element("disabled").hoverFill(feedback: feedback))
        }
        XCTAssertNil(try element("plain").hoverFill(feedback: false))
        XCTAssertEqual(try element("plain").hoverFill(feedback: true), ColorRef.token("highlight"))
    }

    func testOnlyAPressWithoutItsOwnColourDims() throws {
        let element = try elements("""
        VStack {
            Rect().onTap { emit("a") }.id("plain")
            Rect().pressOpacity(0.3).onTap { emit("b") }.id("deep")
            Rect().pressOpacity(1).onTap { emit("c") }.id("steady")
            Rect().pressColor(.accent).onTap { emit("d") }.id("press")
            Rect().hoverColor(.accent).onTap { emit("e") }.id("hover")
            Rect().ripple(.accent).onTap { emit("f") }.id("ripple")
        }
        """)
        for id in ["plain", "deep"] {
            XCTAssertTrue(try element(id).dimsOnPress(feedback: false), id)
            XCTAssertFalse(try element(id).dimsOnPress(feedback: true), id)
        }
        for id in ["steady", "press", "hover", "ripple"] { XCTAssertFalse(try element(id).dimsOnPress(feedback: false), id) }
    }

    func testButtonFeedbackNeedsAnEnabledButton() throws {
        let element = try elements("""
        VStack {
            Button { Text("Go") }.onTap { emit("a") }.id("button")
            Rect().onTap { emit("b") }.accessibility("Row", role: "button").id("role")
            Rect().onTap { emit("c") }.id("tap")
            Rect().accessibility("Row", role: "button").id("label")
            Button { Text("Off") }.onTap { emit("d") }.disabled(true).id("disabled")
        }
        """)
        for id in ["button", "role"] { XCTAssertTrue(try element(id).takesButtonFeedback, id) }
        for id in ["tap", "label", "disabled"] { XCTAssertFalse(try element(id).takesButtonFeedback, id) }
    }

    func testEveryDocumentedCursorHasItsOwnShape() {
        let documented = [
            "arrow", "pointingHand", "iBeam", "crosshair", "openHand", "closedHand", "resizeLeftRight", "resizeUpDown",
            "operationNotAllowed", "dragCopy", "contextualMenu",
        ]
        for name in documented { XCTAssertEqual(LoomCursor(name: name)?.rawValue, name) }
        for cursor in LoomCursor.allCases { XCTAssertEqual(LoomCursor(name: cursor.rawValue), cursor) }
        XCTAssertEqual(LoomCursor(name: "pointer"), .pointingHand)
        XCTAssertEqual(LoomCursor(name: "text"), .iBeam)
        for name in ["", "hand", "IBeam"] { XCTAssertNil(LoomCursor(name: name), name) }
    }
}
