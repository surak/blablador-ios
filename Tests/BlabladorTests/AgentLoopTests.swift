import XCTest
@testable import BlabladorCore

/// The tool loop in `ChatStore.runTurn`, against a fake server that answers chat requests in turn.
@MainActor
final class AgentLoopTests: XCTestCase {
    private var store: ChatStore!

    override func setUp() {
        EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests"
        KeychainHelper.service = "de.fz-juelich.blablador.tests"
        KeychainHelper.save("test-key", for: "apiKey")
        BlabladorAPI.reasoningRejected = false
        store = ChatStore()
        store.newChat()
    }

    override func tearDown() {
        MockServer.stop()
        BlabladorAPI.reasoningRejected = false
        KeychainHelper.service = "de.fz-juelich.blablador"
        EncryptedStorage.keychainService = "de.fz-juelich.blablador"
    }

    static func sse(_ chunks: [String]) -> Data {
        Data((chunks.map { "data: \($0)\n\n" }.joined() + "data: [DONE]\n\n").utf8)
    }

    static let planCall = #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"update_plan","arguments":"{\"steps\":[{\"step\":\"Look\",\"status\":\"done\"}]}"}}]}}]}"#

    /// Serves `replies` in order to the reply's own requests (those that offer tools; the last reply repeats),
    /// "ok" to side requests such as titles, and returns the bodies of the reply's requests.
    private func serve(_ replies: [Data]) -> () -> [[String: Any]] {
        var served = 0
        let lock = NSLock()
        MockServer.start { request, body in
            guard request.url?.path.hasSuffix("chat/completions") == true else { return .init(status: 404, body: Data()) }
            guard body.json["tools"] != nil else {
                return .init(headers: ["Content-Type": "text/event-stream"], body: Self.sse([#"{"choices":[{"delta":{"content":"ok"}}]}"#]))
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

    /// Waits until the open chat has a reply and nothing is running.
    private func waitUntilIdle() async throws {
        try await Task.sleep(for: .milliseconds(100))
        try await poll { [store] in
            guard let store, !store.isBusy else { return false }
            return store.current?.messages.last?.role == .assistant
        }
    }

    func testReasoningGoesBackWithToolCalls() async throws {
        let bodies = serve([
            Self.sse([#"{"choices":[{"delta":{"reasoning_content":"I plan first."}}]}"#, Self.planCall]),
            Self.sse([#"{"choices":[{"delta":{"content":"Done."}}]}"#])
        ])
        store.send("Make a plan")
        try await waitUntilIdle()
        let second = try XCTUnwrap(bodies().dropFirst().first)
        let assistant = (second["messages"] as? [[String: Any]] ?? []).first { $0["tool_calls"] != nil }
        XCTAssertEqual(assistant?["reasoning_content"] as? String, "I plan first.")
        XCTAssertEqual(assistant?["reasoning"] as? String, "I plan first.")
    }

    func testServerThatRejectsReasoningGetsItWithoutAndIsRemembered() async throws {
        MockServer.start { _, body in
            let messages = body.json["messages"] as? [[String: Any]] ?? []
            if messages.contains(where: { $0["reasoning_content"] != nil || $0["reasoning"] != nil }) {
                return .init(status: 400, body: Data("unknown field reasoning_content".utf8))
            }
            return .init(headers: ["Content-Type": "text/event-stream"], body: Self.sse([#"{"choices":[{"delta":{"content":"ok"}}]}"#]))
        }
        let messages: [[String: Any]] = [["role": "user", "content": "hi"], ["role": "assistant", "content": "x", "reasoning_content": "r", "reasoning": "r"]]
        var text = ""
        for try await event in BlabladorAPI(apiKey: "test").streamChat(model: "m", messages: messages) {
            if case let .content(piece) = event { text += piece }
        }
        XCTAssertEqual(text, "ok")
        XCTAssertTrue(BlabladorAPI.reasoningRejected)
        // Only for this endpoint.
        XCTAssertFalse(BlabladorAPI.reasoningRejectedEndpoints.contains("https://other.example/v1"))
    }

    func testReasoningStreamedAsReasoningGoesBack() async throws {
        let bodies = serve([
            Self.sse([#"{"choices":[{"delta":{"reasoning":"Plan."}}]}"#, Self.planCall]),
            Self.sse([#"{"choices":[{"delta":{"content":"Done."}}]}"#])
        ])
        store.send("Make a plan")
        try await waitUntilIdle()
        let assistant = (bodies().dropFirst().first?["messages"] as? [[String: Any]] ?? []).first { $0["tool_calls"] != nil }
        XCTAssertEqual(assistant?["reasoning"] as? String, "Plan.")
    }
}

final class SamplingTests: XCTestCase {
    override func tearDown() { MockServer.stop() }

    func testRecommendedSamplingPerFamily() async throws {
        XCTAssertEqual(BlabladorAPI.sampling(for: "Qwen3-Coder-30B"), .init(temperature: 0.7, topP: 0.8, topK: 20))
        XCTAssertEqual(BlabladorAPI.sampling(for: "Qwen3-235B-Thinking"), .init(temperature: 0.6, topP: 0.95, topK: 20))
        XCTAssertEqual(BlabladorAPI.sampling(for: "Kimi-K2"), .init(temperature: 0.6))
        XCTAssertEqual(BlabladorAPI.sampling(for: "MiniMax-M2")?.topK, 40)
        XCTAssertEqual(BlabladorAPI.sampling(for: "openai/gpt-oss-120b")?.temperature, 1.0)
        XCTAssertNil(BlabladorAPI.sampling(for: "some-other-model"))
        MockServer.start { _, _ in .init(headers: ["Content-Type": "text/event-stream"], body: Data("data: [DONE]\n\n".utf8)) }
        for try await _ in BlabladorAPI(apiKey: "test").streamChat(model: "deepseek-r1", messages: []) {}
        for try await _ in BlabladorAPI(apiKey: "test").streamChat(model: "other", messages: []) {}
        let bodies = MockServer.requests.map { $0.body.json }.filter { $0["stream"] as? Bool == true }
        XCTAssertEqual(bodies.first?["temperature"] as? Double, 0.6)
        XCTAssertEqual(bodies.first?["top_p"] as? Double, 0.95)
        XCTAssertNil(bodies.last?["temperature"])
    }
}
