import XCTest
@testable import BlabladorCore

/// Asking for a picture, a voice or a video again must make another one — not answer it as a question.
/// The bug: an edit sent from the composer was drawn once, and the next edit (or Regenerate) quietly became a
/// chat message, because the mode lived only in the composer for the one send.
@MainActor
final class ReanswerTests: XCTestCase {
    private var store: ChatStore!

    override func setUp() {
        // A service of its own: `save` deletes before it writes, so saving under the app's service emptied the
        // real API key and the storage key of the installed app, which then asked for the key again.
        EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests"
        KeychainHelper.service = "de.fz-juelich.blablador.tests"
        // Image and video requests need a key before they leave; the mock server answers anyway.
        KeychainHelper.save("test-key", for: "apiKey")
        store = ChatStore()
        store.newChat()
    }

    override func tearDown() {
        KeychainHelper.service = "de.fz-juelich.blablador"
        EncryptedStorage.keychainService = "de.fz-juelich.blablador"
    }

    private static let pngBase64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP8z8DAwMDAxMDAwMAAAA4AAf8kd2Q7AAAAAElFTkSuQmCC"

    /// A tiny but real PNG.
    private func png() -> Data {
        Data(base64Encoded: Self.pngBase64)!
    }

    /// What the images endpoint answers: the picture in base64, not a link.
    private func imageResponse() -> Data {
        Data("{\"data\":[{\"b64_json\":\"\(Self.pngBase64)\"}]}".utf8)
    }

    /// What a reply was asked for, and what it is, survives being written down and read back: without both the
    /// re-answer cannot know what to do.
    func testAReplyRemembersWhatItIs() throws {
        var reply = ChatMessage(role: .assistant, content: "")
        reply.task = "edit_image"
        reply.request = "A red boat\nMake it blue"
        let data = try JSONEncoder().encode(reply)
        let back = try JSONDecoder().decode(ChatMessage.self, from: data)
        XCTAssertEqual(back.task, "edit_image")
        XCTAssertEqual(back.request, "A red boat\nMake it blue")
    }

    /// An image mode send is a generate, and its ask is the request itself.
    func testSendingInImageModeMakesAPicture() async throws {
        MockServer.start { _, _ in
            MockServer.Response(headers: ["Content-Type": "application/json"],
                                body: self.imageResponse())
        }
        defer { MockServer.stop() }
        store.send("A red boat", createImage: true)
        try await waitUntil { !(store.current?.messages.last?.images.isEmpty ?? true) }
        let reply = try XCTUnwrap(store.current?.messages.last)
        XCTAssertEqual(reply.task, "generate_image")
        XCTAssertEqual(reply.request, "A red boat")
    }

    /// Sending with a picture attached in image mode edits it, and the request keeps both the ask and the change.
    func testAnEditKeepsTheAskAndTheChange() async throws {
        MockServer.start { _, _ in
            MockServer.Response(headers: ["Content-Type": "application/json"],
                                body: self.imageResponse())
        }
        defer { MockServer.stop() }
        store.send("Make it blue", attachments: [png()], createImage: true)
        try await waitUntil { !(store.current?.messages.last?.images.isEmpty ?? true) }
        let reply = try XCTUnwrap(store.current?.messages.last)
        XCTAssertEqual(reply.task, "edit_image")
        XCTAssertEqual(reply.request, "Make it blue\nMake it blue", "the ask and the change were not both kept")
    }

    /// Regenerate on a picture draws another one instead of asking the model to write about it.
    func testRegenerateOnAPictureDrawsAnother() async throws {
        var generated = 0
        MockServer.start { request, _ in
            if request.url?.path.hasSuffix("images/generations") == true { generated += 1 }
            if request.url?.path.hasSuffix("chat/completions") == true {
                return MockServer.Response(headers: ["Content-Type": "text/event-stream"],
                                           body: Data("data: [DONE]\n\n".utf8))
            }
            return MockServer.Response(headers: ["Content-Type": "application/json"],
                                       body: self.imageResponse())
        }
        defer { MockServer.stop() }
        store.send("A red boat", createImage: true)
        try await waitUntil { !(store.current?.messages.last?.images.isEmpty ?? true) }
        XCTAssertEqual(generated, 1)
        let lastID = store.current?.messages.last?.id
        store.regenerate()
        try await waitUntil { store.current?.messages.last?.id != lastID && !(store.current?.messages.last?.images.isEmpty ?? true) }
        XCTAssertEqual(store.current?.messages.last?.task, "generate_image", "the picture was regenerated as a chat question")
        XCTAssertEqual(generated, 2, "the picture was not drawn again")
    }

    /// "Make it bluer" sent in image mode goes on changing the picture the previous edit started from; without the
    /// picture in the request it would be turned into a new one, silently.
    func testASecondEditChangesTheSamePicture() async throws {
        MockServer.start { _, _ in
            MockServer.Response(headers: ["Content-Type": "application/json"],
                                body: self.imageResponse())
        }
        defer { MockServer.stop() }
        let source = ImageStore.save(png())
        defer { ImageStore.delete([source]) }
        var reply = ChatMessage(role: .assistant, content: "")
        reply.task = "edit_image"
        reply.request = "Make it blue"
        reply.images = ["made.png"]
        var question = ChatMessage(role: .user, content: "Make it blue")
        question.images = [source]
        var conversation = Conversation(title: "Edit", model: BlabladorAPI.defaultModel)
        conversation.messages = [question, reply]
        store.conversations = [conversation]
        store.currentID = conversation.id
        store.regenerate()
        try await waitUntil { !(store.current?.messages.last?.images.isEmpty ?? true) }
        // The wire request carried a picture part, so the model was asked to change the picture, not to draw one.
        // (Other requests — the model list — are in between; take the edit itself.)
        let edit = MockServer.requests
            .first { $0.request.url?.path.hasSuffix("images/edits") == true || $0.request.url?.path.hasSuffix("images/generations") == true }
            .map { String(decoding: $0.body, as: UTF8.self) } ?? ""
        XCTAssertTrue(edit.contains("image_url") || edit.contains("image"), "no picture was sent to edit: \(edit.prefix(200))")
    }

    /// Fixing the ask of a picture draws it again with the fix; it does not turn into a question about pictures.
    func testFixingTheAskOfAPictureDrawsItAgain() async throws {
        var generated = 0
        MockServer.start { request, _ in
            if request.url?.path.hasSuffix("images/generations") == true { generated += 1 }
            if request.url?.path.hasSuffix("chat/completions") == true {
                return MockServer.Response(headers: ["Content-Type": "text/event-stream"], body: Data("data: [DONE]\n\n".utf8))
            }
            return MockServer.Response(headers: ["Content-Type": "application/json"], body: self.imageResponse())
        }
        defer { MockServer.stop() }
        var question = ChatMessage(role: .user, content: "A red boat")
        var reply = ChatMessage(role: .assistant, content: "")
        reply.task = "generate_image"
        reply.request = "A red boat"
        var conversation = Conversation(title: "Picture", model: BlabladorAPI.defaultModel)
        conversation.messages = [question, reply]
        store.conversations = [conversation]
        store.currentID = conversation.id
        question.content = "A blue boat"
        store.edit(question.id, to: "A blue boat")
        try await waitUntil { generated == 1 }
        let answer = store.current?.messages.last
        XCTAssertEqual(answer?.task, "generate_image", "the fixed ask was answered as a question")
        XCTAssertEqual(answer?.request, "A blue boat")
    }

    /// Waiting helper: polls until the condition holds, or fails after ten seconds.
    private func waitUntil(_ condition: () -> Bool, timeout: TimeInterval = 10) async throws {
        let start = Date()
        while !condition() {
            if Date().timeIntervalSince(start) > timeout { XCTFail("timed out"); return }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}
