#if os(macOS)
import Foundation

/// One JSON-RPC message from `bla acp`: a response to one of our requests, or a notification or request from bla.
enum AcpLine: Equatable {
    /// A response to one of our requests: an error, and the session id a `session/new` gave.
    case response(id: Int, sessionId: String?, error: String?)
    /// `session/update`: text of the answer, thinking, a tool call or its result.
    case message(String)
    case thought(String)
    case toolCall(title: String)
    case toolResult(content: String, failed: Bool)
    /// `session/request_permission`: bla asks to run something and waits for our answer.
    case permission(id: Int, title: String, reason: String)
    case other

    static func parse(_ line: String) -> AcpLine? {
        guard let data = line.trimmingCharacters(in: .whitespaces).data(using: .utf8),
              let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        if let method = o["method"] as? String {
            let params = o["params"] as? [String: Any] ?? [:]
            switch method {
            case "session/update":
                let u = params["update"] as? [String: Any] ?? [:]
                let kind = u["sessionUpdate"] as? String ?? ""
                let text = (u["content"] as? [String: Any])?["text"] as? String ?? ""
                switch kind {
                case "agent_message_chunk": return .message(text)
                case "agent_thought_chunk": return .thought(text)
                case "tool_call": return .toolCall(title: u["title"] as? String ?? "")
                case "tool_call_update":
                    let status = u["status"] as? String ?? ""
                    guard status == "completed" || status == "failed" else { return .other }
                    let first = (u["content"] as? [[String: Any]])?.first
                    let inner = first?["content"] as? [String: Any]
                    return .toolResult(content: inner?["text"] as? String ?? "", failed: status == "failed")
                default: return .other
                }
            case "session/request_permission":
                let tool = params["toolCall"] as? [String: Any] ?? [:]
                let first = (tool["content"] as? [[String: Any]])?.first
                let reason = ((first?["content"] as? [String: Any])?["text"] as? String) ?? ""
                return .permission(id: o["id"] as? Int ?? 0, title: tool["title"] as? String ?? "", reason: reason)
            default: return .other
            }
        }
        guard let id = o["id"] as? Int else { return nil }
        if let err = o["error"] as? [String: Any] {
            return .response(id: id, sessionId: nil, error: err["message"] as? String ?? "bla failed")
        }
        let result = o["result"] as? [String: Any] ?? [:]
        return .response(id: id, sessionId: result["sessionId"] as? String, error: nil)
    }
}

/// A tool call title ("bash cp …") split into the tool's name and its summary.
func splitToolTitle(_ title: String) -> (String, String) {
    if let space = title.firstIndex(of: " ") {
        return (String(title[..<space]), String(title[title.index(after: space)...]))
    }
    return (title, "")
}

/// `/proof`: theorems proved in Lean 4 by the bundled `bla` (its `/proof` recipe), answered in a chat of the app.
/// The app starts `bla acp` (the Agent Client Protocol on stdin and stdout) and drives it over JSON-RPC: `initialize`,
/// `session/new` or `session/load`, then `session/prompt`. Updates and approval requests arrive as `session/update`
/// and `session/request_permission`. The app's own words go to bla's: `/proof setup` installs Lean and Mathlib
/// (`/lean setup`), `/proof status` and `list` report (`/lean`), and `/proof paper` writes a paper (`/proof-paper`)
/// with the user as its author.
@MainActor
final class LeanProof: ObservableObject {
    /// bla's stdin, where answers to its questions and a cancel go.
    private var input: FileHandle?
    /// When this run started, to find the files it made.
    private var startedAt: Date?
    static let shared = LeanProof()

    @Published private(set) var running = false
    private var process: Process?
    private var buffer = Data()
    private weak var store: ChatStore?
    private var chat: UUID?
    private var answer: UUID?
    private var text = ""
    private var steps: [String] = []
    private var error: String?

    private enum Stage { case idle, initialize, session, prompt }
    private var stage: Stage = .idle
    private var nextID = 1
    private var initializeID = 0
    private var sessionID = 0
    private var promptID = 0
    private var currentSession: String?
    private var promptText = ""

    /// Where bla works: its own folder, so the chat's project files never land in the user's.
    nonisolated static var workDir: URL {
        let home = ProcessInfo.processInfo.environment["BLA_HOME"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".bla")
        return home.appendingPathComponent("proof").appendingPathComponent("work")
    }

    /// `/proof …` typed or picked: in a proof chat it continues there, otherwise it opens one.
    func begin(_ argument: String, store: ChatStore) {
        let command = argument.isEmpty ? "/proof" : "/proof \(argument)"
        run(command, store: store, newChat: store.current?.blaSession == nil)
    }

    /// `/paper …`: a research paper by bla, in a chat of its own (or the bla chat it is typed in).
    func beginPaper(_ topic: String, store: ChatStore) {
        run(topic.isEmpty ? "/paper" : "/paper \(topic)", store: store, newChat: store.current?.blaSession == nil)
    }

    /// A message typed in a chat bla is answering.
    func send(_ text: String, store: ChatStore) {
        run(text, store: store, newChat: false)
    }

    func stop() {
        if let session = currentSession, stage == .prompt {
            send(["jsonrpc": "2.0", "method": "session/cancel", "params": ["sessionId": session]])
            Task { @MainActor [weak self] in
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                if self?.process?.isRunning == true { self?.process?.interrupt() }
            }
        } else {
            process?.interrupt()
        }
    }

    /// Writes one JSON-RPC message to bla's stdin.
    private func send(_ message: [String: Any]) {
        guard let input, let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        var line = data
        line.append(0x0A)
        try? input.write(contentsOf: line)
    }

    private func run(_ request: String, store: ChatStore, newChat: Bool) {
        guard !running else { return }
        self.store = store
        let started = newChat ? store.startActivityChat(title: Self.title(request), request: request)
                              : store.appendActivity(title: Self.title(request), request: request)
        if newChat { store.currentID = started.chat }
        chat = started.chat
        answer = started.message
        text = ""; steps = []; error = nil; buffer = Data()
        stage = .idle
        nextID = 1
        initializeID = 0; sessionID = 0; promptID = 0
        currentSession = store.conversations.first(where: { $0.id == started.chat })?.blaSession
        promptText = Self.blaRequest(request, author: store.userName)
        guard let bla = SecurityAudit.executable else {
            error = "This build has no bla; install it from the releases."
            show(finished: true)
            return
        }
        try? FileManager.default.createDirectory(at: Self.workDir, withIntermediateDirectories: true)
        var arguments = ["acp", "--quiet", "--mode", "accept-edits"]
        // The default model (DeepSeek at HZDR) on Blablador: fast for drafting, whatever bla's own settings say.
        if BlabladorAPI.endpoint == BlabladorAPI.defaultEndpoint { arguments += ["-m", BlabladorAPI.defaultModel] }
        let process = Process()
        process.executableURL = bla
        process.arguments = arguments
        process.currentDirectoryURL = Self.workDir
        // bla asks before running a command and reads the answer here: the user sees the same card as in agent mode.
        let input = Pipe()
        process.standardInput = input
        self.input = input.fileHandleForWriting
        startedAt = Date()
        var environment = ProcessInfo.processInfo.environment
        if !store.apiKey.isEmpty { environment["BLABLADOR_API_KEY"] = store.apiKey }
        environment["BLABLADOR_ENDPOINT"] = BlabladorAPI.endpoint
        // Homebrew's and elan's folders: an app started from the Dock has a bare PATH.
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        environment["PATH"] = ["\(home)/.elan/bin", "/opt/homebrew/bin", "/usr/local/bin", "/Library/TeX/texbin", environment["PATH"] ?? "/usr/bin:/bin"].joined(separator: ":")
        process.environment = environment
        let out = Pipe(), err = Pipe()
        process.standardOutput = out
        process.standardError = err
        err.fileHandleForReading.readabilityHandler = { handle in _ = handle.availableData }
        out.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard !data.isEmpty else { handle.readabilityHandler = nil; return }
            Task { @MainActor in self?.receive(data) }
        }
        process.terminationHandler = { [weak self] p in
            let status = p.terminationStatus
            let rest = out.fileHandleForReading.readDataToEndOfFile()
            out.fileHandleForReading.readabilityHandler = nil
            err.fileHandleForReading.readabilityHandler = nil
            Task { @MainActor in
                if !rest.isEmpty { self?.receive(rest) }
                self?.finished(status: status)
            }
        }
        do {
            try process.run()
            self.process = process
            running = true
            show(finished: false)
            let id = nextID
            nextID += 1
            initializeID = id
            stage = .initialize
            send(["jsonrpc": "2.0", "id": id, "method": "initialize", "params": ["protocolVersion": 1, "clientCapabilities": [:] as [String: Any]]])
        } catch {
            self.error = error.localizedDescription
            show(finished: true)
        }
    }

    /// The app's `/proof` words as bla takes them: `setup` is `/lean setup`, `status` and `list` are `/lean`, and
    /// `paper` is the `/proof-paper` recipe, told who the author is. Anything else goes as it is.
    nonisolated static func blaRequest(_ request: String, author: String) -> String {
        let t = request.trimmingCharacters(in: .whitespaces)
        guard let rest = ProofCommand.parse(t) else { return t }
        let parts = rest.split(separator: " ", maxSplits: 1).map(String.init)
        let more = parts.count > 1 ? parts[1].trimmingCharacters(in: .whitespaces) : ""
        switch parts.first ?? "" {
        case "setup", "install": return "/lean setup"
        case "status", "list": return "/lean"
        case "paper":
            // One line of words: a name with line breaks in it would add lines of its own to what bla is told.
            let name = author.split(whereSeparator: { $0.isWhitespace || $0.isNewline }).joined(separator: " ")
            let who = name.isEmpty ? "" : "The author is \(name)."
            return ["/proof-paper", more, who].filter { !$0.isEmpty }.joined(separator: " ")
        default: return t
        }
    }

    nonisolated static func title(_ request: String) -> String {
        if request.hasPrefix("/paper") {
            let t = String(request.dropFirst(6)).trimmingCharacters(in: .whitespaces)
            return t.isEmpty ? "Paper" : "Paper: \(t.prefix(50))"
        }
        let t = request.hasPrefix("/proof") ? String(request.dropFirst(6)).trimmingCharacters(in: .whitespaces) : request
        return t.isEmpty ? "Proof" : "Proof: \(t.prefix(50))"
    }

    private func receive(_ data: Data) {
        buffer.append(data)
        while let newline = buffer.firstIndex(of: 0x0A) {
            let line = String(decoding: buffer[buffer.startIndex..<newline], as: UTF8.self)
            buffer.removeSubrange(buffer.startIndex...newline)
            handle(line)
        }
    }

    func handle(_ line: String) {
        guard let parsed = AcpLine.parse(line) else { return }
        switch parsed {
        case let .response(id, sessionId, error):
            if id == initializeID, stage == .initialize {
                if let error { fail(error); return }
                requestSession()
            } else if id == sessionID, stage == .session {
                if let error {
                    if currentSession != nil {
                        // The saved session is gone: start a new one instead of failing the chat.
                        currentSession = nil
                        requestSession()
                        return
                    }
                    fail(error)
                    return
                }
                if let sessionId {
                    currentSession = sessionId
                    if let chat { store?.setBlaSession(chat, sessionId) }
                }
                requestPrompt()
            } else if id == promptID, stage == .prompt {
                if let error { self.error = error }
                stage = .idle
                try? input?.close()
                input = nil
            }
        case let .message(t):
            guard stage == .prompt else { return }
            text += t
            show(finished: false)
        case let .thought(t):
            guard stage == .prompt else { return }
            if !t.isEmpty { steps.append(t) }
            show(finished: false)
        case let .toolCall(title):
            guard stage == .prompt else { return }
            let (name, summary) = splitToolTitle(title)
            steps.append(summary.isEmpty ? "▸ **\(name)**" : "▸ **\(name)** \(summary)")
            show(finished: false)
        case let .toolResult(content, failed):
            guard stage == .prompt else { return }
            let first = content.split(separator: "\n").prefix(6).joined(separator: "\n")
            steps.append((failed ? "✗ " : "✓ ") + first)
            show(finished: false)
        case let .permission(id, title, reason):
            guard stage == .prompt else { return }
            steps.append("? **\(title)**")
            let (name, summary) = splitToolTitle(title)
            ask(id: id, name: name, summary: summary, reason: reason)
            show(finished: false)
        case .other:
            return
        }
    }

    private func requestSession() {
        let id = nextID
        nextID += 1
        sessionID = id
        stage = .session
        if let session = currentSession {
            send(["jsonrpc": "2.0", "id": id, "method": "session/load", "params": ["sessionId": session, "cwd": Self.workDir.path, "mcpServers": []]])
        } else {
            send(["jsonrpc": "2.0", "id": id, "method": "session/new", "params": ["cwd": Self.workDir.path, "mcpServers": []]])
        }
    }

    private func requestPrompt() {
        guard let session = currentSession else {
            fail("bla gave no session.")
            return
        }
        let id = nextID
        nextID += 1
        promptID = id
        stage = .prompt
        send(["jsonrpc": "2.0", "id": id, "method": "session/prompt", "params": ["sessionId": session, "prompt": [["type": "text", "text": promptText]]]])
    }

    private func fail(_ message: String) {
        if error == nil { error = message }
        stage = .idle
        show(finished: false)
        try? input?.close()
        input = nil
    }

    /// Puts bla's question to the user as a card and writes the JSON-RPC answer back.
    private func ask(id: Int, name: String, summary: String, reason: String) {
        guard let store, let chat, input != nil else { return }
        Task { @MainActor in
            let choice = await store.approveForBla(chat: chat, name: name, summary: summary, reason: reason)
            let option: String
            switch choice {
            case .always: option = "allow-always"
            case .deny: option = "reject-once"
            default: option = "allow-once"
            }
            send(["jsonrpc": "2.0", "id": id, "result": ["outcome": ["outcome": "selected", "optionId": option]]])
        }
    }

    /// PDFs this run made in bla's work folder, which is hidden: linked in the reply so they can be opened.
    nonisolated static func madeFiles(in folder: URL, since start: Date) -> [URL] {
        guard let walker = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.contentModificationDateKey]) else { return [] }
        var found: [URL] = []
        for case let url as URL in walker where url.pathExtension.lowercased() == "pdf" {
            let date = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? .distantPast
            if date >= start { found.append(url) }
        }
        return found.sorted { $0.path < $1.path }
    }

    /// The reply: what bla said, then a failure if there was one; the tool calls go into its thinking trace.
    func transcript(running: Bool) -> String {
        var shown = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if shown.isEmpty, running { shown = steps.last.map { "_\($0.prefix(200))…_" } ?? "_Starting…_" }
        if let error { shown += (shown.isEmpty ? "" : "\n\n") + "**Error:** \(error)" }
        return shown
    }

    private func show(finished: Bool) {
        guard let store, let answer else { return }
        store.updateActivityChat(answer, text: transcript(running: !finished), reasoning: steps.joined(separator: "\n\n"),
                                 finished: finished, failed: finished && error != nil && text.isEmpty)
    }

    private func finished(status: Int32) {
        if !buffer.isEmpty { handle(String(decoding: buffer, as: UTF8.self)); buffer = Data() }
        running = false
        process = nil
        try? input?.close()
        input = nil
        stage = .idle
        if let startedAt {
            let files = Self.madeFiles(in: Self.workDir, since: startedAt)
            if !files.isEmpty {
                let links = files.map { "[\($0.lastPathComponent)](\($0.absoluteString))" }.joined(separator: " · ")
                text += (text.isEmpty ? "" : "\n\n") + "📄 " + links
            }
        }
        if status != 0, error == nil, text.isEmpty { error = "bla stopped with exit code \(status)." }
        show(finished: true)
        answer = nil
    }
}

/// `/proof` in the composer: nil for anything else, else what follows it.
/// `/paper` in the composer: nil for anything else, else the topic. bla's `/paper` recipe writes it.
enum PaperCommand {
    static func parse(_ text: String) -> String? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t == "/paper" || t.hasPrefix("/paper ") else { return nil }
        return String(t.dropFirst("/paper".count)).trimmingCharacters(in: .whitespaces)
    }
}

enum ProofCommand {
    static func parse(_ text: String) -> String? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t == "/proof" || t.hasPrefix("/proof ") else { return nil }
        return String(t.dropFirst("/proof".count)).trimmingCharacters(in: .whitespaces)
    }
}
#endif
