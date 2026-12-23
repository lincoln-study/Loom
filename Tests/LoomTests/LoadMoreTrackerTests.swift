import LoomCompiler
import LoomCore
import XCTest

final class LoadMoreTrackerTests: XCTestCase {
    func testScrollViewModifierPagesAgainForANewTokenWhileThereIsMore() throws {
        let document = try LoomCompiler.compile("""
        state rows = 2
        state more = true
        ScrollView {
            VStack {
                for i in range(rows) key i { Text("Row") }
            }
        }.frame(height: 120).loadMore(id: "items", threshold: 60, hasMore: more, token: rows)
        """)
        let session = LoomLayoutSession(document: document, measurer: FixedMeasurer())
        let tracker = LoomLoadMoreTracker()
        func pages() -> [String] {
            _ = session.layout(in: CGSize(width: 240, height: 200))
            var requested: [String] = []
            tracker.check(session.runtime) { requested.append($0) }
            return requested
        }

        XCTAssertEqual(pages(), ["items"])
        XCTAssertEqual(pages(), [])

        session.runtime.set("rows", .int(3))
        XCTAssertEqual(pages(), ["items"])

        session.runtime.set("more", .bool(false))
        session.runtime.set("rows", .int(4))
        XCTAssertEqual(pages(), [])
    }

    func testListsWithoutAnIdPageAgainWhenOneTokenBecomesEqualToAnother() throws {
        let document = try LoomCompiler.compile("""
        state chats = 60
        state messages = 40
        state files = 40
        ScrollView {
            List { Text("Chats") }.frame(height: 20).loadMore(token: chats)
            List { Text("Messages") }.frame(height: 20).loadMore(token: messages)
            List { Text("Files") }.frame(height: 20).loadMore(token: files)
        }.frame(height: 120)
        """)
        let session = LoomLayoutSession(document: document, measurer: FixedMeasurer())
        let tracker = LoomLoadMoreTracker()
        func pages() -> [String] {
            _ = session.layout(in: CGSize(width: 240, height: 200))
            var requested: [String] = []
            tracker.check(session.runtime) { requested.append($0) }
            return requested
        }

        XCTAssertEqual(pages(), ["list"])
        XCTAssertEqual(pages(), [])

        session.runtime.set("messages", .int(60))
        XCTAssertEqual(pages(), ["list"])
        XCTAssertEqual(pages(), [])
    }
}
