import XCTest
@testable import BlabladorCore

@MainActor
final class IncomingLinkTests: XCTestCase {
    func testAskLinkFillsTheComposerAndNeverSends() {
        let siri = SiriCommandCenter.shared
        siri.consumePendingCommand()
        _ = siri.claimShare()
        siri.open(URL(string: "blablador://ask?q=What%20is%20JUPITER%3F")!)
        XCTAssertNil(siri.pendingCommand, "a link must never send a prompt")
        let share = siri.claimShare()
        XCTAssertEqual(share?.text, "What is JUPITER?")
        XCTAssertEqual(share?.locked, true, "text from a link starts the chat memory-locked")
    }

    func testNewLinkFillsTheComposerUnlocked() {
        let siri = SiriCommandCenter.shared
        _ = siri.claimShare()
        siri.open(URL(string: "blablador://new?text=Hello")!)
        let share = siri.claimShare()
        XCTAssertEqual(share?.text, "Hello")
        XCTAssertEqual(share?.locked, false)
    }

    func testTalkLinkOpensVoiceModeWithoutQuestion() {
        let siri = SiriCommandCenter.shared
        VoiceConversation.firstQuestion = "keep me"
        var posted: AnyObject?
        var saw = false
        let token = NotificationCenter.default.addObserver(forName: VoiceConversation.open, object: nil, queue: nil) { note in
            saw = true
            posted = note.object as AnyObject?
        }
        defer { NotificationCenter.default.removeObserver(token) }
        siri.open(URL(string: "blablador://talk?q=Read%20my%20calendar")!)
        XCTAssertTrue(saw)
        XCTAssertNil(posted, "a link must not hand a question to voice mode")
        XCTAssertEqual(VoiceConversation.firstQuestion, "keep me")
        VoiceConversation.firstQuestion = nil
    }
}
