import XCTest
@testable import BlabladorCore

final class ReadAloudTests: XCTestCase {
    func testLongTextIsSplitIntoShortPiecesKeepingEveryWord() {
        let sentence = "This is a sentence about potatoes, read aloud by the Mac. "
        let text = String(repeating: sentence, count: 80) + String(repeating: "word ", count: 200)
        let pieces = SpeechSynthesizer.chunks(text)
        XCTAssertGreaterThan(pieces.count, 10)
        XCTAssertTrue(pieces.allSatisfy { $0.count <= 300 })
        let words = { (s: String) in s.split(whereSeparator: \.isWhitespace).joined(separator: " ") }
        XCTAssertEqual(words(pieces.joined(separator: " ")), words(text))
    }

    func testShortTextIsOnePiece() {
        XCTAssertEqual(SpeechSynthesizer.chunks("Hello. Hi."), ["Hello. Hi."])
        XCTAssertEqual(SpeechSynthesizer.chunks("   "), [])
    }
}
