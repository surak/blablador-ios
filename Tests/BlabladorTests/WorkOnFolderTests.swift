import XCTest
@testable import BlabladorCore

/// work_on_folder: a normal chat on the Mac becomes an agent chat only when the user says yes.
@MainActor
final class WorkOnFolderTests: XCTestCase {
    private var store: ChatStore!
    private var folder: URL!

    override func setUp() {
        EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests"
        KeychainHelper.service = "de.fz-juelich.blablador.tests"
        KeychainHelper.save("test-key", for: "apiKey")
        BlabladorAPI.reasoningRejected = false
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("work-on-folder-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        store = ChatStore()
        store.newChat()
    }

    override func tearDown() {
        store.stop()
        if let chat = store.current { store.delete(chat) }
        MockServer.stop()
        try? FileManager.default.removeItem(at: folder)
        BlabladorAPI.reasoningRejected = false
        KeychainHelper.service = "de.fz-juelich.blablador"
        EncryptedStorage.keychainService = "de.fz-juelich.blablador"
    }

    static let askCall = #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"w1","function":{"name":"work_on_folder","arguments":"{\"reason\":\"Fix the test\"}"}}]}}]}"#
    static let done = AgentLoopTests.sse([#"{"choices":[{"delta":{"content":"Done."}}]}"#])

    /// Serves `replies` in order to requests that offer tools and returns their bodies.
    private func serve(_ replies: [Data]) -> () -> [[String: Any]] {
        var served = 0
        let lock = NSLock()
        MockServer.start { request, body in
            guard request.url?.path.hasSuffix("chat/completions") == true else { return .init(status: 404, body: Data()) }
            guard body.json["tools"] != nil else {
                return .init(headers: ["Content-Type": "text/event-stream"], body: AgentLoopTests.sse([#"{"choices":[{"delta":{"content":"ok"}}]}"#]))
            }
            let index = lock.withLock { () -> Int in served += 1; return served - 1 }
            return .init(headers: ["Content-Type": "text/event-stream"], body: replies[min(index, replies.count - 1)])
        }
        return {
            MockServer.requests.filter { $0.request.url?.path.hasSuffix("chat/completions") == true }
                .map { $0.body.json }.filter { $0["tools"] != nil }
        }
    }

    private func poll(_ condition: () -> Bool, timeout: TimeInterval = 10) async throws {
        let start = Date()
        while !condition() {
            if Date().timeIntervalSince(start) > timeout { XCTFail("timed out"); return }
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    private func waitUntilIdle() async throws {
        try await Task.sleep(for: .milliseconds(100))
        try await poll { [store] in
            guard let store, !store.isBusy else { return false }
            return store.current?.messages.last?.role == .assistant
        }
    }

    private static func toolNames(_ body: [String: Any]?) -> [String] {
        (body?["tools"] as? [[String: Any]] ?? []).compactMap { ($0["function"] as? [String: Any])?["name"] as? String }
    }

    func testOfferedOnlyOutsideAgentMode() async throws {
        let bodies = serve([Self.done])
        store.send("Hello")
        try await waitUntilIdle()
        XCTAssertTrue(Self.toolNames(bodies().last).contains(WorkOnFolder.name))
        XCTAssertFalse(Self.toolNames(bodies().last).contains("run_command"))

        store.workspace = folder
        store.send("Again")
        try await waitUntilIdle()
        XCTAssertFalse(Self.toolNames(bodies().last).contains(WorkOnFolder.name))
        XCTAssertTrue(Self.toolNames(bodies().last).contains("run_command"))
    }

    func testNothingChangesWithoutTheUsersAnswerAndNotNowIsTold() async throws {
        let bodies = serve([AgentLoopTests.sse([Self.askCall]), Self.done])
        store.send("Fix the failing test in my project")
        try await poll { [store] in store?.folderOffer != nil }
        // Waiting: no folder, no new request.
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertNil(store.workspace)
        XCTAssertNil(store.current?.workspace)
        XCTAssertEqual(bodies().count, 1)
        XCTAssertEqual(store.folderOffer?.reason, "Fix the test")

        store.answerFolderOffer(nil)
        try await waitUntilIdle()
        XCTAssertNil(store.current?.workspace)
        let messages = try XCTUnwrap(bodies().last?["messages"] as? [[String: Any]])
        XCTAssertEqual(messages.last { $0["role"] as? String == "tool" }?["content"] as? String, WorkOnFolder.declined)
        XCTAssertFalse(Self.toolNames(bodies().last).contains("run_command"))
        XCTAssertEqual(store.current?.messages.last?.content, "Done.")
    }

    func testYesContinuesTheTurnInAgentMode() async throws {
        let bodies = serve([AgentLoopTests.sse([Self.askCall]), Self.done])
        store.send("Fix the failing test in my project")
        try await poll { [store] in store?.folderOffer != nil }
        store.answerFolderOffer(folder)
        try await waitUntilIdle()

        XCTAssertEqual(store.current?.workspace, folder.path)
        XCTAssertEqual(store.current?.messages.filter { $0.role == .user }.count, 1)
        let second = try XCTUnwrap(bodies().dropFirst().first)
        let names = Self.toolNames(second)
        XCTAssertTrue(names.contains("run_command"))
        XCTAssertTrue(names.contains("list_files"))
        XCTAssertFalse(names.contains(WorkOnFolder.name))
        let messages = try XCTUnwrap(second["messages"] as? [[String: Any]])
        XCTAssertTrue((messages.first?["content"] as? String ?? "").contains(folder.path))
        XCTAssertEqual(messages.last?["content"] as? String, WorkOnFolder.accepted(folder))
        XCTAssertEqual(store.current?.messages.last?.content, "Done.")
    }

    func testSuggestionIsAnExistingFolderOnly() {
        XCTAssertEqual(WorkOnFolder.suggestion(path: folder.path, last: nil)?.path, folder.standardizedFileURL.path)
        XCTAssertNil(WorkOnFolder.suggestion(path: folder.appendingPathComponent("missing").path, last: nil))
        XCTAssertEqual(WorkOnFolder.suggestion(path: "/no/such/folder", last: folder.path)?.path, folder.standardizedFileURL.path)
    }
}
