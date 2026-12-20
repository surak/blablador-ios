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

    func testCutOffToolCallIsNotRunAndTheModelIsTold() async throws {
        let cut = #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"update_plan","arguments":"{\"steps\":[{\"st"}}]},"finish_reason":"length"}]}"#
        let bodies = serve([Self.sse([cut]), Self.sse([#"{"choices":[{"delta":{"content":"Done."},"finish_reason":"stop"}]}"#])])
        store.send("Make a plan")
        try await waitUntilIdle()
        let messages = try XCTUnwrap(bodies().dropFirst().first?["messages"] as? [[String: Any]])
        XCTAssertFalse(messages.contains { $0["role"] as? String == "tool" })
        XCTAssertEqual(messages.last?["content"] as? String, ChatStore.cutOffNote)
        XCTAssertEqual(store.current?.messages.last?.plan.isEmpty, true)
        XCTAssertEqual(store.current?.messages.last?.content, "Done.")
    }

    func testCutOffCallNeverRunsAfterTheRetries() async throws {
        let cut = #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"update_plan","arguments":"{\"steps\":[{\"step\":\"Look\",\"status\":\"done\"}]}"}}]},"finish_reason":"length"}]}"#
        let bodies = serve([Self.sse([cut])])
        store.send("Make a plan")
        try await waitUntilIdle()
        // The retries, then one nudge for the reply left empty once its call is dropped.
        XCTAssertEqual(bodies().count, ChatStore.maxCutOffRetries + 2)
        XCTAssertEqual(store.current?.messages.last?.plan.isEmpty, true)
    }

    func testReplyCutOffForGoodSaysSoAndKeepsTheText() async throws {
        let cut = Self.sse([#"{"choices":[{"delta":{"content":"Part. "},"finish_reason":"length"}]}"#])
        let bodies = serve([cut])
        store.send("Write a long story")
        try await waitUntilIdle()
        XCTAssertEqual(bodies().count, ChatStore.maxCutOffRetries + 1)
        let reply = try XCTUnwrap(store.current?.messages.last)
        XCTAssertEqual(reply.notice, "The reply was cut off at the model's output limit.")
        XCTAssertFalse(reply.isError)
        XCTAssertTrue(reply.content.hasPrefix("Part."))
        // Saved with the message.
        let saved = try JSONDecoder().decode(ChatMessage.self, from: JSONEncoder().encode(reply))
        XCTAssertEqual(saved.notice, reply.notice)
        // Still sent with the next question.
        store.send("Go on")
        try await waitUntilIdle()
        let next = try XCTUnwrap(bodies().last?["messages"] as? [[String: Any]])
        XCTAssertTrue(next.contains { $0["role"] as? String == "assistant" && ($0["content"] as? String)?.hasPrefix("Part.") == true })
    }

    func testReplyFinishedAfterAContinuationHasNoNotice() async throws {
        _ = serve([Self.sse([#"{"choices":[{"delta":{"content":"Part. "},"finish_reason":"length"}]}"#]),
               Self.sse([#"{"choices":[{"delta":{"content":"End."},"finish_reason":"stop"}]}"#])])
        store.send("Write a story")
        try await waitUntilIdle()
        XCTAssertNil(store.current?.messages.last?.notice)
    }

    func testEmptyReplyIsNudgedOnce() async throws {
        let bodies = serve([Self.sse([]), Self.sse([#"{"choices":[{"delta":{"content":"Here."}}]}"#])])
        store.send("Hello")
        try await waitUntilIdle()
        let messages = try XCTUnwrap(bodies().dropFirst().first?["messages"] as? [[String: Any]])
        XCTAssertEqual((messages.last?["content"] as? String)?.hasSuffix(ChatStore.emptyReplyNote), true)
        XCTAssertEqual(store.current?.messages.last?.content, "Here.")
    }

    static let searchCall = #"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"search_chats","arguments":"{\"query\":\"zebra\"}"}}]}}]}"#

    func testFinalRoundOfOnlyToolCallsIsAskedOnceMoreWithToolsRefused() async throws {
        let bodies = serve(Array(repeating: Self.sse([Self.searchCall]), count: 9)
            + [Self.sse([#"{"choices":[{"delta":{"content":"Found nothing."}}]}"#])])
        store.send("Find the zebra chat")
        try await waitUntilIdle()
        let sent = bodies()
        XCTAssertEqual(sent.count, 10)
        XCTAssertEqual(sent.last?["tool_choice"] as? String, "none")
        XCTAssertNil(sent.dropLast().last?["tool_choice"])
        let last = try XCTUnwrap(sent.last?["messages"] as? [[String: Any]])
        XCTAssertEqual((last.last?["content"] as? String)?.hasSuffix(ChatStore.finalAnswerNote), true)
        let reply = try XCTUnwrap(store.current?.messages.last)
        XCTAssertEqual(reply.content, "Found nothing.")
        XCTAssertNil(reply.notice)
    }

    func testOutOfToolRoundsWithoutAnAnswerEndsWithANoticeAndContinues() async throws {
        let bodies = serve([Self.sse([Self.searchCall])])
        store.send("Find the zebra chat")
        try await waitUntilIdle()
        XCTAssertEqual(bodies().count, 10)
        let reply = try XCTUnwrap(store.current?.messages.last)
        XCTAssertFalse(reply.isError)
        XCTAssertNotEqual(reply.content, "No response from the model.")
        XCTAssertEqual(reply.notice, #"Stopped after 8 rounds of tools without writing an answer. Say "continue" to go on."#)
        // "continue" gets what the tools found so far.
        store.send("continue")
        try await waitUntilIdle()
        let next = try XCTUnwrap(bodies()[10]["messages"] as? [[String: Any]])
        let earlier = next.first { $0["role"] as? String == "assistant" }?["content"] as? String ?? ""
        XCTAssertTrue(earlier.contains("search_chats"), earlier)
        XCTAssertTrue(earlier.contains("zebra"), earlier)
    }

    func testToolCallsWrittenAsTextAreRun() async throws {
        let written = #"Let me plan.\n<tool_call>\n{\"name\": \"update_plan\", \"arguments\": {\"steps\": [{\"step\": \"Look\", \"status\": \"done\"}]}}\n</tool_call>"#
        let bodies = serve([Self.sse([#"{"choices":[{"delta":{"content":""#  + written + #""}}]}"#]), Self.sse([#"{"choices":[{"delta":{"content":"Done."}}]}"#])])
        store.send("Make a plan")
        try await waitUntilIdle()
        let messages = try XCTUnwrap(bodies().dropFirst().first?["messages"] as? [[String: Any]])
        XCTAssertEqual(messages.last?["role"] as? String, "tool")
        XCTAssertEqual(store.current?.messages.last?.plan.map(\.text), ["Look"])
    }

    func testTextToolCallFormats() {
        let known: Set = ["read_file", "run_command"]
        let xml = "<tool_call>\n<function=read_file>\n<parameter=path>\na.txt\n</parameter>\n<parameter=limit>\n5\n</parameter>\n</function>\n</tool_call>"
        let calls = ChatStore.textToolCalls(xml, known: known)
        XCTAssertEqual(calls.map(\.name), ["read_file"])
        let arguments = (try? JSONSerialization.jsonObject(with: Data(calls[0].arguments.utf8))) as? [String: Any]
        XCTAssertEqual(arguments?["path"] as? String, "a.txt")
        XCTAssertEqual(arguments?["limit"] as? Int, 5)
        XCTAssertEqual(ChatStore.textToolCalls(#"<tool_call>{"name":"run_command","arguments":"{\"command\":\"ls\"}"}</tool_call>"#, known: known).first?.arguments, #"{"command":"ls"}"#)
        // Unknown tools and broken JSON are left as text.
        XCTAssertTrue(ChatStore.textToolCalls(#"<tool_call>{"name":"rm_rf","arguments":{}}</tool_call>"#, known: known).isEmpty)
        XCTAssertTrue(ChatStore.textToolCalls(#"<tool_call>{"name":"read_file", </tool_call>"#, known: known).isEmpty)
        XCTAssertTrue(ChatStore.textToolCalls("Use <tool_call> tags like this.", known: known).isEmpty)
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

    /// The same cases as Rust `recommended_sampling_by_family` in shared/src/lib.rs.
    func testRecommendedSamplingPerFamily() async throws {
        let s = BlabladorAPI.sampling(for:thinking:)
        XCTAssertEqual(s("Qwen/Qwen3-32B", true), .init(temperature: 0.6, topP: 0.95))
        XCTAssertEqual(s("qwen3-coder", false), .init(temperature: 0.7, topP: 0.8))
        XCTAssertEqual(s("Qwen4-35B-A3B", true), .init(temperature: 1.0, topP: 0.95))
        XCTAssertEqual(s("Qwen4-35B-A3B", false), .init(temperature: 0.7, topP: 0.8))
        XCTAssertNil(s("qwen3.8-flash-next", true), "a later Qwen3.x is not the Qwen3 card")
        XCTAssertEqual(s("deepseek-v4.1-flash-at-hzdr", true), .init(temperature: 1.0, topP: 0.95))
        XCTAssertEqual(s("alias-deepseek-v41-flash-booster", true), .init(temperature: 1.0, topP: 0.95))
        XCTAssertEqual(s("openai/gpt-oss-120b", true), .init(temperature: 1.0, topP: 1.0))
        XCTAssertEqual(s("Kimi-K2-Instruct", true), .init(temperature: 0.6))
        XCTAssertNil(s("alias-kimi-k31-pro", true))
        XCTAssertNil(s("alias-glm-5.3-flash", true))
        XCTAssertNil(s("MiniMax-M2", true))
        XCTAssertNil(s("alias-fast", true))
        XCTAssertNil(s("alias-qwen3-4b-embeddings", true), "not a chat model")
        MockServer.start { _, _ in .init(headers: ["Content-Type": "text/event-stream"], body: Data("data: [DONE]\n\n".utf8)) }
        for try await _ in BlabladorAPI(apiKey: "test").streamChat(model: "qwen3-32b", messages: [], effort: .off) {}
        for try await _ in BlabladorAPI(apiKey: "test").streamChat(model: "other", messages: []) {}
        let bodies = MockServer.requests.map { $0.body.json }.filter { $0["stream"] as? Bool == true }
        XCTAssertEqual(bodies.first?["temperature"] as? Double, 0.7, "effort off samples as non-thinking")
        XCTAssertEqual(bodies.first?["top_p"] as? Double, 0.8)
        XCTAssertNil(bodies.first?["top_k"])
        XCTAssertNil(bodies.last?["temperature"])
    }
}

final class RoleAlternationTests: XCTestCase {
    private func roles(_ messages: [[String: Any]]) -> [String] { messages.map { $0["role"] as? String ?? "" } }

    func testNotesJoinTheToolResultOrUserMessageBefore() {
        var messages: [[String: Any]] = [["role": "user", "content": "Weather?"], ["role": "assistant", "content": ""], ["role": "tool", "content": "Sunny"]]
        ChatStore.addNote(&messages, "Stop using tools now.")
        XCTAssertEqual(roles(messages), ["user", "assistant", "tool"])
        XCTAssertEqual(messages.last?["content"] as? String, "Sunny\n\nStop using tools now.")
        var chat: [[String: Any]] = [["role": "user", "content": "Hi"], ["role": "assistant", "content": "Hello"]]
        ChatStore.addNote(&chat, "Check your answer.")
        XCTAssertEqual(roles(chat), ["user", "assistant", "user"])
        var picture: [[String: Any]] = [["role": "user", "content": [["type": "text", "text": "What is this?"], ["type": "image_url", "image_url": ["url": "data:"]]]]]
        ChatStore.addNote(&picture, "Answer now.")
        XCTAssertEqual(roles(picture), ["user"])
        XCTAssertEqual(((picture[0]["content"] as? [[String: Any]])?.last?["text"]) as? String, "Answer now.")
    }

    func testAdjacentUserMessagesMerge() {
        let merged = ChatStore.merged([["role": "system", "content": "s"], ["role": "user", "content": "a"], ["role": "user", "content": "b"],
                                       ["role": "user", "content": [["type": "text", "text": "c"]]]])
        XCTAssertEqual(roles(merged), ["system", "user", "user"])
        XCTAssertEqual(merged[1]["content"] as? String, "a\n\nb")
    }
}

final class CompactionTests: XCTestCase {
    func testOnlyOlderLongToolResultsAreShortened() {
        let long = String(repeating: "x", count: 10_000)
        let messages: [[String: Any]] = [["role": "user", "content": long]]
            + (0..<(ChatStore.keepToolResults + 2)).map { _ in ["role": "tool", "content": long] } + [["role": "tool", "content": "short"]]
        let contents = ChatStore.pruned(messages).map { $0["content"] as? String ?? "" }
        XCTAssertEqual(contents[0], long)
        XCTAssertEqual(contents[1], String(long.prefix(ChatStore.prunedLength)) + ChatStore.prunedNote)
        XCTAssertEqual(contents[4], long)
        XCTAssertEqual(contents.last, "short")
    }

    func testSummaryAsksForStructure() {
        for heading in ["Goal:", "Requirements:", "Decisions:", "Work state:", "Next:", "Files and links:"] {
            XCTAssertTrue(ChatStore.summaryPrompt.contains(heading))
        }
        XCTAssertEqual(ChatStore.compactionThreshold, 80_000)
    }
}
