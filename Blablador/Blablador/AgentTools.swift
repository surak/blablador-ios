import Foundation

/// One tool call made by the agent, shown as a step under the reply.
struct AgentStep: Identifiable, Codable, Hashable {
    enum State: String, Codable { case running, done, failed, denied }

    var id = UUID()
    var tool: String
    /// One line, e.g. "Edited Sources/App.swift" or "$ swift build".
    var title: String
    /// Output, diff or error, trimmed for display.
    var detail = ""
    var state = State.running
    /// For write_file and edit_file: the file before and after, for the diff and Undo.
    var change: FileChange?
}

/// The app's own instructions, before the user's system prompt. Same wording as Android's AgentPrompt.BASE.
enum AgentPrompt {
    static let base = "Use your tools whenever they help instead of guessing, and look far enough to answer well. " +
        "Check results before you report them, and say plainly when something failed. " +
        "Don't contradict what you said or found earlier without saying what changed. " +
        "Never end with a promise to do something later: do it now, or say what is left for the user."

    /// The base instructions followed by the user's own system prompt, if any.
    static func system(_ userPrompt: String) -> String {
        [base, userPrompt.trimmingCharacters(in: .whitespacesAndNewlines)].filter { !$0.isEmpty }.joined(separator: "\n\n")
    }
}

/// Coding-agent tools confined to a workspace folder: list, read, search, write, edit and run commands.
enum AgentTools {
    static let maxRounds = 40

    static let names: Set<String> = ["list_files", "read_file", "search_files", "write_file", "edit_file", "run_command"]

    static func systemPrompt(workspace: URL) -> String {
        """
        You are a coding agent working in the folder \(workspace.path). Use the tools to inspect and change files and run commands; a path outside this folder (absolute, or starting with ~) works too: use it when the task needs it and the user is asked first; \
        paths are relative to that folder. Find files with list_files and search_files and read them with read_file; use \
        run_command to build, test and run things, not to read or search files. Explore enough to understand the code before \
        changing it: read the files involved and how they are used. Make focused edits with edit_file (text replacement) and use \
        write_file only for new files or full rewrites. The user approves each shell command. Don't claim to have changed or \
        run something unless a tool did it.

        Stay on the task. Do what the user asked, and only that: a question or a request for advice gets an answer, not a change. \
        For a change, make the smallest one that does the job, in the style of the code around it; don't fix unrelated bugs or \
        reformat, and mention other problems you notice in one line at the end. Don't commit or push unless asked. Verify your \
        work: after a change, build, run or test it with run_command when possible and fix what fails; if something keeps \
        failing, find out why before trying again. Keep going until the request is done and checked. Never end with a promise \
        of future action ("I will now…"): do it, or say what is left. The user's latest message is the task; a correction holds \
        until they lift it. Finish with a short report: what changed, what you checked, what's left.
        """
    }

    /// For the open-weight families Blablador serves, which tend to describe a tool call instead of making it.
    /// Same wording and table as Android's AgentPrompt.TOOL_USE.
    static let toolUse = "When a tool can do part of the task, call it in this reply: describing a call is not making one. " +
        "Act instead of asking when the request is clear, and check the result before you answer."

    /// Extra guidance per model family, after `toolUse`; first match on the model name wins.
    static let familyNotes: [(family: String, note: String)] = [
        ("gpt-oss", "Keep working until the task is done before you write the final answer."),
        ("qwen", "Make tool calls only through the tool interface, never as text in your reply."),
        ("deepseek", ""),
        ("glm", ""),
        ("kimi", ""),
        ("minimax", "")
    ]

    /// Guidance for the model's family, or nil for other models.
    static func familyGuidance(model: String) -> String? {
        let id = model.lowercased()
        guard let extra = familyNotes.first(where: { id.contains($0.family) })?.note else { return nil }
        return [toolUse, extra].filter { !$0.isEmpty }.joined(separator: " ")
    }

    static let definitions: [[String: Any]] = [
        function("list_files", "List files and folders in a directory of the workspace (folders end with /).", [
            "path": ["type": "string", "description": "Directory relative to the workspace; \".\" for the root."],
            "recursive": ["type": "boolean", "description": "Include subfolders (up to 500 entries)."]
        ], required: ["path"]),
        function("read_file", "Read a text file with line numbers.", [
            "path": ["type": "string", "description": "File relative to the workspace."],
            "offset": ["type": "integer", "description": "First line to read, starting at 1."],
            "limit": ["type": "integer", "description": "Number of lines (default 400)."]
        ], required: ["path"]),
        function("search_files", "Search file contents with a regular expression (like grep -rn). Returns matching lines with file and line number.", [
            "pattern": ["type": "string", "description": "Extended regular expression."],
            "path": ["type": "string", "description": "Directory or file to search; default the whole workspace."]
        ], required: ["pattern"]),
        function("write_file", "Create or overwrite a file with the given content.", [
            "path": ["type": "string", "description": "File relative to the workspace."],
            "content": ["type": "string", "description": "Complete new file content."]
        ], required: ["path", "content"]),
        function("edit_file", "Replace an exact piece of text in a file. old_text must match exactly once unless replace_all is true.", [
            "path": ["type": "string", "description": "File relative to the workspace."],
            "old_text": ["type": "string", "description": "Exact text to replace, including whitespace."],
            "new_text": ["type": "string", "description": "Replacement text."],
            "replace_all": ["type": "boolean", "description": "Replace every occurrence."]
        ], required: ["path", "old_text", "new_text"]),
        function("run_command", "Run a shell command (zsh) in the workspace folder and return its output and exit code. Needs the user's approval.", [
            "command": ["type": "string", "description": "The command line."],
            "timeout": ["type": "integer", "description": "Seconds before the command is stopped (default 120, max 600)."]
        ], required: ["command"])
    ]

    static func function(_ name: String, _ description: String, _ properties: [String: Any], required: [String]) -> [String: Any] {
        ["type": "function", "function": [
            "name": name, "description": description,
            "parameters": ["type": "object", "properties": properties, "required": required]
        ]]
    }

    struct ToolError: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// A short title for the step list.
    static func title(for tool: String, _ arguments: [String: Any]) -> String {
        let path = arguments["path"] as? String ?? "."
        switch tool {
        case "list_files": return "Listed \(path)"
        case "read_file": return "Read \(path)"
        case "search_files": return "Searched “\(arguments["pattern"] as? String ?? "")”"
        case "write_file": return "Wrote \(path)"
        case "edit_file": return "Edited \(path)"
        case "run_command": return "$ \(arguments["command"] as? String ?? "")"
        default: return tool
        }
    }

    /// Runs a file tool (everything except run_command) and returns its output for the model.
    /// `outside` lets a path leave the workspace: the user has said yes to that (`ChatStore.runAgentTool`).
    static func run(_ tool: String, _ arguments: [String: Any], in root: URL, outside: Bool = false) throws -> String {
        let path = arguments["path"] as? String ?? "."
        func resolve(_ path: String, in root: URL) throws -> URL { try AgentTools.resolve(path, in: root, outside: outside) }
        switch tool {
        case "list_files":
            return try list(resolve(path, in: root), root: root, recursive: arguments["recursive"] as? Bool ?? false)
        case "read_file":
            return try read(resolve(path, in: root), offset: arguments["offset"] as? Int ?? 1, limit: arguments["limit"] as? Int ?? 400)
        case "search_files":
            return try search(arguments["pattern"] as? String ?? "", in: resolve(path, in: root), root: root)
        case "write_file":
            let url = try writable(resolve(path, in: root), in: root)
            let content = arguments["content"] as? String ?? ""
            let existed = FileManager.default.fileExists(atPath: url.path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try content.write(to: url, atomically: true, encoding: .utf8)
            let lines = content.split(separator: "\n", omittingEmptySubsequences: false).count
            return "\(existed ? "Overwrote" : "Created") \(path) (\(lines) lines)."
        case "edit_file":
            return try edit(writable(resolve(path, in: root), in: root), path: path,
                            old: arguments["old_text"] as? String ?? "", new: arguments["new_text"] as? String ?? "",
                            all: arguments["replace_all"] as? Bool ?? false)
        default:
            throw ToolError(message: "Unknown tool \(tool).")
        }
    }

    /// AGENTS.md (or else CLAUDE.md) of the folders between a file and the workspace root, nearest last, that
    /// aren't in `given` yet. The root's own instructions are in the project overview already.
    static func nestedInstructions(for path: String, in root: URL, given: Set<String>) -> (text: String, folders: [String]) {
        let file = target(path, in: root)
        let base = root.standardizedFileURL.resolvingSymlinksInPath()
        guard isInside(file, root) else { return ("", []) }
        var folder = file.deletingLastPathComponent()
        var found: [(String, String)] = []
        while isInside(folder, root), folder.path != base.path {
            let name = relative(folder, to: root)
            if !given.contains(name) {
                for candidate in ["AGENTS.md", "CLAUDE.md"] {
                    if let text = try? String(contentsOf: folder.appendingPathComponent(candidate), encoding: .utf8) {
                        found.append((name, "\(name)/\(candidate) (instructions for this folder; follow them):\n" + String(text.prefix(3_000))))
                        break
                    }
                }
            }
            folder = folder.deletingLastPathComponent()
        }
        found.reverse()
        return (found.map(\.1).joined(separator: "\n\n"), found.map(\.0))
    }

    /// Refuses writes into .git: hooks there run on the next git command the user approves.
    static func writable(_ url: URL, in root: URL) throws -> URL {
        if url.standardizedFileURL.resolvingSymlinksInPath().pathComponents.contains(".git") {
            throw ToolError(message: "Changing files inside .git isn't allowed.")
        }
        return url
    }

    /// Resolves a workspace-relative path (`~` is the home folder) and refuses anything outside the workspace,
    /// unless `outside` says the user allowed it.
    static func resolve(_ path: String, in root: URL, outside: Bool = false) throws -> URL {
        let candidate = target(path, in: root)
        guard outside || isInside(candidate, root) else {
            throw ToolError(message: "\(path) is outside the workspace.")
        }
        return candidate
    }

    /// Where a path points, following symlinks, wherever that is.
    static func target(_ path: String, in root: URL) -> URL {
        let base = root.standardizedFileURL.resolvingSymlinksInPath()
        let expanded = (path as NSString).expandingTildeInPath
        return (expanded.hasPrefix("/") ? URL(fileURLWithPath: expanded) : base.appendingPathComponent(expanded))
            .standardizedFileURL.resolvingSymlinksInPath()
    }

    static func isInside(_ url: URL, _ root: URL) -> Bool {
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path
        return url.path == base || url.path.hasPrefix(base + "/")
    }

    /// The file tools whose `path` may point outside the workspace once the user allows it.
    static func leavesWorkspace(_ tool: String, _ arguments: [String: Any], in root: URL) -> URL? {
        guard ["list_files", "read_file", "search_files", "write_file", "edit_file"].contains(tool) else { return nil }
        let url = target(arguments["path"] as? String ?? ".", in: root)
        return isInside(url, root) ? nil : url
    }

    private static func relative(_ url: URL, to root: URL) -> String {
        let base = root.standardizedFileURL.resolvingSymlinksInPath().path
        let full = url.standardizedFileURL.resolvingSymlinksInPath().path
        return full == base ? "." : String(full.dropFirst(base.count + 1))
    }

    private static let skipped: Set<String> = [".git", "node_modules", ".build", "DerivedData", ".DS_Store", "__pycache__", ".venv"]

    private static func list(_ url: URL, root: URL, recursive: Bool) throws -> String {
        let manager = FileManager.default
        var entries: [String] = []
        if recursive {
            guard let enumerator = manager.enumerator(at: url, includingPropertiesForKeys: [.isDirectoryKey]) else {
                throw ToolError(message: "Not a folder.")
            }
            for case let item as URL in enumerator {
                if skipped.contains(item.lastPathComponent) {
                    enumerator.skipDescendants()
                    continue
                }
                let isFolder = (try? item.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
                entries.append(relative(item, to: root) + (isFolder ? "/" : ""))
                if entries.count >= 500 { entries.append("… (stopped at 500 entries)"); break }
            }
        } else {
            let items = try manager.contentsOfDirectory(at: url, includingPropertiesForKeys: [.isDirectoryKey])
            for item in items.sorted(by: { $0.lastPathComponent < $1.lastPathComponent }) where !skipped.contains(item.lastPathComponent) {
                let isFolder = (try? item.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
                entries.append(relative(item, to: root) + (isFolder ? "/" : ""))
            }
        }
        return entries.isEmpty ? "(empty)" : entries.joined(separator: "\n")
    }

    private static func read(_ url: URL, offset: Int, limit: Int) throws -> String {
        guard let data = FileManager.default.contents(atPath: url.path) else { throw ToolError(message: "File not found.") }
        guard let text = String(data: data, encoding: .utf8) else { throw ToolError(message: "Not a UTF-8 text file.") }
        let lines = text.components(separatedBy: "\n")
        let start = max(1, offset)
        guard start <= lines.count else { return "(the file has \(lines.count) lines)" }
        let end = min(lines.count, start + max(1, min(limit, 2_000)) - 1)
        var output = (start...end).map { "\($0)\t\(lines[$0 - 1])" }.joined(separator: "\n")
        if end < lines.count { output += "\n… (\(lines.count - end) more lines; read on with offset \(end + 1))" }
        return truncated(output)
    }

    private static func search(_ pattern: String, in url: URL, root: URL) throws -> String {
        guard !pattern.isEmpty else { throw ToolError(message: "Empty pattern.") }
        var arguments = ["-rnIE", "--color=never"]
        arguments += skipped.map { "--exclude-dir=\($0)" }
        arguments += ["-e", pattern, isInside(url, root) ? relative(url, to: root) : url.path]
        let result = try execute("/usr/bin/grep", arguments, in: root, timeout: 60)
        if result.status == 1 { return "No matches." }
        let lines = result.output.split(separator: "\n", omittingEmptySubsequences: true)
        let shown = lines.prefix(200).joined(separator: "\n")
        return truncated(lines.count > 200 ? shown + "\n… (\(lines.count - 200) more matches)" : shown)
    }

    private static func edit(_ url: URL, path: String, old: String, new: String, all: Bool) throws -> String {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { throw ToolError(message: "\(path) can't be read as text.") }
        guard !old.isEmpty else { throw ToolError(message: "old_text is empty.") }
        let count = text.components(separatedBy: old).count - 1
        if count == 0, let (edited, strategy) = looseReplace(old, with: new, in: text) {
            try edited.write(to: url, atomically: true, encoding: .utf8)
            return "Edited \(path) (1 replacement; old_text matched \(strategy)).\n" + diff(old, new)
        }
        guard count > 0 else { throw ToolError(message: "old_text was not found in \(path). Read the file and copy the text exactly.") }
        guard count == 1 || all else { throw ToolError(message: "old_text occurs \(count) times in \(path); add context or set replace_all.") }
        try text.replacingOccurrences(of: old, with: new).write(to: url, atomically: true, encoding: .utf8)
        return "Edited \(path) (\(all ? count : 1) replacement\(count == 1 || !all ? "" : "s")).\n" + diff(old, new)
    }

    /// Ways to compare lines when old_text has no exact match, from strictest to loosest.
    static let looseStrategies: [(name: String, normalize: (String) -> String)] = [
        ("ignoring trailing spaces", { line in String(line.reversed().drop { $0 == " " || $0 == "\t" || $0 == "\r" }.reversed()) }),
        ("ignoring indentation", { $0.trimmingCharacters(in: .whitespacesAndNewlines) }),
        ("ignoring quote, dash and space differences", { line in
            let map: [Character: Character] = ["\u{2018}": "'", "\u{2019}": "'", "\u{201C}": "\"", "\u{201D}": "\"", "\u{2013}": "-", "\u{2014}": "-", "\u{00A0}": " "]
            return String(line.map { map[$0] ?? $0 }).split(whereSeparator: \.isWhitespace).joined(separator: " ")
        })
    ]

    /// Replaces the one block of whole lines that matches old_text under the first strategy that finds exactly one;
    /// returns the new text and the strategy's name, or nil.
    static func looseReplace(_ old: String, with new: String, in text: String) -> (String, String)? {
        let lines = text.components(separatedBy: "\n")
        var wanted = old.components(separatedBy: "\n")
        if old.hasSuffix("\n"), wanted.count > 1 { wanted.removeLast() }
        if old.hasPrefix("\n"), wanted.count > 1 { wanted.removeFirst() }
        guard !wanted.isEmpty, wanted.count <= lines.count else { return nil }
        func indent(_ line: String) -> String { String(line.prefix { $0 == " " || $0 == "\t" }) }
        for (index, strategy) in looseStrategies.enumerated() {
            let target = wanted.map(strategy.normalize)
            guard target.contains(where: { !$0.isEmpty }) else { return nil }
            let normalized = lines.map(strategy.normalize)
            let starts = (0...(lines.count - wanted.count)).filter { Array(normalized[$0..<$0 + wanted.count]) == target }
            guard !starts.isEmpty else { continue }
            guard starts.count == 1 else { return nil }
            var result = lines
            var replacement = new.components(separatedBy: "\n")
            if old.hasSuffix("\n"), replacement.last == "" { replacement.removeLast() }
            if old.hasPrefix("\n"), replacement.first == "" { replacement.removeFirst() }
            // Matched ignoring indentation: new_text is moved to the file's indentation, as old_text was.
            let fileIndent = indent(lines[starts[0]]), oldIndent = indent(wanted[0])
            if index > 0, fileIndent != oldIndent {
                replacement = replacement.map { line in
                    line.isEmpty || !line.hasPrefix(oldIndent) ? line : fileIndent + line.dropFirst(oldIndent.count)
                }
            }
            // Keep CRLF line endings when the matched lines had them.
            if lines[starts[0]].hasSuffix("\r") { replacement = replacement.map { $0.hasSuffix("\r") ? $0 : $0 + "\r" } }
            result.replaceSubrange(starts[0]..<starts[0] + wanted.count, with: replacement)
            return (result.joined(separator: "\n"), strategy.name)
        }
        return nil
    }

    /// Compact -/+ view of a replacement.
    static func diff(_ old: String, _ new: String) -> String {
        let removed = old.components(separatedBy: "\n").map { "- " + $0 }
        let added = new.components(separatedBy: "\n").map { "+ " + $0 }
        return truncated((removed + added).joined(separator: "\n"), limit: 6_000, head: 3_000)
    }

    // MARK: - Shell

    /// Runs a shell command in the workspace with the user's login environment.
    static func runCommand(_ command: String, in root: URL, timeout: Int) async throws -> String {
#if os(macOS)
        let seconds = TimeInterval(min(max(timeout, 1), 600))
        let result = try await Task.detached { try execute("/bin/zsh", ["-lc", command], in: root, timeout: seconds) }.value
        var output = result.output.isEmpty ? "(no output)" : truncatedSaving(result.output)
        if result.timedOut { output += "\n(stopped after \(Int(seconds)) seconds)" }
        return output + "\nExit code: \(result.status)"
#else
        throw ToolError(message: "Shell commands are only available on the Mac.")
#endif
    }

    private struct ExecutionResult {
        var output: String
        var status: Int32
        var timedOut = false
    }

    private static func execute(_ executable: String, _ arguments: [String], in root: URL, timeout: TimeInterval) throws -> ExecutionResult {
#if os(macOS)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = arguments
        process.currentDirectoryURL = root
        process.standardInput = FileHandle.nullDevice
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        // Read while running so a full pipe can't block the process.
        var data = Data()
        let reader = DispatchQueue(label: "agent.output")
        let done = DispatchSemaphore(value: 0)
        reader.async {
            data = pipe.fileHandleForReading.readDataToEndOfFile()
            done.signal()
        }
        var timedOut = false
        let deadline = Date().addingTimeInterval(timeout)
        while process.isRunning {
            if Date() > deadline || Task.isCancelled {
                timedOut = Date() > deadline
                process.terminate()
                break
            }
            Thread.sleep(forTimeInterval: 0.05)
        }
        process.waitUntilExit()
        done.wait()
        return ExecutionResult(output: String(decoding: data, as: UTF8.self), status: process.terminationStatus, timedOut: timedOut)
#else
        throw ToolError(message: "Not available on this device.")
#endif
    }

    /// Output of a git command in the workspace ("" when it fails).
    static func git(_ arguments: [String], in root: URL) -> String {
        guard let result = try? execute("/usr/bin/git", arguments, in: root, timeout: 15), result.status == 0 else { return "" }
        return result.output.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Files of a folder that isn't a git repository, without build and dependency folders.
    static func files(in root: URL, limit: Int) -> [String] {
        guard let enumerator = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey]) else { return [] }
        var files: [String] = []
        for case let item as URL in enumerator {
            if skipped.contains(item.lastPathComponent) || item.lastPathComponent.hasPrefix(".") {
                enumerator.skipDescendants()
                continue
            }
            if (try? item.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
                files.append(relative(item, to: root))
                if files.count >= limit { break }
            }
        }
        return files
    }

    /// Where full command output too long to return is saved, for read_file and search_files.
    static let outputFolder = FileManager.default.temporaryDirectory.appendingPathComponent("agent-output", isDirectory: true)

    /// Keeps the head and tail of long command output and saves all of it to a file named in the result.
    static func truncatedSaving(_ text: String, limit: Int = outputLimit) -> String {
        guard text.count > limit else { return text }
        let file = outputFolder.appendingPathComponent("output-\(UUID().uuidString.prefix(8)).txt")
        let saved = (try? FileManager.default.createDirectory(at: outputFolder, withIntermediateDirectories: true)) != nil
            && (try? text.write(to: file, atomically: true, encoding: .utf8)) != nil
        let note = saved ? "\n(Full output, \(text.count) characters, saved to \(file.standardizedFileURL.resolvingSymlinksInPath().path): read_file or search_files it for the cut part.)" : ""
        return truncated(text, limit: limit, head: min(outputHead, limit / 3)) + note
    }

    /// Long tool output keeps its start, where the first errors are, and its end, where the result is.
    /// Same limits and note as Android's ToolOutput.
    static let outputLimit = 20_000
    static let outputHead = 6_000

    static func truncated(_ text: String, limit: Int = outputLimit, head: Int = outputHead) -> String {
        guard text.count > limit else { return text }
        let tail = limit - head
        let omitted = text.count - head - tail
        let middle = text.dropFirst(head).dropLast(tail)
        let lines = middle.filter { $0 == "\n" }.count
        return String(text.prefix(head)) + "\n[… \(omitted) characters (\(lines) lines) left out …]\n" + String(text.suffix(tail))
    }
}

/// The way into agent mode from a normal chat on the Mac: the model asks, the user picks a folder or says not now.
/// The chat never switches without that answer.
enum WorkOnFolder {
    static let name = "work_on_folder"
    static let definition = AgentTools.function(name, "Ask the user to switch this chat to agent mode, to work with files or run commands in a folder. Use only when the request needs them.", [
        "path": ["type": "string", "description": "A folder the user named, if any."],
        "reason": ["type": "string", "description": "One short sentence on what you would do there."]
    ], required: ["reason"])

    /// What a normal chat is told, so a model asks for a folder instead of promising to copy a file it can't touch.
    static let systemPrompt = "In this chat you can't read, write, copy or move the user's files or run commands. When a request needs that (saving or copying a file somewhere, opening a folder, running something), call work_on_folder right away instead of saying you will do it; if the user says not now, say plainly what they can do themselves. Never write that you are copying, saving or running something without a tool doing it."

    static let declined = "The user said not now: this chat has no folder. Answer as well as you can without files or commands, and don't ask for a folder again for this request."

    static func accepted(_ folder: URL) -> String {
        "The user chose \(folder.path). This chat is now in agent mode with tools for files and commands there. Carry on with the request."
    }

    /// The folder to suggest: one the model passed if it exists, else the last folder an agent worked in.
    static func suggestion(path: String?, last: String?) -> URL? {
        for candidate in [path, last] {
            guard var path = candidate?.trimmingCharacters(in: .whitespacesAndNewlines), !path.isEmpty else { continue }
            path = (path as NSString).expandingTildeInPath
            var isDirectory: ObjCBool = false
            if FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory), isDirectory.boolValue {
                return URL(fileURLWithPath: path, isDirectory: true).standardizedFileURL
            }
        }
        return nil
    }
}
