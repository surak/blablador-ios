#if os(macOS)
import XCTest
@testable import BlabladorCore

final class LeanProofTests: XCTestCase {
    func testProofCommand() {
        XCTAssertEqual(ProofCommand.parse("/proof"), "")
        XCTAssertEqual(ProofCommand.parse("  /proof  √2 is irrational "), "√2 is irrational")
        XCTAssertNil(ProofCommand.parse("/proofs"))
        XCTAssertNil(ProofCommand.parse("prove it"))
    }

    func testBlaLines() {
        XCTAssertEqual(BlaLine.parse(#"{"type":"session","id":"20261210-1"}"#), .session("20261210-1"))
        XCTAssertEqual(BlaLine.parse(#"{"type":"tool_end","name":"proof_verify","content":"ACCEPTED","is_error":false}"#),
                       .toolEnd(name: "proof_verify", content: "ACCEPTED", isError: false))
        XCTAssertEqual(BlaLine.parse(#"{"type":"reply_end"}"#), .replyEnd)
        XCTAssertNil(BlaLine.parse("plain text"))
    }

    func testTitle() {
        XCTAssertEqual(LeanProof.title("/proof the square root of 2 is irrational"), "Proof: the square root of 2 is irrational")
        XCTAssertEqual(LeanProof.title("/proof"), "Proof")
    }

    @MainActor
    func testTheChatKeepsItsBlaSession() throws {
        let data = try JSONEncoder().encode({ var c = Conversation(title: "p", model: "m"); c.blaSession = "s1"; return c }())
        XCTAssertEqual(try JSONDecoder().decode(Conversation.self, from: data).blaSession, "s1")
    }
}
#endif
