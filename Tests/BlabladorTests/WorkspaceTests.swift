import XCTest
@testable import BlabladorCore

/// Agent file tools stay in their folder unless the user allows a path outside it.
final class WorkspaceTests: XCTestCase {
    func testOutsidePathsNeedPermission() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("ws-\(UUID().uuidString)")
        let other = FileManager.default.temporaryDirectory.appendingPathComponent("other-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root); try? FileManager.default.removeItem(at: other) }
        let file = other.appendingPathComponent("note.txt")
        try "hello".write(to: file, atomically: true, encoding: .utf8)

        XCTAssertNil(AgentTools.leavesWorkspace("read_file", ["path": "a.txt"], in: root))
        XCTAssertNotNil(AgentTools.leavesWorkspace("read_file", ["path": file.path], in: root))
        XCTAssertNotNil(AgentTools.leavesWorkspace("list_files", ["path": "~"], in: root))
        XCTAssertNil(AgentTools.leavesWorkspace("run_command", ["path": "/"], in: root))

        XCTAssertThrowsError(try AgentTools.run("read_file", ["path": file.path], in: root))
        XCTAssertTrue(try AgentTools.run("read_file", ["path": file.path], in: root, outside: true).contains("hello"))
        XCTAssertThrowsError(try AgentTools.run("write_file", ["path": other.appendingPathComponent(".git/hooks/x").path, "content": "x"], in: root, outside: true))
    }
}

final class AgentPromptTests: XCTestCase {
    func testPromptAsksToExploreAndVerify() {
        let prompt = AgentTools.systemPrompt(workspace: URL(fileURLWithPath: "/tmp/project"))
        XCTAssertFalse(prompt.contains("Read only what the task needs"))
        XCTAssertFalse(prompt.contains("fails twice"))
        XCTAssertFalse(prompt.contains("add tests"))
        XCTAssertTrue(prompt.contains("Explore enough"))
        XCTAssertTrue(prompt.contains("Verify your work"))
        XCTAssertTrue(prompt.contains("Never end with a promise"))
        XCTAssertTrue(prompt.contains("not to read or search files"))
    }

    func testBaseComesBeforeTheUsersPrompt() {
        XCTAssertEqual(AgentPrompt.system("  Be brief. "), AgentPrompt.base + "\n\nBe brief.")
        XCTAssertEqual(AgentPrompt.system(""), AgentPrompt.base)
        XCTAssertTrue(AgentPrompt.base.contains("Never end with a promise"))
    }
}

final class FamilyGuidanceTests: XCTestCase {
    func testGuidanceOnlyForOpenWeightFamilies() {
        XCTAssertEqual(AgentTools.familyGuidance(model: "Qwen3-Coder-30B"), AgentTools.toolUse + " Make tool calls only through the tool interface, never as text in your reply.")
        XCTAssertEqual(AgentTools.familyGuidance(model: "GLM-4.6"), AgentTools.toolUse)
        XCTAssertNotNil(AgentTools.familyGuidance(model: "deepseek-ai/DeepSeek-V3"))
        XCTAssertNotNil(AgentTools.familyGuidance(model: "openai/gpt-oss-120b"))
        XCTAssertNil(AgentTools.familyGuidance(model: "some-other-model"))
    }
}

final class LooseEditTests: XCTestCase {
    private func edit(_ text: String, old: String, new: String) throws -> (String, String) {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try text.write(to: root.appendingPathComponent("a.swift"), atomically: true, encoding: .utf8)
        let output = try AgentTools.run("edit_file", ["path": "a.swift", "old_text": old, "new_text": new], in: root)
        return (try String(contentsOf: root.appendingPathComponent("a.swift"), encoding: .utf8), output)
    }

    func testTrailingSpacesAndIndentation() throws {
        let (text, output) = try edit("func a() {  \n    return 1\n}\n", old: "func a() {\n    return 1\n", new: "func a() {\n    return 2\n")
        XCTAssertEqual(text, "func a() {\n    return 2\n}\n")
        XCTAssertTrue(output.contains("ignoring trailing spaces"))
        let (indented, how) = try edit("if x {\n\tcall()\n}\n", old: "    call()", new: "\tother()")
        XCTAssertEqual(indented, "if x {\n\tother()\n}\n")
        XCTAssertTrue(how.contains("ignoring indentation"))
    }

    func testQuotesAndDashes() throws {
        let (text, _) = try edit("let s = \"a – b\"\n", old: "let s = \u{201C}a - b\u{201D}", new: "let s = \"c\"")
        XCTAssertEqual(text, "let s = \"c\"\n")
    }

    func testTrailingBlankLineAndCRLF() throws {
        XCTAssertEqual(try edit("a  \n\nb\n", old: "a\n\n", new: "c\n\n").0, "c\n\nb\n")
        XCTAssertEqual(try edit("a\r\nb\r\n", old: "a\n", new: "c\n").0, "c\r\nb\r\n")
    }

    func testIndentationKeptAndLeadingNewline() throws {
        XCTAssertEqual(try edit("def f():\n    if x == \u{201C}a\u{201D}:\n        pass\n", old: "if x == \"a\":", new: "if x == \"b\":").0,
                       "def f():\n    if x == \"b\":\n        pass\n")
        XCTAssertEqual(try edit("a\nfoo  \nb\n", old: "\nfoo\n", new: "\nbar\n").0, "a\nbar\nb\n")
        XCTAssertThrowsError(try edit("a\nfoo  \nb\n\nfoo  \n", old: "\nfoo\n", new: "\nbar\n"))
        let (crlf, how) = try edit("if x {\r\n\tcall()\r\n}\r\n", old: "    call()", new: "    other()")
        XCTAssertEqual(crlf, "if x {\r\n\tother()\r\n}\r\n")
        XCTAssertTrue(how.contains("ignoring indentation"))
    }

    func testAmbiguousOrMissingStillFails() {
        XCTAssertThrowsError(try edit("x()\nx()\n", old: "x() ", new: "y()"))
        XCTAssertThrowsError(try edit("a\n", old: "b", new: "c"))
    }
}

final class SavedOutputTests: XCTestCase {
    func testLongOutputKeepsHeadAndTailAndIsSaved() throws {
        let text = "FIRST ERROR\n" + String(repeating: "x", count: 50_000) + "\nLAST LINE"
        let output = AgentTools.truncatedSaving(text, limit: 1_000)
        XCTAssertTrue(output.hasPrefix("FIRST ERROR"))
        XCTAssertTrue(output.contains("LAST LINE"))
        let path = try XCTUnwrap(output.range(of: "saved to ").map { output[$0.upperBound...].prefix { $0 != ":" } }).description
        defer { try? FileManager.default.removeItem(atPath: path) }
        XCTAssertEqual(try String(contentsOfFile: path, encoding: .utf8), text)
        // It is outside the folder, so reading it is asked for like any other outside path; once allowed, both
        // read_file and search_files work on it.
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        XCTAssertNotNil(AgentTools.leavesWorkspace("read_file", ["path": path], in: root))
        XCTAssertThrowsError(try AgentTools.run("read_file", ["path": path], in: root))
        XCTAssertTrue(try AgentTools.run("read_file", ["path": path, "limit": 1], in: root, outside: true).contains("FIRST ERROR"))
        XCTAssertTrue(try AgentTools.run("search_files", ["path": path, "pattern": "LAST LINE"], in: root, outside: true).contains("LAST LINE"))
        // A long edit diff keeps its end too.
        XCTAssertTrue(AgentTools.diff(String(repeating: "a\n", count: 3_000), "END").contains("+ END"))
        XCTAssertEqual(AgentTools.truncatedSaving("short", limit: 1_000), "short")
    }
}

final class NestedInstructionsTests: XCTestCase {
    func testNestedAgentsFilesComeOnceNearestLast() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let deep = root.appendingPathComponent("app/src", isDirectory: true)
        try FileManager.default.createDirectory(at: deep, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try "root rules".write(to: root.appendingPathComponent("AGENTS.md"), atomically: true, encoding: .utf8)
        try "app rules".write(to: root.appendingPathComponent("app/AGENTS.md"), atomically: true, encoding: .utf8)
        try "src rules".write(to: deep.appendingPathComponent("CLAUDE.md"), atomically: true, encoding: .utf8)
        let first = AgentTools.nestedInstructions(for: "app/src/main.c", in: root, given: [])
        XCTAssertEqual(first.folders, ["app", "app/src"])
        XCTAssertFalse(first.text.contains("root rules"))
        XCTAssertLessThan(try XCTUnwrap(first.text.range(of: "app rules")).lowerBound, try XCTUnwrap(first.text.range(of: "src rules")).lowerBound)
        XCTAssertEqual(AgentTools.nestedInstructions(for: "app/src/other.c", in: root, given: Set(first.folders)).text, "")
        XCTAssertEqual(AgentTools.nestedInstructions(for: "top.c", in: root, given: []).folders, [])
        XCTAssertEqual(AgentTools.nestedInstructions(for: "/etc/hosts", in: root, given: []).folders, [])
    }
}
