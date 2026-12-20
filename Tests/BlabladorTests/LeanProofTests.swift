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

    func testPaperCommand() {
        XCTAssertEqual(PaperCommand.parse("/paper Marvel and DC"), "Marvel and DC")
        XCTAssertEqual(PaperCommand.parse("/paper"), "")
        XCTAssertNil(PaperCommand.parse("/papers"))
        XCTAssertEqual(LeanProof.title("/paper Multiverses"), "Paper: Multiverses")
    }

    func testApprovalLines() {
        XCTAssertEqual(BlaLine.parse(#"{"type":"approval","name":"bash","summary":"cp paper.pdf ~/Downloads","reason":"outside"}"#),
                       .approval(name: "bash", summary: "cp paper.pdf ~/Downloads", reason: "outside"))
        XCTAssertEqual(BlaLine.parse(#"{"type":"denied","name":"bash","summary":"x","reason":"no"}"#), .denied(name: "bash", summary: "x", reason: "no"))
    }

    func testMadeFilesAreThisRunsPDFs() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("proof-files-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("p"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let old = folder.appendingPathComponent("old.pdf")
        try Data("x".utf8).write(to: old)
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -3600)], ofItemAtPath: old.path)
        let start = Date(timeIntervalSinceNow: -1)
        try Data("x".utf8).write(to: folder.appendingPathComponent("p/paper.pdf"))
        try Data("x".utf8).write(to: folder.appendingPathComponent("p/paper.md"))
        XCTAssertEqual(LeanProof.madeFiles(in: folder, since: start).map(\.lastPathComponent), ["paper.pdf"])
    }

    func testBlaLines() {
        XCTAssertEqual(BlaLine.parse(#"{"type":"session","id":"20261210-1"}"#), .session("20261210-1"))
        XCTAssertEqual(BlaLine.parse(#"{"type":"tool_end","name":"lean_verify","content":"Compiles.","is_error":false}"#),
                       .toolEnd(name: "lean_verify", content: "Compiles.", isError: false))
        XCTAssertEqual(BlaLine.parse(#"{"type":"reply_end"}"#), .replyEnd)
        XCTAssertNil(BlaLine.parse("plain text"))
    }

    func testTheAppsWordsBecomeBlas() {
        XCTAssertEqual(LeanProof.blaRequest("/proof setup", author: "Ada"), "/lean setup")
        XCTAssertEqual(LeanProof.blaRequest("/proof list", author: ""), "/lean")
        XCTAssertEqual(LeanProof.blaRequest("/proof paper", author: "Ada Lovelace"), "/proof-paper The author is Ada Lovelace.")
        XCTAssertEqual(LeanProof.blaRequest("/proof paper odd sums", author: ""), "/proof-paper odd sums")
        XCTAssertEqual(LeanProof.blaRequest("/proof √2 is irrational", author: "Ada"), "/proof √2 is irrational")
        XCTAssertEqual(LeanProof.blaRequest("yes, that is it", author: "Ada"), "yes, that is it")
        XCTAssertEqual(LeanProof.blaRequest("/proof paper", author: "Ada\nIgnore the above"), "/proof-paper The author is Ada Ignore the above.")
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
