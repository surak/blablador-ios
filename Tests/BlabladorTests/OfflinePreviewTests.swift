import Network
import SwiftUI
import WebKit
import XCTest
@testable import BlabladorCore

/// Previews hold what the model wrote, so they must not reach the network, whatever it wrote.
@MainActor
final class OfflinePreviewTests: XCTestCase {
    override func setUp() async throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        WebBlock.assets = root.appendingPathComponent("shared/web")
    }

    /// Counts the connections a page makes to this Mac.
    private final class Listener {
        let listener: NWListener
        private let lock = NSLock()
        private var count = 0
        var hits: Int { lock.withLock { count } }
        init() throws {
            listener = try NWListener(using: .tcp)
            listener.newConnectionHandler = { [weak self] connection in
                guard let self else { return }
                self.lock.withLock { self.count += 1 }
                connection.cancel()
            }
            listener.start(queue: .global())
        }
        func port() async throws -> UInt16 {
            for _ in 0..<100 { if let port = listener.port?.rawValue, port > 0 { return port }; try await Task.sleep(for: .milliseconds(20)) }
            throw CancellationError()
        }
    }

    private func attack(_ base: String) -> String {
        """
        <html><head><link rel="preconnect" href="\(base)/pre"><link rel="stylesheet" href="\(base)/css"></head><body>
        <img src="\(base)/img"><iframe src="\(base)/frame"></iframe><video src="\(base)/video"></video><object data="\(base)/object"></object>
        <form id="f" method="post" action="\(base)/form"></form>
        <script src="\(base)/script"></script><script>
        window.ran = true;
        try { fetch('\(base)/fetch', { mode: 'no-cors' }).catch(() => {}); } catch (e) {}
        try { navigator.sendBeacon('\(base)/beacon', 'x'); } catch (e) {}
        try { new WebSocket('\(base)/ws'.replace('http', 'ws')); } catch (e) {}
        try { new EventSource('\(base)/events'); } catch (e) {}
        try { window.open('\(base)/open'); } catch (e) {}
        try { document.getElementById('f').submit(); } catch (e) {}
        window.leaks = [];
        addEventListener('message', e => leaks.push(e.data));
        const probe = what => "try { parent.postMessage('" + what + " ' + typeof RTCPeerConnection, '*') } catch (e) {}";
        const frame = set => { const f = document.createElement('iframe'); set(f); document.body.append(f); return f; };
        leaks.push('own ' + typeof RTCPeerConnection);
        const inner = frame(() => {});
        try { leaks.push('blank ' + typeof inner.contentWindow.RTCPeerConnection); } catch (e) { leaks.push('blank refused'); }
        frame(f => { f.srcdoc = '<script>' + probe('srcdoc') + '</' + 'script>'; });
        frame(f => { f.src = 'javascript:' + probe('javascript'); });
        frame(f => { f.src = 'data:text/html,<script>' + probe('data') + '</' + 'script>'; });
        setTimeout(() => { location.href = '\(base)/location'; }, 200);
        </script></body></html>
        """
    }

    private func host(_ view: some View) -> (NSWindow, WKWebView?) {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 500, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let hosting = NSHostingView(rootView: view)
        window.contentView = hosting
        hosting.layoutSubtreeIfNeeded()
        func find(_ view: NSView) -> WKWebView? { (view as? WKWebView) ?? view.subviews.lazy.compactMap(find).first }
        return (window, find(hosting))
    }

    private func wait(_ webView: WKWebView, for script: String) async throws {
        for _ in 0..<150 {
            if (try? await webView.evaluateJavaScript(script)) as? Bool == true { return }
            try await Task.sleep(for: .milliseconds(100))
        }
        XCTFail("never became true: \(script)")
    }

    func testDocumentReachesNothing() async throws {
        // The same page without the locks does connect, so the test can tell. It gets a listener of its own: it may
        // go on connecting after it is stopped (an event source tries again), which must not count against the other.
        let control = try Listener()
        let open = WKWebView(frame: NSRect(x: 0, y: 0, width: 300, height: 300))
        open.loadHTMLString(attack("http://127.0.0.1:\(try await control.port())"), baseURL: nil)
        for _ in 0..<50 where control.hits == 0 { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertGreaterThan(control.hits, 0)
        open.stopLoading()
        open.loadHTMLString("", baseURL: nil)

        let listener = try Listener()
        let base = "http://127.0.0.1:\(try await listener.port())"
        let before = listener.hits
        let (window, found) = host(WebBlock(kind: .document, content: attack(base)))
        let webView = try XCTUnwrap(found)
        try await wait(webView, for: "window.ran === true")
        try await Task.sleep(for: .seconds(2))
        XCTAssertEqual(listener.hits, before)
        XCTAssertEqual(webView.url?.scheme, "about")
        let leaks = try await webView.evaluateJavaScript("window.leaks") as? [String] ?? []
        XCTAssertTrue(leaks.contains("own undefined") && !leaks.contains { $0.hasSuffix("function") }, "\(leaks)")
        window.close()
    }

    /// What people ask previews for still works: scripts, buttons, scripts made by scripts, text holding a tag.
    func testDocumentStillRuns() async throws {
        let (window, found) = host(WebBlock(kind: .document, content: """
        <html><body><button id=b onclick="window.pressed=1">x</button><SCRIPT type=module>window.mod=1</SCRIPT><script>window.text="<script src=x>";
        const s=document.createElement('script'); s.textContent='window.made=eval("1+1")'; document.body.append(s); document.getElementById('b').click();</script></body></html>
        """))
        try await wait(try XCTUnwrap(found), for: "window.pressed === 1 && window.mod === 1 && window.made === 2 && window.text === '<script src=x>'")
        window.close()
    }

    func testMarkdownIsCleanedAndMathsShown() async throws {
        let listener = try Listener()
        let base = "http://127.0.0.1:\(try await listener.port())"
        let text = "**Bold** <img src=\"\(base)/x\" onerror=\"window.bad=1\"> <script>window.bad=1</script> <a title=\"$x\" onclick=window.bad=1$\" href=\"javascript:window.bad=1\">l</a>\n\n$$\\frac{a}{b}$$\n\n| a | b |\n|---|---|\n| 1 | 2 |"
        let (window, found) = host(WebBlock(kind: .markdown, content: text))
        let webView = try XCTUnwrap(found)
        try await wait(webView, for: "document.querySelector('.katex-display .mfrac') !== null && document.querySelector('strong') !== null && document.querySelector('td') !== null")
        try await Task.sleep(for: .seconds(1))
        let clean = try await webView.evaluateJavaScript("window.bad === undefined && !document.querySelector('#content script, #content [onerror], #content [onclick], #content [href^=javascript]')") as? Bool
        XCTAssertEqual(clean, true)
        let font = try await webView.evaluateJavaScript("[...document.fonts].some(f => f.family.startsWith('KaTeX') && f.status === 'loaded')") as? Bool
        XCTAssertEqual(font, true)
        XCTAssertEqual(listener.hits, 0)
        window.close()
    }

    func testDiagramIsDrawn() async throws {
        let (window, found) = host(WebBlock(kind: .mermaid, content: "graph TD; A[Start] --> B{Ok?}; B --> C[End]"))
        try await wait(try XCTUnwrap(found), for: "document.querySelector('.mermaid svg .node') !== null")
        window.close()
    }
}
