#if os(macOS)
import AppKit
import SwiftUI

/// One JSON line of `bla audit <DIR> --json`.
enum AuditLine: Equatable {
    case start(id: String, dir: String)
    case event(String)
    case progress(String, phase: Int?)
    case done(id: String, report: String?, sarif: String?, confirmed: Int, undecided: Int, reported: Int, markdown: String)
    case stopped(id: String)
    case error(String)

    /// Nil for anything that isn't one of bla's JSON lines (the old Swift `bla` prints plain text).
    static func parse(_ line: String) -> AuditLine? {
        guard let data = line.trimmingCharacters(in: .whitespaces).data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let type = object["type"] as? String else { return nil }
        let text = object["text"] as? String ?? ""
        let id = object["id"] as? String ?? ""
        func int(_ key: String) -> Int { (object[key] as? NSNumber)?.intValue ?? 0 }
        switch type {
        case "start": return .start(id: id, dir: object["dir"] as? String ?? "")
        case "event": return .event(text)
        case "progress": return .progress(text, phase: (object["phase"] as? NSNumber)?.intValue)
        case "done":
            return .done(id: id, report: object["report"] as? String, sarif: object["sarif"] as? String,
                         confirmed: int("confirmed"), undecided: int("undecided"), reported: int("reported"),
                         markdown: object["markdown"] as? String ?? "")
        case "stopped": return .stopped(id: id)
        case "error": return .error(text)
        default: return nil
        }
    }
}

/// Runs the bundled `bla audit` as a child process: a read-only, multi-model security audit of a folder.
/// One audit at a time; it outlives the sheet, and every audit that ends leaves a chat in the history.
@MainActor
final class SecurityAudit: ObservableObject {
    static let shared = SecurityAudit()

    /// The + panel's Security audit and `/audit [folder | stop | resume]`: a folder typed after the command is used
    /// as it is, a bare one (or one that isn't a folder) asks for it. The audit is answered in the chat, as a
    /// question would be: its steps as they happen, then the report.
    /// Returns a line for the user when there is nothing to do.
    @discardableResult
    func begin(typed: String, store: ChatStore) -> String? {
        switch typed.lowercased() {
        case "stop":
            guard running else { return "No audit is running" }
            stop()
            return "Stopping after the jobs that are running…"
        case "resume":
            if running { return "The audit is still running" }
            // The newest audit that didn't finish, also one started before the app was last opened or in a terminal.
            guard let last = Self.lastUnfinished() else { return "There is no stopped audit to carry on" }
            auditID = last.id
            folder = last.folder
            answer = store.appendActivity(title: "Security audit of \(last.folder.lastPathComponent)",
                                          request: "/audit resume (\(last.folder.path))").message
            resume(store: store)
            return nil
        default: break
        }
        if running { return "An audit is already running; /audit stop stops it" }
        var isDir: ObjCBool = false
        let folder: URL?
        if !typed.isEmpty, FileManager.default.fileExists(atPath: typed, isDirectory: &isDir), isDir.boolValue {
            folder = URL(fileURLWithPath: typed)
        } else {
            folder = chooseAuditFolder()
        }
        guard let folder else { return nil }
        answer = store.appendActivity(title: "Security audit of \(folder.lastPathComponent)", request: "/audit \(folder.path)").message
        start(folder: folder, store: store)
        return nil
    }

    /// The newest audit in `~/.bla/audits` (or BLA_HOME's) that never got to its report, and its folder.
    nonisolated static func lastUnfinished(home: URL? = nil) -> (id: String, folder: URL)? {
        let base = home ?? ProcessInfo.processInfo.environment["BLA_HOME"].map { URL(fileURLWithPath: $0) }
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".bla")
        let dir = base.appendingPathComponent("audits")
        let ids = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        // Ids start with the date and time, so the newest sorts last.
        for id in ids.sorted().reversed() {
            guard let data = try? Data(contentsOf: dir.appendingPathComponent(id).appendingPathComponent("state.json")),
                  let state = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let target = state["target"] as? String,
                  ((state["phase"] as? NSNumber)?.intValue ?? 0) < 5 else { continue }
            return (id, URL(fileURLWithPath: target))
        }
        return nil
    }

    /// The reply in the chat that the audit writes into.
    private var answer: UUID?

    /// What the reply says: the steps so far while it runs, then the report.
    func transcript() -> String {
        if let result { return result.markdown.isEmpty ? Self.summary(result) : result.markdown + (result.report.map { "\n\n---\nReport file: `\($0)`" } ?? "") }
        var lines = events.map { line -> String in
            let t = line.trimmingCharacters(in: .whitespaces)
            return t.hasPrefix("Audit ") ? "**\(t)**" : "- \(t)"
        }
        if running { lines.append(progress.isEmpty ? (lines.isEmpty ? "_Starting the audit…_" : "") : "\n_\(progress)…_") }
        if stopped { lines.append("\n**Stopped.** Type `/audit resume` to carry on (or `bla audit --resume \(auditID ?? "ID")` in a terminal).") }
        if let error { lines.append("\n**The audit failed:** \(error)") }
        return lines.joined(separator: "\n")
    }

    private func show(finished: Bool = false) {
        guard let store, let answer else { return }
        store.updateActivityChat(answer, text: transcript(), finished: finished, failed: finished && result == nil && !stopped)
    }

    struct Result: Equatable {
        var markdown: String
        var confirmed: Int
        var undecided: Int
        var reported: Int
        var report: String?
    }

    @Published private(set) var folder: URL?
    @Published private(set) var running = false
    @Published private(set) var auditID: String?
    @Published private(set) var phase: Int?
    @Published private(set) var progress = ""
    @Published private(set) var events: [String] = []
    @Published private(set) var result: Result?
    @Published private(set) var stopped = false
    @Published private(set) var error: String?

    private var process: Process?
    private var buffer = Data()
    private var sawJSON = false
    private weak var store: ChatStore?

    static let cannotAudit = "This build's bla can't audit; install bla from the releases."

    /// The `bla` in the app bundle, built by scripts/embed-cli.sh.
    static var executable: URL? {
        Bundle.main.resourceURL.map { $0.appendingPathComponent("bla") }
            .flatMap { FileManager.default.isExecutableFile(atPath: $0.path) ? $0 : nil }
    }

    func start(folder: URL, store: ChatStore) {
        launch(arguments: ["audit", folder.path, "--json"], folder: folder, store: store)
    }

    /// Carries on a stopped audit (`bla audit --resume ID --json`).
    func resume(store: ChatStore) {
        guard let id = auditID, let folder else { return }
        launch(arguments: ["audit", "--resume", id, "--json"], folder: folder, store: store, keepEvents: true)
    }

    /// SIGINT: bla finishes the jobs that are running, then stops and says how to resume.
    func stop() {
        process?.interrupt()
    }

    private func launch(arguments: [String], folder: URL, store: ChatStore, keepEvents: Bool = false) {
        guard !running else { return }
        self.store = store
        self.folder = folder
        if !keepEvents { events = []; auditID = nil }
        phase = nil; progress = ""; result = nil; stopped = false; error = nil
        buffer = Data(); sawJSON = false
        guard let bla = Self.executable else { error = Self.cannotAudit; show(finished: true); return }

        let process = Process()
        process.executableURL = bla
        process.arguments = arguments
        process.currentDirectoryURL = folder
        process.standardInput = FileHandle.nullDevice
        var environment = ProcessInfo.processInfo.environment
        if !store.apiKey.isEmpty { environment["BLABLADOR_API_KEY"] = store.apiKey }
        environment["BLABLADOR_ENDPOINT"] = BlabladorAPI.endpoint
        process.environment = environment
        let out = Pipe(), err = Pipe()
        process.standardOutput = out
        process.standardError = err
        // Stderr is noise, but it is drained so the pipe never fills and blocks bla.
        err.fileHandleForReading.readabilityHandler = { handle in _ = handle.availableData }
        out.fileHandleForReading.readabilityHandler = { [weak self] handle in
            let data = handle.availableData
            guard !data.isEmpty else { handle.readabilityHandler = nil; return }
            Task { @MainActor in self?.receive(data) }
        }
        process.terminationHandler = { [weak self] process in
            let status = process.terminationStatus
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
        } catch {
            self.error = error.localizedDescription
            show(finished: true)
        }
    }

    private func receive(_ data: Data) {
        buffer.append(data)
        while let newline = buffer.firstIndex(of: 0x0A) {
            let line = String(decoding: buffer[buffer.startIndex..<newline], as: UTF8.self)
            buffer.removeSubrange(buffer.startIndex...newline)
            handle(line)
        }
    }

    func handle(_ text: String) {
        guard let line = AuditLine.parse(text) else { return }
        sawJSON = true
        switch line {
        case let .start(id, _): auditID = id
        case let .event(text): events.append(text); show()
        case let .progress(text, phase):
            progress = text
            if let phase { self.phase = phase }
            show()
        case let .done(id, report, _, confirmed, undecided, reported, markdown):
            if !id.isEmpty { auditID = id }
            result = Result(markdown: markdown, confirmed: confirmed, undecided: undecided, reported: reported, report: report)
        case let .stopped(id):
            if !id.isEmpty { auditID = id }
            stopped = true
        case let .error(text): error = text
        }
    }

    private func finished(status: Int32) {
        if !buffer.isEmpty { handle(String(decoding: buffer, as: UTF8.self)); buffer = Data() }
        running = false
        process = nil
        if status != 0, !sawJSON, error == nil { error = Self.cannotAudit }
        else if status != 0, error == nil, result == nil, !stopped { error = "bla stopped with exit code \(status)." }
        record()
    }

    /// The reply in the chat is the audit's record in the history: its last state is written when it ends.
    private func record() {
        show(finished: true)
        answer = nil
    }

    static func summary(_ result: Result) -> String {
        "\(result.confirmed) confirmed, \(result.undecided) undecided, \(result.reported) reported."
    }

}

/// Asks for the folder to audit.
/// `/audit` in the composer: nil when the text is something else, "" for a bare /audit (then the folder is asked
/// for), or the folder typed after it, with `~` expanded.
enum AuditCommand {
    static func parse(_ text: String) -> String? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t == "/audit" || t.hasPrefix("/audit ") else { return nil }
        let rest = t.dropFirst("/audit".count).trimmingCharacters(in: .whitespaces)
        return (rest as NSString).expandingTildeInPath
    }
}

@MainActor
func chooseAuditFolder() -> URL? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.allowsMultipleSelection = false
    panel.prompt = "Audit"
    panel.message = "Choose a folder to audit for security problems"
    return panel.runModal() == .OK ? panel.url : nil
}

#endif
