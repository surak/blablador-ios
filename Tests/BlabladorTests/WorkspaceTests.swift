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
