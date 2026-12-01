import XCTest
@testable import BlabladorCore

@MainActor
final class KeyHandoffTests: XCTestCase {
    override func tearDown() {
        MockServer.stop()
        super.tearDown()
    }

    func testStartBodyCarriesTheNameDescriptionDaysAndReturnURL() {
        let date = Date(timeIntervalSince1970: 1_796_083_200)  // 2026-12-01 UTC
        let body = KeyHandoff.startBody(name: "Blablador for iPhone (iPhone)", date: date, returnURL: KeyHandoff.returnURL).json
        XCTAssertEqual(body["name"] as? String, "Blablador for iPhone (iPhone)")
        XCTAssertEqual(body["description"] as? String, "API key for Blablador for iPhone (iPhone), made 2026-12-01")
        XCTAssertEqual(body["days"] as? Int, 365)
        XCTAssertEqual(body["return_url"] as? String, "blablador://key")
        XCTAssertNil(KeyHandoff.startBody(name: "x", returnURL: nil).json["return_url"])
        XCTAssertEqual(KeyHandoff.pollBody("abc").json["request_id"] as? String, "abc")
    }

    func testNamesCarryTheDevice() {
        XCTAssertEqual(BlabladorAPI.keyName(platform: "Mac", device: "Lab Mac"), "Blablador for Mac (Lab Mac)")
        XCTAssertEqual(BlabladorAPI.keyName(platform: "iPhone", device: "iPhone"), "Blablador for iPhone (iPhone)")
        XCTAssertEqual(BlabladorAPI.keyName(platform: "iPad", device: " "), "Blablador for iPad")
    }

    func testParsesStartAndPollAnswers() {
        let started = KeyHandoff.parseStarted(status: 201, data: Data(#"{"request_id":"r","user_code":"wdjbmjht","approve_url":"https://t/k/WDJB-MJHT","expires_in":600,"interval":2}"#.utf8))
        XCTAssertEqual(started?.userCode, "WDJB-MJHT")
        XCTAssertEqual(started?.interval, 2)
        XCTAssertNil(KeyHandoff.parseStarted(status: 404, data: Data("Not Found".utf8)))
        XCTAssertNil(KeyHandoff.parseStarted(status: 201, data: Data(#"{"request_id":"r","user_code":"A","approve_url":"javascript:x"}"#.utf8)))
        XCTAssertEqual(KeyHandoff.parsePoll(status: 200, data: Data(#"{"status":"pending"}"#.utf8)), .pending)
        XCTAssertEqual(KeyHandoff.parsePoll(status: 200, data: Data(#"{"status":"approved","token":"blablador-k"}"#.utf8)), .approved(token: "blablador-k"))
        XCTAssertEqual(KeyHandoff.parsePoll(status: 200, data: Data(#"{"status":"approved"}"#.utf8)), .failed)
        XCTAssertEqual(KeyHandoff.parsePoll(status: 200, data: Data(#"{"status":"denied"}"#.utf8)), .denied)
        XCTAssertEqual(KeyHandoff.parsePoll(status: 200, data: Data(#"{"status":"expired"}"#.utf8)), .expired)
        XCTAssertEqual(KeyHandoff.parsePoll(status: 429, data: Data()), .slowDown)
        XCTAssertEqual(KeyHandoff.parsePoll(status: 502, data: Data()), .failed)
        XCTAssertEqual(KeyHandoff.nextInterval(2, after: .slowDown), 4)
        XCTAssertEqual(KeyHandoff.nextInterval(40, after: .slowDown), 60)
        XCTAssertEqual(KeyHandoff.nextInterval(2, after: .pending), 2)
        XCTAssertEqual(KeyHandoff.formatUserCode("ABCD-EFGH"), "ABCD-EFGH")
    }

    /// pending, 429, approved: the key is handed to the same save as a pasted one, and the setup closes.
    func testApprovedKeyIsSavedAndTheSetupCloses() async throws {
        var polls = [(200, #"{"status":"pending"}"#), (429, ""), (200, #"{"status":"approved","token":"blablador-new"}"#)]
        MockServer.start { request, _ in
            if request.url!.path.hasSuffix("/poll") {
                let (status, body) = polls.removeFirst()
                return .init(status: status, body: Data(body.utf8))
            }
            return .init(status: 201, body: Data(#"{"request_id":"secret","user_code":"WDJB-MJHT","approve_url":"https://t/key-requests/WDJB-MJHT","expires_in":600,"interval":1}"#.utf8))
        }
        let requester = KeyRequester()
        requester.base = "https://token.test"
        requester.unit = 0.01
        var opened: [URL] = []
        requester.openURL = { opened.append($0) }
        var saved: String?
        var settingsOpen = true
        requester.start(name: "Blablador for Mac (Lab)", returnURL: nil) { token in
            saved = token
            settingsOpen = KeyHandoff.settingsStaysOpen(openedForMissingKey: true)
        }
        for _ in 0..<300 where requester.state != .saved { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertEqual(requester.state, .saved)
        XCTAssertEqual(saved, "blablador-new")
        XCTAssertFalse(settingsOpen)
        XCTAssertTrue(KeyHandoff.settingsStaysOpen(openedForMissingKey: false))
        XCTAssertEqual(opened.map(\.absoluteString), ["https://t/key-requests/WDJB-MJHT"])
        XCTAssertEqual(MockServer.requests.first?.body.json["name"] as? String, "Blablador for Mac (Lab)")
        XCTAssertEqual(MockServer.requests.last?.body.json["request_id"] as? String, "secret")
        XCTAssertEqual(MockServer.requests.count, 4)
    }

    func testDeniedOffersTryAgain() async throws {
        MockServer.start { request, _ in
            request.url!.path.hasSuffix("/poll")
                ? .init(status: 200, body: Data(#"{"status":"denied"}"#.utf8))
                : .init(status: 201, body: Data(#"{"request_id":"r","user_code":"AAAABBBB","approve_url":"https://t/k","interval":1}"#.utf8))
        }
        let requester = KeyRequester()
        requester.base = "https://token.test"
        requester.unit = 0.01
        requester.openURL = { _ in }
        requester.start(name: "x", returnURL: nil) { _ in XCTFail("no key") }
        for _ in 0..<300 { if case .ended = requester.state { break }; try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertEqual(requester.state, .ended("The request was denied in the browser."))
    }

    /// An older token generator answers 404: the prefilled form opens, as before the hand-off.
    func testAnOlderTokenGeneratorFallsBackToThePrefilledForm() async throws {
        MockServer.start { _, _ in .init(status: 404, body: Data("Not Found".utf8)) }
        let requester = KeyRequester()
        requester.base = "https://token.test"
        var opened: [URL] = []
        requester.openURL = { opened.append($0) }
        requester.start(name: "Blablador for Mac (Lab)", returnURL: nil) { _ in XCTFail("no key") }
        for _ in 0..<300 where opened.isEmpty { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertEqual(requester.state, .idle)
        XCTAssertTrue(opened.first?.absoluteString.hasPrefix("https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20for%20Mac%20%28Lab%29") == true, "\(opened)")
    }
}
