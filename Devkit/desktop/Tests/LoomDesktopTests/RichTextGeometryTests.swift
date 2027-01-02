@testable import LoomDesktop
@testable import LoomRenderer
import LoomCompiler
import LoomCore
import XCTest

final class RichTextGeometryTests: DesktopTextTestCase {
    override var size: CGSize { CGSize(width: 400, height: 240) }

    private func shown(_ source: String, _ state: [String: Value] = [:]) throws -> (screen: Screen, label: Element) {
        let screen = try open(source, state)
        return (screen, try XCTUnwrap(screen.runtime.root.kind == .text ? screen.runtime.root : screen.runtime.root.children.first { $0.kind == .text }))
    }

    func testSpoilerUsesTheLineBoxUntilItsLinkIsRevealed() throws {
        let source = #"Text(spans: [["text": "Public\n"], ["text": "Secret", "link": "open", "spoiler": true]]).font(size: 13).lineHeight(points: 40).textAlign(.center).frame(width: 240)"#
        let (screen, label) = try shown(source), baseline = try screen.baseline(label) + 40, middle = try XCTUnwrap(screen.letters(label, 0..<6).first).midX
        func pointed(_ y: CGFloat) throws -> PointedText { try XCTUnwrap(screen.hostedPage?.text(label, at: CGPoint(x: middle, y: y))) }
        XCTAssertTrue(try pointed(baseline - 35).isConcealed)
        XCTAssertFalse(try pointed(baseline - 39).isConcealed)
        var time = 1.0
        screen.clock.uptime = { time }
        screen.click(screen.window(label).apply(CGPoint(x: middle, y: baseline - 4)))
        screen.frame(size, scale: 1, time: time)
        time += Spoilers.duration
        screen.frame(size, scale: 1, time: time)
        let above = try pointed(baseline - 35), link = try XCTUnwrap(pointed(baseline - 4).link)
        XCTAssertFalse(above.isConcealed)
        XCTAssertNil(above.link)
        XCTAssertEqual(link.target, "open")
        XCTAssertFalse(link.frame.contains(CGPoint(x: middle, y: baseline - 35)))
    }

    func testSpoilerExcludesLineSpacingAndUsesEachLinesDescent() throws {
        func open(_ hidden: Bool) throws -> (screen: Screen, label: Element) {
            try shown(#"Text(spans: [["text": "First\n", "spoiler": \#(hidden)], ["text": "Second", "spoiler": \#(hidden), "size": 24]]).font(size: 16)"#)
        }
        let plain = try open(false), (screen, label) = try open(true), shaper = HostTextShaper(), faces = [16.0, 24].map { Face(family: Palette.system, size: $0, weight: 400) }
        let lines = try plain.screen.letters(plain.label, 0..<12), base = shaper.metrics(faces[0]), height = CGFloat((base.ascent + base.descent).rounded(.down))
        guard lines.count == 2 else { return XCTFail("Expected two lines") }
        let covers = zip(lines, faces).map { line, face in
            let own = shaper.metrics(face), top = line.minY + CGFloat(own.ascent) - height + 2
            return top...top + height + ceil(CGFloat(own.descent))
        }
        for edge in covers.flatMap({ [$0.lowerBound, $0.upperBound] }) {
            for y in [edge - 0.1, edge + 0.1] {
                let pointed = try XCTUnwrap(screen.hostedPage?.text(label, at: CGPoint(x: 5, y: y)))
                XCTAssertEqual(pointed.isConcealed, covers.contains { $0.contains(y) }, "\(y) \(covers)")
            }
        }
    }

    func testLinksFollowTheFontsOnTheirOwnLines() throws {
        for (title, note) in [("Title", "Note"), ("כותרת", "הערה"), ("Title שלום", "Note שלום")] {
            let (screen, label) = try shown("""
            Text(spans: [["text": "\(title)\\n", "size": 32, "link": "large"], ["text": "\(note)", "size": 10, "link": "small"]])
                .font(size: 18).lineHeight(points: 56).padding(6).textAlign(.center).frame(width: 240)
            """)
            let shaper = HostTextShaper(), end = title.utf8.count, base = shaper.metrics(Face(family: Palette.system, size: 18, weight: 400))
            let lines = [(32.0, 0..<end, "large"), (10, end + 1..<end + 1 + note.utf8.count, "small")]
            for (size, bytes, target) in lines {
                let letters = try screen.letters(label, bytes).reduce(CGRect.null) { $0.union($1) }, metrics = shaper.metrics(Face(family: Palette.system, size: size, weight: 400))
                func pointed(_ y: CGFloat) -> (target: String, header: String?, range: Range<Int>?, frame: CGRect)? { screen.hostedPage?.text(label, at: CGPoint(x: letters.minX + 2, y: y))?.link }
                let baseline = letters.minY + CGFloat(metrics.ascent), edges = (letters.minY - 1, letters.maxY + 1)
                XCTAssertEqual(letters.height, CGFloat(metrics.ascent + metrics.descent), accuracy: 0.001)
                XCTAssertEqual([edges.0 + 0.1, edges.1 - 0.1].map { pointed($0)?.target }, [target, target])
                XCTAssertNil(pointed(edges.0 - 0.1))
                let frame = try XCTUnwrap(pointed(baseline - 1)).frame
                XCTAssertEqual(frame.minY, baseline - CGFloat(base.ascent), accuracy: 0.001)
                XCTAssertEqual(frame.maxY, baseline + CGFloat(base.descent), accuracy: 0.001)
            }
        }
    }

    func testThousandsOfLinksAreFoundQuickly() throws {
        let source = Value.string(String(repeating: "[a](https://a.b)\n", count: 20_000))
        let (screen, label) = try shown("state source = \"\"\nVStack { Text(source).markdown(.rich) }", ["source": source]), height = label.frame.height / 20_000
        XCTAssertEqual(screen.hostedPage?.textStyles(label)?.links.map(\.range), (0..<20_000).map { $0 * 2..<$0 * 2 + 1 })
        func link(_ line: Int) -> (target: String, header: String?, range: Range<Int>?, frame: CGRect)? { screen.hostedPage?.text(label, at: CGPoint(x: 2, y: (CGFloat(line) + 0.5) * height))?.link }
        let begun = ContinuousClock.now, links = [0, 9_999, 19_999].map(link)
        XCTAssertLessThan(ContinuousClock.now - begun, .seconds(1))
        XCTAssertEqual(links.map { $0?.range?.lowerBound }, [0, 19_998, 39_998])
        let frames = try stride(from: 0, to: 20_000, by: 97).map { line in
            let found = try XCTUnwrap(link(line))
            XCTAssertEqual(found.range, line * 2..<line * 2 + 1)
            return found.frame.minY
        }
        for (above, below) in zip(frames, frames.dropFirst()) { XCTAssertEqual(below - above, height * 97, accuracy: 0.1) }
    }

    func testALetterWiderThanItsLineStillAlignsInsideTheBox() throws {
        func edges(_ align: String) throws -> CGRect {
            let (screen, label) = try shown("VStack { Text(\"W\").font(size: 36).firstLineIndent(2).textAlign(.\(align)).frame(width: 8) }")
            return try XCTUnwrap(screen.letters(label, 0..<1).first)
        }
        let start = try edges("leading")
        XCTAssertGreaterThan(start.width, 8)
        XCTAssertEqual(start.minX, 2, accuracy: 0.01)
        XCTAssertEqual(try edges("center").midX, 5, accuracy: 0.5)
        XCTAssertEqual(try edges("trailing").maxX, 8, accuracy: 0.5)
    }

    func testNaturalAlignmentKeepsTheRightEdgeOfAWideHebrewLetter() throws {
        let (screen, label) = try shown(#"VStack { Text("ש").font(size: 36).textAlign(.natural).frame(width: 6) }"#)
        let letter = try XCTUnwrap(screen.letters(label, 0..<2).first)
        XCTAssertGreaterThan(letter.width, 6)
        XCTAssertEqual(letter.maxX, 6, accuracy: 0.5)
    }

    func testSmoothCenterKeepsHalfPointsWithoutChangingLineBreaks() throws {
        for source in [#"Text("Title\nSubtitle")"#, #"Text(spans: [["text": "Code", "quote": ["id": "q", "header": "Title", "link": "copy"]]])"#] {
            func letters(_ modifiers: String) throws -> [CGRect] {
                let natural = try shown("VStack { \(source) }").label.frame.width, (screen, label) = try shown("VStack { \(source)\(modifiers).frame(width: \(Double(natural) + 31)) }")
                return try screen.painted(label).letters.map(\.rect)
            }
            let plain = try letters(".textAlign(.center)"), smooth = try letters(".textAlign(.center).smoothFonts()")
            XCTAssertEqual(smooth.count, plain.count)
            for (a, b) in zip(smooth, plain) { XCTAssertEqual(a.minX, b.minX - 0.5, accuracy: 0.01) }
            XCTAssertEqual(try letters(".textAlign(.trailing)"), try letters(".textAlign(.trailing).smoothFonts()"))
        }
    }
}
