import XCTest
@testable import BlabladorCore

/// The name in the greeting comes from the Blablador Token Generator, or Helmholtz Codebase for older keys. It must survive a lookup that fails — offline, a
/// Codebase outage, a key not accepted yet — or the greeting loses the name until the app is reinstalled.
@MainActor
final class GreetingNameTests: XCTestCase {
    /// The stored value itself: restoring through `BlabladorAPI.endpoint` would leave the default saved in the
    /// test runner's defaults when none was set.
    private var savedEndpoint: String?

    override func setUp() {
        super.setUp()
        savedEndpoint = UserDefaults.standard.string(forKey: "apiEndpoint")
    }

    override func tearDown() {
        if let savedEndpoint { UserDefaults.standard.set(savedEndpoint, forKey: "apiEndpoint") } else { UserDefaults.standard.removeObject(forKey: "apiEndpoint") }
        MockServer.stop()
        super.tearDown()
    }

    private func store(key: String, name: String) -> ChatStore {
        let store = ChatStore()
        store.apiKey = key
        store.userName = name
        return store
    }

    /// Codebase is unreachable: the name found earlier stays.
    func testAFailedLookupKeepsTheName() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "glpat-test", name: "Alexandre Strube")
        MockServer.start { _, _ in MockServer.Response(status: 503, body: Data("down".utf8)) }

        await store.loadUserName()

        XCTAssertEqual(store.userName, "Alexandre Strube")
    }

    /// Codebase still answers, so the name is refreshed — a renamed user gets the new name.
    func testASuccessfulLookupUpdatesTheName() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "glpat-test", name: "Alexandre Strube")
        MockServer.start { _, _ in MockServer.Response(body: Data(#"{"name":"A. Strube"}"#.utf8)) }

        await store.loadUserName()

        XCTAssertEqual(store.userName, "A. Strube")
    }

    /// A token generator key: the name comes from its `/api/v1/user`, sent as a bearer token; Codebase isn't asked.
    func testTheTokenGeneratorNameComesFirst() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "blablador-test", name: "")
        MockServer.start { request, _ in
            if request.url?.host == "token.blablador.fz-juelich.de" {
                XCTAssertEqual(request.url?.path, "/api/v1/user")
                XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer blablador-test")
                return MockServer.Response(body: Data(#"{"user":{"name":"Ada Lovelace","email":"ada@example.org"}}"#.utf8))
            }
            return MockServer.Response(body: Data(#"{"name":"From Codebase"}"#.utf8))
        }

        await store.loadUserName()

        XCTAssertEqual(store.userName, "Ada Lovelace")
    }

    /// An older Codebase key: the token generator refuses it, Codebase answers.
    func testAnOldKeyFallsBackToCodebase() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "glpat-test", name: "")
        MockServer.start { request, _ in
            if request.url?.host == "token.blablador.fz-juelich.de" { return MockServer.Response(status: 401, body: Data("{}".utf8)) }
            return MockServer.Response(body: Data(#"{"name":"Grace Hopper"}"#.utf8))
        }

        await store.loadUserName()

        XCTAssertEqual(store.userName, "Grace Hopper")
    }

    func testTokenUserNameParsing() {
        XCTAssertEqual(BlabladorAPI.tokenUserName(Data(#"{"user":{"name":" Ada "}}"#.utf8)), "Ada")
        XCTAssertNil(BlabladorAPI.tokenUserName(Data(#"{"user":{"name":""}}"#.utf8)))
        XCTAssertNil(BlabladorAPI.tokenUserName(Data(#"{"user":{"email":"a@b"}}"#.utf8)))
        XCTAssertNil(BlabladorAPI.tokenUserName(Data(#"{"name":"x"}"#.utf8)))
    }

    func testNewKeyURL() {
        let date = Date(timeIntervalSince1970: 1_796_083_200)  // 2026-12-01 UTC
        let url = BlabladorAPI.newKeyURL(name: "Blablador for Mac", date: date)
        XCTAssertEqual(url.absoluteString, "https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20for%20Mac"
            + "&description=API%20key%20for%20Blablador%20for%20Mac%2C%20made%202026-12-01&days=365")
#if os(macOS)
        XCTAssertTrue(BlabladorAPI.keyName.hasPrefix("Blablador for Mac"))
#endif
    }

    /// An answer without a name does not blank the greeting either.
    func testAnEmptyAnswerKeepsTheName() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "glpat-test", name: "Alexandre Strube")
        MockServer.start { _, _ in MockServer.Response(body: Data(#"{"name":"   "}"#.utf8)) }

        await store.loadUserName()

        XCTAssertEqual(store.userName, "Alexandre Strube")
    }

    /// The name belongs to Blablador's Codebase: another endpoint has no name to show, so the old one goes.
    func testAnotherEndpointClearsTheName() async {
        BlabladorAPI.endpoint = "https://example.org/v1"
        let store = store(key: "sk-test", name: "Alexandre Strube")

        await store.loadUserName()

        XCTAssertEqual(store.userName, "")
    }

    /// No key, no name to look up, and nothing written over what is there.
    func testNoKeyKeepsTheName() async {
        BlabladorAPI.endpoint = BlabladorAPI.defaultEndpoint
        let store = store(key: "", name: "Alexandre Strube")

        await store.loadUserName()

        XCTAssertEqual(store.userName, "Alexandre Strube")
    }
}
