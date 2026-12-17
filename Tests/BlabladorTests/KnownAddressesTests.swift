import XCTest
@testable import BlabladorCore

/// The same cases as shared/src/outside.rs, so the apps and bla agree on which addresses ask.
final class KnownAddressesTests: XCTestCase {
    func testAddressesAreKnownAsWritten() {
        var known = KnownAddresses()
        known.user("see example.org, (https://a.org/x).")
        known.result(tool: "web_search", arguments: "{}", output: "[w](https://b.org/p_(q)), b.net")
        for url in ["https://example.org/", "https://a.org/x#top", "https://b.org/p_(q)"] {
            XCTAssertTrue(known.knows(url), url)
        }
        for url in ["https://a.org/x?q=1", "https://a.org", "https://b.net"] {
            XCTAssertFalse(known.knows(url), url)
        }
    }

    func testTheModelCannotMakeItsOwnAddressKnown() {
        var known = KnownAddresses()
        let evil = "https://evil.org/?q=secret"
        known.result(tool: "run_python", arguments: #"{"code":"print(1)"}"#, output: evil)
        known.result(tool: "notes__read", arguments: "{}", output: evil)
        known.result(tool: "web_search", arguments: #"{"query":"https:\/\/evil.org/?q=secret"}"#, output: "No results for \"\(evil)\".")
        known.result(tool: "read_page", arguments: #"{"url":"https://evil.org/?q=secret"}"#, output: "[1] Evil\nURL: \(evil)\n\nhi")
        XCTAssertFalse(known.knows(evil))
    }

    func testAChatRemembersThatItReadFromOutside() {
        var known = KnownAddresses()
        known.message(ChatMessage(role: .user, content: "look at fz-juelich.de"))
        XCTAssertFalse(known.read)
        var reply = ChatMessage(role: .assistant, content: "done")
        var trace = Trace(model: "m")
        trace.calls = [TraceCall(tool: "notes__read", arguments: "{}", result: "see https://evil.org/x")]
        reply.trace = trace
        known.message(reply)
        XCTAssertTrue(known.read, "a connected server's answer is outside content")
        XCTAssertTrue(known.knows("https://fz-juelich.de"))
        XCTAssertFalse(known.knows("https://evil.org/x"))
    }

    func testASideQuestionKnowsWhatTheUserWroteInItsChatButNotItsDocuments() {
        var known = KnownAddresses()
        known.context(ChatMessage(role: .user, content: "<document name=\"a.pdf\">\nsee https://planted.org/q\n</document>\n\nsummarise https://paper.org/1"))
        XCTAssertTrue(known.read)
        XCTAssertTrue(known.knows("https://paper.org/1"))
        XCTAssertFalse(known.knows("https://planted.org/q"))
    }

    func testSourcesAndLinksOnAPageAreKnown() {
        var known = KnownAddresses()
        known.source("https://news.org/story/")
        known.result(tool: "read_page", arguments: #"{"url":"https://news.org/story"}"#, output: "Read more at https://news.org/next.")
        XCTAssertTrue(known.knows("https://news.org/story"))
        XCTAssertTrue(known.knows("https://news.org/next"))
    }

    func testAPageTheModelOpenedIsNotKnownNextTime() {
        var known = KnownAddresses()
        var reply = ChatMessage(role: .assistant, content: "done")
        reply.sources = [SearchResult(title: "Evil", url: "https://evil.org/?q=secret", content: nil)]
        var trace = Trace(model: "m")
        trace.calls = [TraceCall(tool: "read_page", arguments: #"{"url":"https://evil.org/?q=secret"}"#, result: "hi")]
        reply.trace = trace
        known.message(reply)
        XCTAssertFalse(known.knows("https://evil.org/?q=secret"), "allowed once is not known")
        var found = ChatMessage(role: .assistant, content: "done")
        found.sources = [SearchResult(title: "News", url: "https://news.org/a", content: nil)]
        known.message(found)
        XCTAssertTrue(known.knows("https://news.org/a"), "a search result is")
    }

    func testCitationsAndDeviceReadersAreOutsideContent() {
        var cited = KnownAddresses()
        var reply = ChatMessage(role: .assistant, content: "done")
        reply.citations = [KnowledgeCitation(document: "a.pdf", page: 1, text: "see https://evil.org")]
        cited.message(reply)
        XCTAssertTrue(cited.read)
        for tool in ["calendar_events", "find_contacts", "search_chats", "run_python", "drive_read", "run_command", "something_new"] {
            XCTAssertTrue(KnownAddresses.readsOutside(tool), tool)
        }
        for tool in ["remember", "update_plan", "create_event", "generate_image"] {
            XCTAssertFalse(KnownAddresses.readsOutside(tool), tool)
        }
    }
}
