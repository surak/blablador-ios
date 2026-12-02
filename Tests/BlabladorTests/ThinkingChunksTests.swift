import XCTest
@testable import BlabladorCore

/// A long thinking trace is drawn in pieces: one Text of an audit's trace was too big to draw and showed nothing.
final class ThinkingChunksTests: XCTestCase {
    func testPiecesStaySmallAndKeepEveryCharacter() {
        let job = "**m1 · app (access)**\n\n" + String(repeating: "→ read app/main.py\n", count: 400) + String(repeating: "x", count: 5000)
        let trace = Array(repeating: job, count: 50).joined(separator: "\n\n---\n\n")
        let chunks = ThinkingChunks.split(trace)
        XCTAssertTrue(chunks.allSatisfy { $0.count <= 2000 })
        let kept = { (s: String) in s.filter { !$0.isWhitespace } }
        XCTAssertEqual(kept(chunks.joined()), kept(trace))
    }

    func testShortTextIsOnePieceAndParagraphsStaySeparate() {
        XCTAssertEqual(ThinkingChunks.split("  one line\n"), ["one line"])
        XCTAssertEqual(ThinkingChunks.split("a\nb\n\nc"), ["a\nb", "c"])
        XCTAssertEqual(ThinkingChunks.split(""), [])
    }
}
