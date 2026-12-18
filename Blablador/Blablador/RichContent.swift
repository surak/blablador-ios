import Network
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// What a web block shows.
enum WebBlockKind: Equatable {
    /// Markdown with inline or display maths (marked + KaTeX).
    case markdown
    /// A Mermaid diagram.
    case mermaid
    /// A complete HTML or SVG document written by the model.
    case document
}

/// Maths, diagrams and HTML previews in a web view sized to its content. Content changes are pushed in with
/// JavaScript, so streaming text doesn't reload the page. The model writes what is shown, so nothing here reaches the
/// network: the libraries come with the app (shared/web), and links open in the browser, only http(s) and mailto.
struct WebBlock: View {
    let kind: WebBlockKind
    let content: String
    var fixedHeight: CGFloat?
    @Environment(\.textScale) private var textScale
    @State private var height: CGFloat = 40
    @State private var asked: URL?

    var body: some View {
        WebBlockView(kind: kind, content: content, fontSize: 15 * textScale, height: $height, asked: $asked)
            .frame(height: fixedHeight ?? max(height, 24))
            .alert("Open this address in the browser?", isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }), presenting: asked) { url in
                Button("Open") { SafeLinks.open(url) }
                Button("Cancel", role: .cancel) {}
            } message: { Text($0.absoluteString.prefix(1_000)) }
    }

    /// shared/web, copied into the app.
    static var assets = Bundle.main.resourceURL?.appendingPathComponent("web")

    static func asset(_ name: String) -> String {
        assets.flatMap { try? String(contentsOf: $0.appendingPathComponent(name), encoding: .utf8) } ?? ""
    }

    static func page(kind: WebBlockKind, fontSize: CGFloat) -> String {
        let nonce = UUID().uuidString
        let libraries = kind == .mermaid ? ["mermaid.min.js"] : ["katex.min.js", "auto-render.min.js", "marked.min.js", "purify.min.js"]
        var scripts = libraries.map { "<script nonce=\"\(nonce)\">\(asset($0))</script>" }.joined(separator: "\n")
        if kind == .markdown { scripts = "<style>\(asset("katex.min.css"))</style>\n" + scripts }
        return [("%NONCE%", nonce), ("%SCHEME%", "light dark"), ("%FONT%", "\(Int(fontSize))"), ("%COLOR%", "CanvasText"), ("%LINK%", "#8b5cf6"), ("%SCRIPTS%", scripts)]
            .reduce(asset("webblock.html")) { $0.replacingOccurrences(of: $1.0, with: $1.1) }
    }

    /// The model's document behind the policy that keeps it offline. Without the policy nothing is shown. Its scripts are
    /// marked as the ones that may run, so a `javascript:` address can't: in a frame that would start with a clean window.
    static func document(_ content: String) -> String {
        let policy = asset("document.html")
        let nonce = UUID().uuidString
        return policy.isEmpty ? "" : policy.replacingOccurrences(of: "%NONCE%", with: nonce)
            + ScriptTags.mark(content, nonce: nonce)
    }
}

/// Marks the script elements of a page with a nonce: only real start tags, as a browser reads them, so "<script" in a
/// comment, an attribute or the text of a script, style or textarea stays as it was. The same on Android.
enum ScriptTags {
    private static let raw: Set<String> = ["script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript"]

    static func mark(_ html: String, nonce: String) -> String {
        let s = Array(html.unicodeScalars)
        var out = String.UnicodeScalarView()
        var i = 0
        func starts(_ text: String, at at: Int) -> Bool {
            let t = Array(text.unicodeScalars)
            guard at + t.count <= s.count else { return false }
            return (0..<t.count).allSatisfy { String(s[at + $0]).lowercased() == String(t[$0]) }
        }
        func find(_ text: String, from: Int) -> Int? {
            var j = from
            while j < s.count { if starts(text, at: j) { return j }; j += 1 }
            return nil
        }
        while i < s.count {
            if starts("<!--", at: i) {
                let end = find("-->", from: i + 4).map { $0 + 3 } ?? s.count
                out.append(contentsOf: s[i..<end]); i = end; continue
            }
            guard s[i] == "<", i + 1 < s.count, CharacterSet.letters.contains(s[i + 1]) else { out.append(s[i]); i += 1; continue }
            var j = i + 1
            while j < s.count, CharacterSet.alphanumerics.contains(s[j]) || s[j] == "-" { j += 1 }
            let name = String(String.UnicodeScalarView(s[(i + 1)..<j])).lowercased()
            // The end of the tag, past quoted attribute values.
            var k = j
            var quote: Unicode.Scalar?
            while k < s.count {
                if let q = quote { if s[k] == q { quote = nil } } else if s[k] == "\"" || s[k] == "'" { quote = s[k] } else if s[k] == ">" { break }
                k += 1
            }
            let end = min(k + 1, s.count)
            out.append(contentsOf: s[i..<j])
            if name == "script" { out.append(contentsOf: " nonce=\"\(nonce)\"".unicodeScalars) }
            out.append(contentsOf: s[j..<end])
            i = end
            if raw.contains(name) {
                // Only a real end tag ends it: </script followed by a space, / or >, not </scriptx.
                var close = s.count
                var from = i
                while let at = find("</" + name, from: from) {
                    let next = at + 2 + name.unicodeScalars.count
                    if next >= s.count || CharacterSet.whitespacesAndNewlines.contains(s[next]) || s[next] == "/" || s[next] == ">" { close = at; break }
                    from = at + 1
                }
                out.append(contentsOf: s[i..<close]); i = close
            }
        }
        return String(out)
    }
}

/// Blocks every network load of a web view; a second lock beside the page's own policy.
@MainActor
enum OfflineRules {
    private static let json = """
    [{"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
     {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}},
     {"trigger": {"url-filter": "^blob:"}, "action": {"type": "ignore-previous-rules"}}]
    """
    private static var compiled: WKContentRuleList?

    static func list() async throws -> WKContentRuleList {
        if let compiled { return compiled }
        guard let list = try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "offline", encodedContentRuleList: json) else {
            throw CocoaError(.featureUnsupported)
        }
        compiled = list
        return list
    }

    /// A connection that isn't a page load (WebRTC) passes rules and policy alike, so pages don't get it.
    static let noPeers = WKUserScript(source: "for (const n of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) { try { Object.defineProperty(window, n, { value: undefined, configurable: false, writable: false }); } catch (e) {} }",
                                      injectionTime: .atDocumentStart, forMainFrameOnly: false)

    /// Looking names up ahead and connecting early pass the rules too: send them to a proxy that isn't there.
    static func store() -> WKWebsiteDataStore {
        let store = WKWebsiteDataStore.nonPersistent()
        store.proxyConfigurations = [nowhere()]
        return store
    }

    static func nowhere(except hosts: [String] = []) -> ProxyConfiguration {
        var proxy = ProxyConfiguration(httpCONNECTProxy: .hostPort(host: "127.0.0.1", port: 9))
        proxy.allowFailover = false
        proxy.excludedDomains = hosts
        return proxy
    }
}

#if os(macOS)
typealias PlatformViewRepresentable = NSViewRepresentable
#else
typealias PlatformViewRepresentable = UIViewRepresentable
#endif

private struct WebBlockView: PlatformViewRepresentable {
    let kind: WebBlockKind
    let content: String
    let fontSize: CGFloat
    @Binding var height: CGFloat
    @Binding var asked: URL?

    func makeCoordinator() -> Coordinator { Coordinator(height: $height, asked: $asked) }

    private func makeWebView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = OfflineRules.store()
        configuration.userContentController.addUserScript(OfflineRules.noPeers)
        configuration.userContentController.add(context.coordinator, name: "size")
        if kind == .document {
            // Report the document's height; scripts in it run, but reach neither the app nor the network.
            let script = "new ResizeObserver(() => window.webkit.messageHandlers.size.postMessage(Math.ceil(document.documentElement.scrollHeight))).observe(document.documentElement);"
            configuration.userContentController.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentEnd, forMainFrameOnly: true))
        }
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.navigationDelegate = context.coordinator
#if os(macOS)
        webView.setValue(false, forKey: "drawsBackground")
#else
        webView.isOpaque = false
        webView.backgroundColor = .clear
        webView.scrollView.isScrollEnabled = kind == .document
        webView.scrollView.backgroundColor = .clear
#endif
        context.coordinator.webView = webView
        context.coordinator.lock()
        return webView
    }

    private func update(_ webView: WKWebView, context: Context) {
        context.coordinator.show(content, kind: kind, fontSize: fontSize)
    }

#if os(macOS)
    func makeNSView(context: Context) -> WKWebView { makeWebView(context: context) }
    func updateNSView(_ view: WKWebView, context: Context) { update(view, context: context) }
#else
    func makeUIView(context: Context) -> WKWebView { makeWebView(context: context) }
    func updateUIView(_ view: WKWebView, context: Context) { update(view, context: context) }
#endif

    final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
        @Binding var height: CGFloat
        @Binding var asked: URL?
        weak var webView: WKWebView?
        private var loaded = false
        private var pageLoaded = false
        private var shown: String?
        private var pending: String?
        private var kind = WebBlockKind.markdown

        /// Nothing loads before the network rules are in place.
        private var locked = false
        private var waiting: (() -> Void)?
        /// Page loads the app started itself; any other is the page's own doing and refused.
        private var expected = 0

        init(height: Binding<CGFloat>, asked: Binding<URL?>) { _height = height; _asked = asked }

        @MainActor func lock() {
            Task { @MainActor [weak self] in
                guard let list = try? await OfflineRules.list(), let self, let webView = self.webView else { return }
                webView.configuration.userContentController.add(list)
                self.locked = true
                self.waiting?()
                self.waiting = nil
            }
        }

        private func load(_ html: String) {
            expected += 1
            webView?.loadHTMLString(html, baseURL: nil)
        }

        func show(_ content: String, kind: WebBlockKind, fontSize: CGFloat) {
            guard locked else {
                waiting = { [weak self] in self?.show(content, kind: kind, fontSize: fontSize) }
                return
            }
            guard content != shown else { return }
            shown = content
            self.kind = kind
            if kind == .document {
                pageLoaded = false
                load(WebBlock.document(content))
                return
            }
            if !loaded {
                loaded = true
                pending = content
                load(WebBlock.page(kind: kind, fontSize: fontSize))
            } else if pageLoaded {
                run(content)
            } else {
                pending = content
            }
        }

        private func run(_ content: String) {
            guard let data = try? JSONSerialization.data(withJSONObject: [content]),
                  let json = String(data: data, encoding: .utf8) else { return }
            let kindName = kind == .mermaid ? "mermaid" : "markdown"
            webView?.evaluateJavaScript("render(\(json)[0], '\(kindName)')")
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            pageLoaded = true
            if let pending {
                self.pending = nil
                run(pending)
            }
        }

        func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            // Only the page itself loads in place; links open in the browser.
            if action.navigationType == .linkActivated, let url = action.request.url {
                decisionHandler(.cancel)
                // A script in a document can press its own links, and an address can carry what the document knows.
                if SafeLinks.allows(url) {
                    if kind == .document { asked = url } else { SafeLinks.open(url) }
                }
                return
            }
            guard action.request.url?.scheme == "about", let frame = action.targetFrame else { return decisionHandler(.cancel) }
            if frame.isMainFrame {
                guard expected > 0 else { return decisionHandler(.cancel) }
                expected -= 1
            }
            decisionHandler(.allow)
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            if let value = message.body as? Double, value > 0 { height = min(CGFloat(value), 4_000) }
            else if let value = message.body as? Int, value > 0 { height = min(CGFloat(value), 4_000) }
        }
    }
}

/// A fenced block the model wrote as HTML, SVG or Mermaid: shown rendered, with the code a tap away.
struct ArtifactBlock: View {
    let language: String
    let code: String
    @State private var showCode = false
    @State private var fullScreen = false

    private var kind: WebBlockKind { language == "mermaid" ? .mermaid : .document }
    private var document: String {
        language == "svg" && !code.lowercased().contains("<html")
            ? "<!doctype html><html><head><meta name=viewport content='width=device-width'><style>body{margin:0}svg{max-width:100%;height:auto}</style></head><body>\(code)</body></html>"
            : code
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                Picker("", selection: $showCode) {
                    Text("Preview").tag(false)
                    Text("Code").tag(true)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
                Spacer()
                if kind == .document {
                    Button { fullScreen = true } label: { Image(systemName: "arrow.up.left.and.arrow.down.right") }
                        .help("Open larger")
                }
                CodeActions(language: language, code: code)
            }
            .buttonStyle(.plain)
            .scaledFont(.caption)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

            if showCode {
                ScrollView(.horizontal, showsIndicators: false) {
                    Text(code)
                        .scaledFont(.footnote, design: .monospaced)
                        .textSelection(.enabled)
                        .padding(12)
                }
            } else {
                WebBlock(kind: kind, content: kind == .mermaid ? code : document)
                    .frame(maxHeight: kind == .document ? 600 : .infinity)
                    .padding(8)
                    .background(kind == .document ? Color.white : Color.clear, in: RoundedRectangle(cornerRadius: 8))
                    .padding(.horizontal, 4)
                    .padding(.bottom, 4)
            }
        }
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
        .sheet(isPresented: $fullScreen) {
            NavigationStack {
                WebBlock(kind: .document, content: document, fixedHeight: nil)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(Color.white)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) { Button("Done") { fullScreen = false } }
                    }
            }
#if os(macOS)
            .frame(minWidth: 800, minHeight: 600)
#endif
        }
    }
}

/// Copy, share and save buttons for a code block.
struct CodeActions: View {
    let language: String
    let code: String
    @State private var copied = false
    @State private var saving = false

    var body: some View {
        HStack(spacing: 12) {
            Button {
                Clipboard.copy(code)
                copied = true
            } label: {
                Label(copied ? "Copied" : "Copy", systemImage: copied ? "checkmark" : "doc.on.doc")
            }
            Button { saving = true } label: { Label("Save", systemImage: "square.and.arrow.down") }
                .labelStyle(.iconOnly)
                .help("Save as a file")
        }
        .fileExporter(isPresented: $saving, document: CodeFile(text: code), contentType: CodeFile.type(for: language),
                      defaultFilename: "snippet.\(CodeFile.fileExtension(for: language))") { _ in }
    }
}

struct CodeFile: FileDocument {
    static var readableContentTypes: [UTType] { [.plainText] }
    let text: String

    init(text: String) { self.text = text }
    init(configuration: ReadConfiguration) throws { text = String(decoding: configuration.file.regularFileContents ?? Data(), as: UTF8.self) }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: Data(text.utf8))
    }

    static func fileExtension(for language: String) -> String {
        let language = language.lowercased().trimmingCharacters(in: .whitespaces)
        let known = ["python": "py", "py": "py", "javascript": "js", "js": "js", "typescript": "ts", "ts": "ts", "swift": "swift",
                     "kotlin": "kt", "java": "java", "c": "c", "cpp": "cpp", "c++": "cpp", "csharp": "cs", "go": "go", "rust": "rs",
                     "ruby": "rb", "php": "php", "html": "html", "css": "css", "svg": "svg", "json": "json", "yaml": "yaml", "yml": "yaml",
                     "toml": "toml", "xml": "xml", "sql": "sql", "bash": "sh", "sh": "sh", "zsh": "sh", "shell": "sh", "markdown": "md",
                     "md": "md", "r": "r", "julia": "jl", "latex": "tex", "tex": "tex", "mermaid": "mmd", "dockerfile": "Dockerfile"]
        return known[language] ?? (language.isEmpty || language.count > 10 ? "txt" : language)
    }

    static func type(for language: String) -> UTType {
        UTType(filenameExtension: fileExtension(for: language)) ?? .plainText
    }
}

/// Inline maths like $x^2$ or \(x\), but not prices like "$5 and $10".
enum MathDetection {
    static func hasInlineMath(_ text: String) -> Bool {
        text.range(of: #"\\\(.+?\\\)"#, options: .regularExpression) != nil
            || text.range(of: #"(?<![\\$\w])\$(?![\s\d])[^$\n]+?(?<![\s\\])\$(?![\w$])"#, options: .regularExpression) != nil
    }
}
