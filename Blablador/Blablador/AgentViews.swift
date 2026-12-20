import SwiftUI
#if os(macOS)
import AppKit
#endif

/// Tool calls of an agent reply; tap one to see its output or diff.
struct AgentStepsView: View {
    let steps: [AgentStep]
    /// Undo or redo a step's file change.
    var onToggleChange: ((UUID) -> Void)?
    @State private var expanded: Set<UUID> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(steps) { step in
                VStack(alignment: .leading, spacing: 4) {
                    Button {
                        if expanded.contains(step.id) { expanded.remove(step.id) } else { expanded.insert(step.id) }
                    } label: {
                        HStack(spacing: 8) {
                            icon(step)
                                .frame(width: 16)
                            Text(step.title)
                                .scaledFont(.caption, design: .monospaced)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .foregroundStyle(step.state == .denied ? .secondary : .primary)
                            Spacer(minLength: 0)
                            if !step.detail.isEmpty {
                                Image(systemName: expanded.contains(step.id) ? "chevron.down" : "chevron.right")
                                    .scaledFont(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    if expanded.contains(step.id), let change = step.change {
                        FileChangeView(change: change, onUndo: onToggleChange.map { toggle in { toggle(step.id) } })
                            .frame(maxHeight: 360)
                    } else if expanded.contains(step.id), step.tool == "python", let run = PythonRun(step.detail) {
                        PythonRunView(run: run)
                    } else if expanded.contains(step.id), !step.detail.isEmpty {
                        ScrollView([.horizontal, .vertical]) {
                            Text(highlighted(step.detail))
                                .scaledFont(.caption2, design: .monospaced)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(8)
                        }
                        .frame(maxHeight: 260)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
                    }
                }
                .padding(.vertical, 3)
            }
        }
        .padding(10)
        .background(Theme.surface.opacity(0.5), in: RoundedRectangle(cornerRadius: 12))
    }

    @ViewBuilder
    private func icon(_ step: AgentStep) -> some View {
        switch step.state {
        case .running: ProgressView().controlSize(.mini)
        case .done: Image(systemName: symbol(step.tool)).foregroundStyle(Theme.gradient)
        case .failed: Image(systemName: "xmark.circle").foregroundStyle(.red)
        case .denied: Image(systemName: "hand.raised").foregroundStyle(.secondary)
        }
    }

    private func symbol(_ tool: String) -> String {
        switch tool {
        case "list_files": "folder"
        case "read_file": "doc.text"
        case "search_files": "magnifyingglass"
        case "write_file": "doc.badge.plus"
        case "edit_file": "pencil"
        case "mcp": "puzzlepiece.extension"
        case "python": "chart.xyaxis.line"
        default: "terminal"
        }
    }

    /// Colors diff lines.
    private func highlighted(_ text: String) -> AttributedString {
        var result = AttributedString()
        for (index, line) in text.components(separatedBy: "\n").enumerated() {
            var part = AttributedString((index > 0 ? "\n" : "") + line)
            if line.hasPrefix("+ ") { part.foregroundColor = .green }
            if line.hasPrefix("- ") { part.foregroundColor = .red }
            result += part
        }
        return result
    }
}

/// Composer chip for the agent's folder.
struct WorkspaceChip: View {
    @EnvironmentObject private var store: ChatStore
    @State private var showOverview = false

    var body: some View {
        if let folder = store.workspace {
            Menu {
                Toggle("Run commands without asking", isOn: Binding(
                    get: { store.allowsCommands },
                    set: { store.allowsCommands = $0 }
                ))
                .disabled(store.currentID == nil)
#if os(macOS)
                Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([folder]) }
                Button("Change folder…") { if let url = chooseWorkspace() { store.workspace = url } }
#endif
                Button("What the agent knows about it…") { showOverview = true }
                Divider()
                Button("Stop working in this folder", role: .destructive) { store.workspace = nil }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "terminal")
                    Text("Agent · \(folder.lastPathComponent)")
                    Image(systemName: "chevron.down").imageScale(.small)
                }
                .scaledFont(.caption, weight: .medium)
                .foregroundStyle(.white)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(Theme.gradient, in: Capsule())
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .fixedSize()
            .help(folder.path)
            .sheet(isPresented: $showOverview) {
                NavigationStack { ProjectOverviewView(folder: folder) }
#if os(macOS)
                    .frame(minWidth: 640, minHeight: 520)
#endif
            }
            .padding(.leading, 8)
            .padding(.top, 4)
        }
    }
}

/// Asks before a tool runs: a shell command, a connected service, a new event… "Always allow" changes the rule in Settings → Permissions.
struct CommandApprovalCard: View {
    let approval: ChatStore.CommandApproval
    let onAnswer: (ChatStore.ApprovalChoice) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label { Text(approval.title) } icon: { ToolIcon(name: approval.icon, size: 20) }
                .scaledFont(.subheadline, weight: .semibold)
            ScrollView(.horizontal, showsIndicators: false) {
                Text(approval.detail)
                    .scaledFont(.callout, design: .monospaced)
                    .textSelection(.enabled)
                    .padding(8)
            }
            .background(Theme.background, in: RoundedRectangle(cornerRadius: 8))
            HStack {
                Button("Deny", role: .cancel) { onAnswer(.deny) }
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Menu("Allow more") {
                    Button("Allow for this chat") { onAnswer(.chat) }
                    Button("Always allow") { onAnswer(.always) }
                }
                .fixedSize()
                Button(approval.confirm) { onAnswer(.once) }
                    .keyboardShortcut(.defaultAction)
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding(12)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.gradient, lineWidth: 1.5))
        .padding(.horizontal)
        .frame(maxWidth: 800)
    }
}

#if os(macOS)
/// The model asked to work in a folder (work_on_folder). Nothing changes until the user answers here.
struct FolderOfferCard: View {
    let offer: ChatStore.FolderOffer
    let onAnswer: (URL?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label { Text("Work on this in a folder?") } icon: { ToolIcon(name: "folder.badge.gearshape", size: 20) }
                .scaledFont(.subheadline, weight: .semibold)
            if !offer.reason.isEmpty {
                Text(offer.reason).scaledFont(.callout)
            }
            Text(offer.suggested.map { "Agent mode can read, edit and run commands in \($0.path)." }
                 ?? "Agent mode can read, edit and run commands in a folder you choose.")
                .scaledFont(.caption)
                .foregroundStyle(.secondary)
            HStack {
                Button("Not now", role: .cancel) { onAnswer(nil) }
                    .keyboardShortcut(.cancelAction)
                Spacer()
                if let folder = offer.suggested {
                    Button("Choose another…") { if let url = chooseWorkspace() { onAnswer(url) } }
                    Button("Use this folder") { onAnswer(folder) }
                        .keyboardShortcut(.defaultAction)
                        .buttonStyle(.borderedProminent)
                } else {
                    Button("Choose a folder…") { if let url = chooseWorkspace() { onAnswer(url) } }
                        .keyboardShortcut(.defaultAction)
                        .buttonStyle(.borderedProminent)
                }
            }
        }
        .padding(12)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.gradient, lineWidth: 1.5))
        .padding(.horizontal)
        .frame(maxWidth: 800)
    }
}

/// Folder picker for agent mode.
@MainActor
func chooseWorkspace() -> URL? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.canCreateDirectories = true
    panel.prompt = "Work Here"
    panel.message = "Choose the folder the agent may read, edit and run commands in."
    return panel.runModal() == .OK ? panel.url : nil
}
#endif

/// A Python step's detail split into the code that ran and what it printed.
struct PythonRun {
    static let separator = "\n\n───\n\n"
    let code: String
    let output: String

    /// Nil while the step is running and its detail is only the code.
    init?(_ detail: String) {
        guard let range = detail.range(of: Self.separator) else { return nil }
        code = String(detail[..<range.lowerBound])
        output = String(detail[range.upperBound...])
    }
}

/// The code and its output in separate panes; the code can be copied or saved as a .py file.
struct PythonRunView: View {
    let run: PythonRun

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Text("Code").scaledFont(.caption2).foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Button { Clipboard.copy(run.code) } label: { Image(systemName: "doc.on.doc") }
                    .help("Copy the code")
                if let file = scriptFile {
                    ShareLink(item: file) { Image(systemName: "square.and.arrow.down") }
                        .help("Save the code as a .py file")
                }
            }
            .buttonStyle(.plain)
            .scaledFont(.caption)
            pane(run.code, maxHeight: 220)
            Text("Output").scaledFont(.caption2).foregroundStyle(.secondary)
            pane(run.output.isEmpty ? "(no output)" : run.output, maxHeight: 180)
        }
    }

    private func pane(_ text: String, maxHeight: CGFloat) -> some View {
        ScrollView([.horizontal, .vertical]) {
            Text(text)
                .scaledFont(.caption2, design: .monospaced)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(8)
        }
        .frame(maxHeight: maxHeight)
        .fixedSize(horizontal: false, vertical: true)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
    }

    /// The code in a temporary script.py, for the share sheet or Save.
    private var scriptFile: URL? {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("python-\(abs(run.code.hashValue))")
        let url = folder.appendingPathComponent("script.py")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Data(run.code.utf8).write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }
}
