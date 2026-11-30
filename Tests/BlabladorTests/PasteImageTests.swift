import XCTest
@testable import BlabladorCore

/// A pasted or dropped picture must reach the API as `image_url`, not as nothing at all.
@MainActor
final class PasteImageTests: XCTestCase {
    /// A tiny but real PNG.
    override func setUp() {
        // A Keychain entry of its own, so the app's own key is never touched.
        EncryptedStorage.keychainService = "de.fz-juelich.blablador.tests"
    }

    private func png() -> Data {
        let base64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP8z8DAwMDAxMDAwMAAAA4AAf8kd2Q7AAAAAElFTkSuQmCC"
        return Data(base64Encoded: base64)!
    }

    /// The message the API is sent for an image attached to a user's question.
    func testAnAttachedImageIsSentAsAnImagePart() throws {
        let name = ImageStore.save(png())
        defer { ImageStore.delete([name]) }
        XCTAssertNotNil(ImageStore.data(for: name), "the picture was not saved where wireMessage looks for it")

        var conversation = Conversation(title: "Pictures", model: BlabladorAPI.defaultModel)
        var question = ChatMessage(role: .user, content: "What is this?")
        question.images = [name]
        conversation.messages = [question]

        let wire = ChatStore.history(system: "You are Blablador.", conversation)
        let user = try XCTUnwrap(wire.first { $0["role"] as? String == "user" })
        let parts = try XCTUnwrap(user["content"] as? [[String: Any]], "the question was sent as plain text, without the picture")
        let image = try XCTUnwrap(parts.first { $0["type"] as? String == "image_url" })
        let url = try XCTUnwrap((image["image_url"] as? [String: Any])?["url"] as? String)
        XCTAssertTrue(url.hasPrefix("data:image/jpeg;base64,"), "not a JPEG data URL: \(url.prefix(40))")
        XCTAssertGreaterThan(url.count, 100, "the picture travelled empty")
    }

    /// The bytes a paste produces are a JPEG, whatever the clipboard's format was: `pasteImage` and `addFiles`
    /// both re-encode to JPEG so uploads stay small. A picture that isn't one would be saved as `.jpg` and then
    /// dropped by `ImageStore.jpeg(from:)`, so no attachment would be sent.
    func testAPastedPictureSurvivesEncoding() throws {
        let jpeg = try XCTUnwrap(ImageStore.jpeg(from: png(), maxPixelSize: 2048, quality: 0.9))
        XCTAssertEqual([UInt8](jpeg.prefix(2)), [0xFF, 0xD8], "not a JPEG")
        XCTAssertNotNil(ImageStore.jpeg(from: jpeg), "a JPEG from the clipboard could not be read back")
    }
}

#if os(macOS)
/// What counts as something to attach, seen from the clipboard that caused the bug: a picture with a plain-text
/// fallback next to it (a web page, Preview, most apps) was refused, so ⌘V pasted only that text and the picture
/// was lost without a word.
@MainActor
final class PasteRequestTests: XCTestCase {
    override func tearDown() {
        NSPasteboard.general.clearContents()
    }

    private func png() -> Data {
        Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP8z8DAwMDAxMDAwMAAAA4AAf8kd2Q7AAAAAElFTkSuQmCC")!
    }

    func testAnImageWithTextBesideItIsStillAnAttachment() throws {
        let image = try XCTUnwrap(NSImage(data: png()))
        let board = NSPasteboard.general
        board.clearContents()
        board.writeObjects([image, "text copied with the picture" as NSString])
        XCTAssertNotNil(board.data(forType: .string), "the clipboard no longer has text, so this proves nothing")
        XCTAssertTrue(PasteRequest.clipboardHasAttachment, "a copied picture was ignored because text came with it")
    }

    func testPlainTextIsNotAnAttachment() {
        let board = NSPasteboard.general
        board.clearContents()
        board.setString("just words", forType: .string)
        XCTAssertFalse(PasteRequest.clipboardHasAttachment)
    }

    func testACopiedImageFileIsAnAttachment() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("blablador-paste-test.png")
        try png().write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }
        let board = NSPasteboard.general
        board.clearContents()
        board.writeObjects([url as NSURL])
        XCTAssertTrue(PasteRequest.clipboardHasAttachment)
    }
}
#endif
