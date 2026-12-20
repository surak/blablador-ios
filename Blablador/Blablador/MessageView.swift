import UniformTypeIdentifiers
import SwiftUI
#if os(iOS)
import UIKit
#endif

/// Lets images in the chat start an edit in the composer.
struct ImageEditAction {
    var edit: ((String) -> Void)?
    /// Starts a new video from this video's last frame.
    var continueVideo: ((String) -> Void)?
}

private struct ImageEditKey: EnvironmentKey {
    static let defaultValue = ImageEditAction()
}

extension EnvironmentValues {
    var editImage: ImageEditAction {
        get { self[ImageEditKey.self] }
        set { self[ImageEditKey.self] = newValue }
    }
}

/// Small "Edit" button laid over an image.
private struct EditImageButton: View {
    let name: String
    @Environment(\.editImage) private var editImage

    var body: some View {
        if let edit = editImage.edit {
            Button {
                edit(name)
            } label: {
                Label("Edit", systemImage: "paintbrush.pointed.fill")
                    .scaledFont(.caption, weight: .semibold)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(.black.opacity(0.55), in: Capsule())
            }
            .buttonStyle(.plain)
            .padding(8)
            .accessibilityLabel("Edit image")
        }
    }
}

struct MessageView: View {
    let message: ChatMessage

    /// "Draw it again", "Edit it again", "Say it again", "Make it again" — what asking again does for this reply,
    /// or nil for a reply in words, which is regenerated.
    static func againTitle(for message: ChatMessage) -> String? {
        switch message.task {
        case "generate_image": return "Draw it again"
        case "edit_image": return "Edit it again"
        case "generate_speech": return "Say it again"
        case "generate_video": return "Make it again"
        default: return nil
        }
    }
    let isLast: Bool
    let isStreaming: Bool
    @ObservedObject var synthesizer: SpeechSynthesizer
    var models: [RemoteModel] = []
    /// Regenerates the reply, with another model when one is given.
    let onRegenerate: (String?) -> Void
    var onEdit: (String) -> Void = { _ in }
    var onShowVersion: (Int) -> Void = { _ in }

    @EnvironmentObject private var store: ChatStore
    @State private var copied = false
    @State private var selectingText = false
    @State private var editing = false
    @State private var exportFile: OfficeFile?

    private func export(_ kind: OfficeFile.Kind) {
        exportFile = OfficeFile(kind: kind, markdown: message.content)
    }

    private func open(_ kind: OfficeFile.Kind) {
        guard let file = OfficeFile(kind: kind, markdown: message.content) else { return }
        DocumentExport.open(file, name: DocumentExport.fileName(for: message.content))
    }

    private func copyForDocs() {
        DocumentExport.copyFormatted(message.content)
        copied = true
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            copied = false
        }
    }

    var body: some View {
        content
            .sheet(isPresented: $selectingText) {
                SelectTextView(text: message.content)
            }
            .sheet(isPresented: $editing) {
                EditMessageView(text: message.content) { onEdit($0) }
            }
    }

    @ViewBuilder
    private var content: some View {
        switch message.role {
        case .user:
            HStack {
                Spacer(minLength: 48)
                VStack(alignment: .trailing, spacing: 6) {
                    if !message.images.isEmpty {
                        HStack(spacing: 6) {
                            ForEach(message.images, id: \.self) { name in
                                ImageThumbnail(name: name, size: message.images.count == 1 ? 180 : 100)
                            }
                        }
                    }
                    ForEach(message.documents) { document in
                        DocumentChip(document: document)
                    }
                    if !message.mentions.isEmpty {
                        MentionChips(mentions: message.mentions)
                    }
                    // A question that was asked aside (/btw) says which chat it came from.
                    if let asideOf = message.asideOf {
                        Label("Asked aside in “\(asideOf)”", systemImage: "bubble.left.and.text.bubble.right")
                            .scaledFont(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    if !message.content.isEmpty {
                        Text(message.content)
                            .scaledFont(.body)
                            .textSelection(.enabled)
                            .contextMenu {
                                Button { editing = true } label: { Label("Edit", systemImage: "pencil") }
                                    .disabled(isStreaming)
                                Button { Clipboard.copy(message.content) } label: { Label("Copy", systemImage: "doc.on.doc") }
                            }
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 20))
                    }
                    HStack(spacing: 14) {
                        if !message.alternatives.isEmpty {
                            VersionSwitcher(message: message, onShow: onShowVersion)
                        }
                        if !message.content.isEmpty {
                            Button { editing = true } label: { Image(systemName: "pencil") }
                                .buttonStyle(.plain)
                                .scaledFont(.caption)
                                .foregroundStyle(.secondary)
                                .accessibilityLabel("Edit")
                        }
                    }
                    .disabled(isStreaming)
                }
            }
        case .assistant, .system:
            HStack(alignment: .top, spacing: 12) {
                AvatarView(isActive: isLast && isStreaming)
                VStack(alignment: .leading, spacing: 10) {
                    // One line, kept for the whole reply while it is written: a status that came and went, or wrapped a
                    // long search query onto three lines, moved everything under it at every step.
                    if let status = message.status ?? (isLast && isStreaming ? "" : nil) {
                        Label(status.isEmpty ? " " : status, systemImage: status.hasPrefix("Search") ? "globe" : status.contains("image") ? "paintbrush.pointed" : status.hasPrefix("Speaking") ? "waveform" : status.contains("nowledge") ? "books.vertical" : status.hasPrefix("Running") || status.hasPrefix("Waiting") ? "terminal" : "ellipsis")
                            .scaledFont(.subheadline)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .symbolEffect(.pulse)
                            .opacity(status.isEmpty ? 0 : 1)
                            .accessibilityHidden(status.isEmpty)
                    }
                    if !message.plan.isEmpty {
                        PlanCard(items: message.plan)
                    }
                    if !message.reasoning.isEmpty {
                        ThinkingView(text: message.reasoning, isThinking: isLast && isStreaming && message.content.isEmpty)
                    }
                    if !message.webImages.isEmpty {
                        WebImagesView(images: message.webImages)
                    }
                    ForEach(message.images, id: \.self) { name in
                        GeneratedImage(name: name, request: message.request)
                    }
                    ForEach(message.documents) { document in
                        if document.name.lowercased().hasSuffix(".ply") {
                            SavedRoomModel(document: document)
                        } else {
                            DocumentChip(document: document)
                        }
                    }
                    ForEach(message.audio, id: \.self) { name in
                        SpeechClip(name: name)
                    }
                    ForEach(message.videos, id: \.self) { name in
                        VideoClip(name: name)
                    }
                    if !message.steps.isEmpty {
                        AgentStepsView(steps: message.steps) { store.toggleChange($0, in: message.id) }
                        ChangesSummary(message: message)
                    }
                    if message.content.isEmpty {
                        // Only while this reply is being written; a finished empty reply shows nothing moving.
                        if isLast && isStreaming && message.status == nil && message.images.isEmpty && message.audio.isEmpty && message.videos.isEmpty && message.steps.isEmpty && message.reasoning.isEmpty { TypingIndicator() }
                    } else if message.isError {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Image(systemName: "exclamationmark.triangle")
                            Text(message.content)
                                .scaledFont(.body)
                                .textSelection(.enabled)
                        }
                        .foregroundStyle(.red)
                    } else {
                        MarkdownText(text: message.content).equatable()
                    }
                    if let notice = message.notice, !(isLast && isStreaming) {
                        Text(notice)
                            .scaledFont(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    ForEach(message.skillsUsed, id: \.self) { name in
                        Label("Used skill: \(name)", systemImage: "wand.and.stars")
                            .scaledFont(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    ForEach(message.remembered, id: \.self) { fact in
                        Label("Remembered: \(fact)", systemImage: "brain")
                            .scaledFont(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    ForEach(message.forgotten, id: \.self) { fact in
                        Label("Forgot: \(fact)", systemImage: "brain")
                            .scaledFont(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    ForEach(message.suggestedSkills) { skill in
                        SuggestedSkillCard(skill: skill)
                    }
                    if !message.citations.isEmpty {
                        CitationsView(citations: message.citations)
                    }
                    if !message.sources.isEmpty {
                        SourcesView(sources: message.sources)
                    }
                    if !(isLast && isStreaming) && (!message.content.isEmpty || !message.images.isEmpty || !message.audio.isEmpty || !message.videos.isEmpty) {
                        actions
                    }
                    if let trace = message.trace, !(isLast && isStreaming) {
                        TraceLine(trace: trace, messageID: message.id)
                    }
                }
                Spacer(minLength: 0)
            }
        }
    }

    private var actions: some View {
        HStack(spacing: 18) {
            Button {
                if let audio = message.audio.last {
                    AudioStore.copyToClipboard(audio)
                } else {
                    Clipboard.copy(message.content)
                }
                copied = true
                Task {
                    try? await Task.sleep(for: .seconds(1.5))
                    copied = false
                }
            } label: {
                Image(systemName: copied ? "checkmark" : "doc.on.doc")
            }
            .accessibilityLabel(message.audio.isEmpty ? "Copy" : "Copy audio")
            .help(message.audio.isEmpty ? "Copy the answer as text" : "Copy the audio")

            if message.audio.isEmpty {
                Button {
                    synthesizer.toggle(message)
                } label: {
                    Image(systemName: synthesizer.speakingID == message.id ? "stop.circle" : "speaker.wave.2")
                }
                .accessibilityLabel("Read aloud")
                .help("Read the answer aloud")

                // On the Mac the answer itself is selectable, so a sheet to select it in only copied what Copy copies.
                #if os(iOS)
                Button {
                    selectingText = true
                } label: {
                    Image(systemName: "selection.pin.in.out")
                }
                .accessibilityLabel("Select text")
                #endif
            }

            if message.audio.isEmpty {
                ShareLink(item: message.content) {
                    Image(systemName: "square.and.arrow.up")
                }
                .help("Share the answer with another app")
                Menu {
                    Button { copyForDocs() } label: {
                        Label("Copy for Google Docs or Word", systemImage: "doc.on.clipboard")
                    }
                    Section("Save as a file") {
                        Button { export(.docx) } label: {
                            Label("Word document…", systemImage: "doc.richtext")
                        }
                        if !DocumentExport.tables(message.content).isEmpty {
                            Button { export(.xlsx) } label: {
                                Label("Excel spreadsheet…", systemImage: "tablecells")
                            }
                        }
                        Button { export(.pptx) } label: {
                            Label("PowerPoint slides…", systemImage: "rectangle.on.rectangle")
                        }
                    }
                    Section("Open in an app") {
                        Button { open(.docx) } label: {
                            Label("Open as Word document", systemImage: "arrow.up.forward.app")
                        }
                        if !DocumentExport.tables(message.content).isEmpty {
                            Button { open(.xlsx) } label: {
                                Label("Open as spreadsheet", systemImage: "arrow.up.forward.app")
                            }
                        }
                        Button { open(.pptx) } label: {
                            Label("Open as slides", systemImage: "arrow.up.forward.app")
                        }
                    }
                } label: {
                    Image(systemName: "arrow.down.doc")
                }
                // A click opens the menu. It used to copy with formatting instead, the menu only on a long press, so
                // the button looked like a second Copy and Word, Excel and PowerPoint were never seen.
                .menuIndicator(.hidden)
                .fixedSize()
                .accessibilityLabel("Export as a document")
                .help("Export: save as Word, Excel or PowerPoint, or copy with formatting for Google Docs or Word")
                .fileExporter(isPresented: Binding(get: { exportFile != nil }, set: { if !$0 { exportFile = nil } }),
                              document: exportFile, contentType: exportFile?.contentType ?? .data,
                              defaultFilename: DocumentExport.fileName(for: message.content) + "." + (exportFile?.kind.rawValue ?? "docx")) { _ in exportFile = nil }
            } else {
                #if os(iOS)
                Button {
                    AudioStore.presentShareSheet(message.audio)
                } label: {
                    Image(systemName: "square.and.arrow.up")
                }
                .accessibilityLabel("Share audio")
                #else
                ShareLink(items: message.audio.map(SpeechAudio.init),
                          preview: { _ in SharePreview("Blablador speech") }) {
                    Image(systemName: "square.and.arrow.up")
                }
                .accessibilityLabel("Share audio")
                #endif
            }

            if isLast {
                // A picture, a voice or a video is asked for again, not regenerated: the same request makes a new
                // one, on the same picture for an edit. Regenerate stays for replies in words.
                Menu {
                    if let title = MessageView.againTitle(for: message) {
                        Button { onRegenerate(nil) } label: { Label(title, systemImage: "arrow.clockwise") }
                    } else {
                        Button { onRegenerate(nil) } label: { Label("Regenerate", systemImage: "arrow.clockwise") }
                        if !models.isEmpty {
                            Section("Regenerate with") {
                                ForEach(models) { model in
                                    Button(model.displayName) { onRegenerate(model.id) }
                                }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "arrow.clockwise")
                } primaryAction: {
                    onRegenerate(nil)
                }
                .menuIndicator(.hidden)
                .fixedSize()
                .accessibilityLabel(MessageView.againTitle(for: message) ?? "Regenerate")
                .help(MessageView.againTitle(for: message) ?? "Answer again")
            }

            if !message.alternatives.isEmpty {
                VersionSwitcher(message: message, onShow: onShowVersion)
                    .disabled(isStreaming)
            }
        }
        .buttonStyle(.plain)
        .scaledFont(.subheadline)
        .foregroundStyle(.secondary)
    }
}

/// "‹ 2/3 ›" for a message with earlier or later versions.
struct VersionSwitcher: View {
    let message: ChatMessage
    let onShow: (Int) -> Void

    var body: some View {
        let versions = (message.alternatives.map { $0[0].version } + [message.version]).sorted()
        let position = (versions.firstIndex(of: message.version) ?? 0) + 1
        HStack(spacing: 6) {
            Button { onShow(-1) } label: { Image(systemName: "chevron.left") }
                .disabled(position == 1)
                .accessibilityLabel("Previous version")
            Text("\(position)/\(versions.count)")
                .monospacedDigit()
            Button { onShow(1) } label: { Image(systemName: "chevron.right") }
                .disabled(position == versions.count)
                .accessibilityLabel("Next version")
        }
        .buttonStyle(.plain)
        .scaledFont(.caption)
        .foregroundStyle(.secondary)
    }
}

/// Changes a message and sends it again; the old version stays.
private struct EditMessageView: View {
    @State var text: String
    let onSend: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            TextEditor(text: $text)
                .scaledFont(.body)
                .padding(.horizontal)
                .navigationTitle("Edit message")
#if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
#endif
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Send") {
                            onSend(text)
                            dismiss()
                        }
                        .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
        }
#if os(macOS)
        .frame(minWidth: 500, minHeight: 300)
#endif
    }
}

/// The Blablador dog from the app icon.
private struct AvatarView: View {
    let isActive: Bool
    @State private var pulse = false

    var body: some View {
        Image("Avatar")
            .resizable()
            .interpolation(.high)
            .frame(width: 28, height: 28)
            .opacity(isActive && pulse ? 0.45 : 1)
            .animation(isActive ? .easeInOut(duration: 0.7).repeatForever() : .default, value: pulse)
            .onChange(of: isActive, initial: true) { _, active in pulse = active }
            .accessibilityHidden(true)
    }
}

private struct ImageThumbnail: View {
    let name: String
    let size: CGFloat
    @State private var showViewer = false
    @Environment(\.editImage) private var editImage

    var body: some View {
        StoredImage(name: name, maxPixelSize: 600)
            .scaledToFill()
            .frame(width: size, height: size)
            .clipShape(RoundedRectangle(cornerRadius: 16))
            .contentShape(Rectangle())
            .onTapGesture { showViewer = true }
            .overlay(alignment: .bottomTrailing) { EditImageButton(name: name) }
            .sheet(isPresented: $showViewer) { ImageViewer(name: name).environment(\.editImage, editImage) }
    }
}

private struct GeneratedImage: View {
    let name: String
    /// What the picture was asked for, shown under it so it can be read and changed.
    let request: String?
    @State private var showViewer = false
    @Environment(\.editImage) private var editImage

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            StoredImage(name: name)
                .frame(maxWidth: 420)
                .clipShape(RoundedRectangle(cornerRadius: 16))
                .onTapGesture { showViewer = true }
                .overlay(alignment: .bottomTrailing) { EditImageButton(name: name) }
                .sheet(isPresented: $showViewer) { ImageViewer(name: name).environment(\.editImage, editImage) }
            HStack(spacing: 14) {
                ImageActions(name: name)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .foregroundStyle(.secondary)
            .padding(.leading, 4)
            if let request, !request.isEmpty {
                Text(request.split(separator: "\n").joined(separator: " · "))
                    .scaledFont(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(3)
                    .textSelection(.enabled)
                    .padding(.leading, 4)
                    .accessibilityLabel("Asked for: \(request)")
            }
        }
    }
}

/// Download (Save to Photos on iPhone and iPad, a file on the Mac), copy and share for a stored image.
private struct ImageActions: View {
    let name: String
    @State private var done: String?

    var body: some View {
        Button(action: download) {
#if os(iOS)
            Label(done == "saved" ? "Saved" : "Save to Photos", systemImage: done == "saved" ? "checkmark" : "square.and.arrow.down")
#else
            Label(done == "saved" ? "Saved" : "Download", systemImage: done == "saved" ? "checkmark" : "square.and.arrow.down")
#endif
        }
        .help("Save the image")
        Button(action: copy) {
            Label(done == "copied" ? "Copied" : "Copy", systemImage: done == "copied" ? "checkmark" : "doc.on.doc")
        }
        .help("Copy the image")
        ShareLink(item: ImageStore.url(for: name)) {
            Label("Share", systemImage: "square.and.arrow.up")
        }
        .help("Share the image")
    }

    private func flash(_ state: String) {
        done = state
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            if done == state { done = nil }
        }
    }

    private func download() {
        guard let data = ImageStore.data(for: name) else { return }
#if os(iOS)
        guard let image = UIImage(data: data) else { return }
        UIImageWriteToSavedPhotosAlbum(image, nil, nil, nil)
        flash("saved")
#else
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "Blablador image." + (name as NSString).pathExtension
        panel.directoryURL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
        guard panel.runModal() == .OK, let url = panel.url else { return }
        if (try? data.write(to: url, options: .atomic)) != nil { flash("saved") }
#endif
    }

    private func copy() {
        guard let data = ImageStore.data(for: name) else { return }
#if os(iOS)
        guard let image = UIImage(data: data) else { return }
        UIPasteboard.general.image = image
#else
        guard let image = NSImage(data: data) else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([image])
#endif
        flash("copied")
    }
}

/// Full-size image with share and save.
struct ImageViewer: View {
    let name: String
    @Environment(\.dismiss) private var dismiss
    @Environment(\.editImage) private var editImage

    var body: some View {
        NavigationStack {
            ZoomableImage(name: name)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Done") { dismiss() }
                    }
                    ToolbarItemGroup(placement: .primaryAction) {
                        if let edit = editImage.edit {
                            Button {
                                dismiss()
                                edit(name)
                            } label: {
                                Label("Edit", systemImage: "paintbrush.pointed")
                            }
                        }
                        ImageActions(name: name)
                    }
                }
        }
#if os(macOS)
        .frame(minWidth: 600, minHeight: 600)
#endif
    }
}

/// A picture to pinch, double-tap (or double-click) and drag around, e.g. a plot with small labels.
private struct ZoomableImage: View {
    let name: String
    @State private var scale: CGFloat = 1
    @State private var lastScale: CGFloat = 1
    @State private var offset: CGSize = .zero
    @State private var lastOffset: CGSize = .zero

    private static let maxScale: CGFloat = 8

    var body: some View {
        GeometryReader { geometry in
            StoredImage(name: name, maxPixelSize: nil)
                .frame(width: geometry.size.width, height: geometry.size.height)
                .scaleEffect(scale)
                .offset(offset)
                .frame(width: geometry.size.width, height: geometry.size.height)
                .contentShape(Rectangle())
                .clipped()
                .gesture(
                    MagnifyGesture()
                        .onChanged { value in scale = min(max(lastScale * value.magnification, 1), Self.maxScale) }
                        .onEnded { _ in
                            lastScale = scale
                            if scale == 1 { reset() }
                        }
                        .simultaneously(with: DragGesture()
                            .onChanged { value in
                                guard scale > 1 else { return }
                                offset = CGSize(width: lastOffset.width + value.translation.width, height: lastOffset.height + value.translation.height)
                            }
                            .onEnded { _ in lastOffset = offset })
                )
                .onTapGesture(count: 2) { location in
                    withAnimation(.spring(duration: 0.3)) {
                        if scale > 1 {
                            reset()
                        } else {
                            // Zoom in on the point that was tapped.
                            scale = 3
                            lastScale = 3
                            offset = CGSize(width: (geometry.size.width / 2 - location.x) * 2, height: (geometry.size.height / 2 - location.y) * 2)
                            lastOffset = offset
                        }
                    }
                }
        }
        .background(Color.black)
        .toolbar {
            ToolbarItemGroup(placement: .secondaryAction) {
                Button { zoom(by: 1.5) } label: { Label("Zoom In", systemImage: "plus.magnifyingglass") }
                    .keyboardShortcut("+", modifiers: .command)
                Button { zoom(by: 1 / 1.5) } label: { Label("Zoom Out", systemImage: "minus.magnifyingglass") }
                    .keyboardShortcut("-", modifiers: .command)
                Button { withAnimation { reset() } } label: { Label("Fit to Window", systemImage: "arrow.up.left.and.down.right.magnifyingglass") }
                    .keyboardShortcut("0", modifiers: .command)
                    .disabled(scale == 1)
            }
        }
    }

    private func zoom(by factor: CGFloat) {
        withAnimation(.spring(duration: 0.3)) {
            scale = min(max(scale * factor, 1), Self.maxScale)
            lastScale = scale
            if scale == 1 { reset() }
        }
    }

    private func reset() {
        scale = 1
        lastScale = 1
        offset = .zero
        lastOffset = .zero
    }
}

private struct SourcesView: View {
    let sources: [SearchResult]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Array(sources.enumerated()), id: \.offset) { index, source in
                    if let url = URL(string: source.url), SafeLinks.allows(url) {
                        Link(destination: url) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(source.title)
                                    .scaledFont(.caption, weight: .medium)
                                    .lineLimit(2)
                                    .multilineTextAlignment(.leading)
                                    .foregroundStyle(.primary)
                                Spacer(minLength: 0)
                                Text("\(index + 1) · \(url.host() ?? source.url)")
                                    .scaledFont(.caption2)
                                    .lineLimit(1)
                                    .foregroundStyle(.secondary)
                            }
                            .padding(10)
                            .frame(width: 170, height: 72, alignment: .leading)
                            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                        }
                    }
                }
            }
        }
    }
}

/// Pictures found online, each linking to the page it is on.
private struct WebImagesView: View {
    let images: [WebImage]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(images, id: \.image) { image in
                    if let page = URL(string: image.url), SafeLinks.allows(page),
                       let source = URL(string: image.thumbnail ?? image.image) {
                        Link(destination: page) {
                            AsyncImage(url: source) { phase in
                                if let picture = phase.image {
                                    picture.resizable().scaledToFill()
                                } else {
                                    Theme.surface
                                }
                            }
                            .frame(width: 150, height: 150)
                            .clipShape(RoundedRectangle(cornerRadius: 12))
                        }
                        .help(image.title)
                        .accessibilityLabel(image.title)
                    }
                }
            }
        }
    }
}

private struct TypingIndicator: View {
    @State private var phase = false

    var body: some View {
        RoundedRectangle(cornerRadius: 6)
            .fill(Theme.gradient)
            .frame(width: 180, height: 12)
            .opacity(phase ? 0.9 : 0.25)
            .animation(.easeInOut(duration: 0.8).repeatForever(), value: phase)
            .onAppear { phase = true }
    }
}

/// Lightweight markdown renderer: fenced code blocks, headings, bullets and inline styles.
/// How far a table's content has been scrolled sideways.
private struct TableOffsetKey: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = nextValue() }
}

struct MarkdownText: View, Equatable {
    @Environment(\.textScale) private var textScale
    @Environment(\.dynamicTypeSize) private var textType
    let text: String
    /// One block of the text, drawn on its own: while a reply streams only its last block changes, so the
    /// blocks before it are not parsed and laid out again.
    private var single: Block?
    /// One heading, paragraph, list or quote of a text block, for the same reason.
    private var part: Part?
    /// The room a table has, measured by its own background: columns are sized from it. Not part of `==`,
    /// which only looks at the text.
    @State private var tableWidth: CGFloat = 0
    /// How far the table has been scrolled sideways, to fade the edge it still continues past.
    @State private var tableOffset: CGFloat = 0

    init(text: String) {
        self.text = text
    }

    private init(block: Block) {
        text = ""
        single = block
    }

    private init(part: Part) {
        text = ""
        self.part = part
    }

    static func == (lhs: MarkdownText, rhs: MarkdownText) -> Bool {
        lhs.text == rhs.text && lhs.single == rhs.single && lhs.part == rhs.part
    }

    private enum Block: Equatable {
        case text(String)
        case code(language: String, body: String)
        /// Text with maths, typeset with KaTeX.
        case math(String)
        /// A finished mermaid, html or svg block, shown rendered.
        case artifact(language: String, body: String)
        case table(header: [String], alignments: [HorizontalAlignment], rows: [[String]])
    }

    private static func cells(_ line: String) -> [String] {
        var row = line.trimmingCharacters(in: .whitespaces)
        if row.hasPrefix("|") { row.removeFirst() }
        if row.hasSuffix("|") && !row.hasSuffix("\\|") { row.removeLast() }
        // Split on pipes that aren't escaped as \|.
        var cells: [String] = [], current = "", previous: Character = " "
        for character in row {
            if character == "|" && previous != "\\" {
                cells.append(current)
                current = ""
            } else {
                current.append(character)
            }
            previous = character
        }
        cells.append(current)
        return cells.map { $0.replacingOccurrences(of: "\\|", with: "|").trimmingCharacters(in: .whitespaces) }
    }

    /// `|---|:--:|` style separator line; returns column alignments.
    private static func separator(_ line: String) -> [HorizontalAlignment]? {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.contains("-"), trimmed.contains("|") || trimmed.hasPrefix(":") || trimmed.hasPrefix("-"),
              trimmed.range(of: #"^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$"#, options: .regularExpression) != nil
        else { return nil }
        return cells(trimmed).map { cell in
            switch (cell.hasPrefix(":"), cell.hasSuffix(":")) {
            case (true, true): .center
            case (false, true): .trailing
            default: .leading
            }
        }
    }

    private var blocks: [Block] {
        var result: [Block] = []
        var buffer: [String] = []
        var inCode = false
        var language = ""

        func flush(closed: Bool = false) {
            guard !buffer.isEmpty else { return }
            let joined = buffer.joined(separator: "\n")
            let kind = language.lowercased().trimmingCharacters(in: .whitespaces)
            if inCode {
                result.append(closed && ["mermaid", "html", "svg"].contains(kind) ? .artifact(language: kind, body: joined) : .code(language: language, body: joined))
            } else {
                result.append(MathDetection.hasInlineMath(joined) ? .math(joined) : .text(joined))
            }
            buffer.removeAll()
        }

        let lines = text.components(separatedBy: "\n")
        var index = 0
        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                flush(closed: inCode)
                if !inCode { language = String(trimmed.dropFirst(3)) }
                inCode.toggle()
            } else if !inCode, trimmed.hasPrefix("$$") || trimmed.hasPrefix("\\["),
                      let end = Self.displayMathEnd(lines, from: index) {
                // Display maths, one or more lines, up to the closing $$ or \].
                flush()
                result.append(.math(lines[index...end].joined(separator: "\n")))
                index = end + 1
                continue
            } else if !inCode, trimmed.contains("|"), index + 1 < lines.count,
                      let alignments = Self.separator(lines[index + 1]) {
                // Table: header, separator, then rows until a line without a pipe.
                flush()
                let header = Self.cells(trimmed)
                var rows: [[String]] = []
                index += 2
                while index < lines.count, lines[index].contains("|"),
                      !lines[index].trimmingCharacters(in: .whitespaces).isEmpty {
                    rows.append(Self.cells(lines[index]))
                    index += 1
                }
                let columns = max(header.count, alignments.count)
                func pad(_ row: [String]) -> [String] { Array((row + Array(repeating: "", count: columns)).prefix(columns)) }
                result.append(.table(header: pad(header), alignments: Array((alignments + Array(repeating: .leading, count: columns)).prefix(columns)), rows: rows.map(pad)))
                continue
            } else {
                buffer.append(line)
            }
            index += 1
        }
        flush()
        return result
    }

    var body: some View {
        if let part {
            partView(part)
        } else if let single {
            render(single)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                    MarkdownText(block: block).equatable()
                }
            }
            .textSelection(.enabled)
            // About 80 characters per line at most, like a printed page; tables and code may be wider.
            .frame(maxWidth: 680 * textScale, alignment: .leading)
            // Its full height, always: next to a long "Remembered" line SwiftUI otherwise squeezed the reply on the
            // iPhone and cut it off with "…".
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    @ViewBuilder
    private func render(_ block: Block) -> some View {
                switch block {
                case let .text(body):
#if os(macOS)
                    // One Text for all paragraphs, headings and lists: on the Mac a selection cannot cross from one
                    // Text to the next, so with a Text per paragraph only one line could be selected and copied.
                    Text(selectable(Self.parts(body)))
                        .scaledFont(.body)
                        .lineSpacing(3)
                        .fixedSize(horizontal: false, vertical: true)
#else
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(Array(Self.parts(body).enumerated()), id: \.offset) { _, part in
                            MarkdownText(part: part).equatable()
                        }
                    }
#endif
                case let .code(language, body):
                    CodeBlock(language: language, code: body)
                case let .math(body):
                    WebBlock(kind: .markdown, content: body)
                case let .artifact(language, body):
                    ArtifactBlock(language: language, code: body)
                case let .table(header, alignments, rows):
                    table(header: header, alignments: alignments, rows: rows)
                }
    }

    /// Index of the line that closes display maths opened on `start`, or nil while it's still being written.
    private static func displayMathEnd(_ lines: [String], from start: Int) -> Int? {
        let first = lines[start].trimmingCharacters(in: .whitespaces)
        let close = first.hasPrefix("$$") ? "$$" : "\\]"
        if first.count > 2, first.dropFirst(2).contains(close) { return start }
        for index in (start + 1)..<lines.count where lines[index].contains(close) { return index }
        return nil
    }

    private func table(header: [String], alignments: [HorizontalAlignment], rows: [[String]]) -> some View {
        // Columns share the room the reply has instead of taking their natural width: a cell with a sentence in
        // it would otherwise push the last columns off the screen, where nothing hinted that they were there.
        let widths = Self.columnWidths(header: header, rows: rows, width: tableWidth > 0 ? tableWidth : 340,
                                       scale: textScale, type: textType)
        let content = widths.reduce(0, +)
        let edges = Self.tableEdges(content: content, room: tableWidth, offset: tableOffset)
        let moreLeft = edges.left, moreRight = edges.right
        return ScrollView(.horizontal, showsIndicators: false) {
            // Top-aligned: `.leading` alone would centre a one-line cell against a three-line one.
            Grid(alignment: Alignment(horizontal: .leading, vertical: .top), horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    ForEach(header.indices, id: \.self) { column in
                        cell(header[column], alignment: alignments[column], width: widths[column]).bold()
                    }
                }
                .background(Theme.surface)
                ForEach(rows.indices, id: \.self) { row in
                    Divider().gridCellUnsizedAxes(.horizontal)
                    GridRow {
                        ForEach(header.indices, id: \.self) { column in
                            cell(rows[row][column], alignment: alignments[column], width: widths[column])
                        }
                    }
                }
            }
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.secondary.opacity(0.3)))
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .background {
                GeometryReader { proxy in
                    Color.clear.preference(key: TableOffsetKey.self,
                                           value: proxy.frame(in: .named("tableScroll")).minX)
                }
            }
        }
        // Only a table whose columns cannot all be as wide as their longest words scrolls sideways, and then it
        // fades out where it continues, so it is plain both that there is more of it and when it has reached its end.
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .coordinateSpace(name: "tableScroll")
        .onPreferenceChange(TableOffsetKey.self) { tableOffset = $0 }
        .background {
            GeometryReader { proxy in
                Color.clear
                    .onAppear { tableWidth = proxy.size.width }
                    .onChange(of: proxy.size.width) { _, width in tableWidth = width }
            }
        }
        .mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.black.opacity(moreLeft ? 0 : 1), .black],
                               startPoint: .leading, endPoint: .trailing)
                    .frame(width: moreLeft ? 28 : 0)
                Rectangle()
                LinearGradient(colors: [.black, .black.opacity(moreRight ? 0 : 1)],
                               startPoint: .leading, endPoint: .trailing)
                    .frame(width: moreRight ? 28 : 0)
            }
        }
    }

    /// Which edges of a table still run past the room it has, so the fade goes where the table continues: the
    /// right one at first, both while it is scrolled, the left one at its end, neither when it all fits.
    static func tableEdges(content: CGFloat, room: CGFloat, offset: CGFloat) -> (left: Bool, right: Bool) {
        guard room > 0, content > room + 1 else { return (false, false) }
        // The offset is where the content starts, so it is at most zero and falls as the table scrolls right.
        return (left: offset < -1, right: offset + content > room + 1)
    }

    /// How wide each column is in `width` (the room the table has): by how much text the column holds, so a
    /// column of short values stays narrow and the one with sentences in it gets the room. No column is narrower
    /// than its longest word, which SwiftUI would otherwise break in the middle ("Registrati / on fee"); the whole
    /// table fits in `width` unless even those widths do not, and then it scrolls sideways instead.
    static func columnWidths(header: [String], rows: [[String]], width: CGFloat, scale: CGFloat = 1,
                             type: DynamicTypeSize = .large) -> [CGFloat] {
        let count = max(header.count, 1)
        // A cell has 10 points of padding on either side, which the grid adds to its width.
        let padding: CGFloat = 20
        // Narrower than this is a column of one letter per line, and wider than any word is still one word a line.
        let bare: CGFloat = 56
        let floors = (0..<count).map { column -> CGFloat in
            let widest = max(widestWord(header[column], bold: true, scale: scale, type: type),
                             rows.map { widestWord($0[column], bold: false, scale: scale, type: type) }.max() ?? 0)
            // A point of slack: the cell is drawn with the same rounding, and a word half a point too wide
            // breaks anyway.
            return max(bare, ceil(widest) + 1) + padding
        }
        // Longer columns weigh more, but not in proportion: a cell of 60 characters needs about five times the
        // room of one of 5, not twelve.
        let weights = (0..<count).map { column -> CGFloat in
            let longest = ([header[column]] + rows.map { $0[column] }).map(\.count).max() ?? 1
            return min(60, max(4, pow(CGFloat(longest), 0.7)))
        }
        if count == 1 { return [max(width, floors[0])] }
        // No column takes more than this while another has room for one line more.
        let ceiling = max(floors.max() ?? bare, width * 0.6)
        var widths = [CGFloat](repeating: 0, count: count)
        var open = Array(0..<count)
        var left = max(width, floors.reduce(0, +))
        while !open.isEmpty {
            let total = open.reduce(CGFloat(0)) { $0 + weights[$1] }
            var done: [Int] = []
            for column in open {
                let share = left * weights[column] / total
                if share < floors[column] { widths[column] = floors[column]; done.append(column) }
                else if share > ceiling { widths[column] = ceiling; done.append(column) }
            }
            if done.isEmpty {
                // The rest share what is left in proportion, and so it all fits.
                for column in open { widths[column] = left * weights[column] / total }
                return widths
            }
            for column in done { left -= widths[column] }
            open.removeAll { done.contains($0) }
            // What is left would give some column less than its own minimum again: stop here, and the table is
            // wider than the room it has, so it scrolls.
            if left < open.reduce(CGFloat(0)) { $0 + floors[$1] } {
                for column in open { widths[column] = floors[column] }
                return widths
            }
        }
        return widths
    }

    /// The font a table cell is drawn in: `ScaledFont`'s `.subheadline`, at the size the user chose. On the Mac
    /// that is 11 points times the text scale; on a phone Dynamic Type, which is not a plain multiplier.
    private static func cellFont(bold: Bool, scale: CGFloat, type: DynamicTypeSize) -> CTFont {
#if os(macOS)
        return NSFont.systemFont(ofSize: 11 * scale, weight: bold ? .bold : .regular)
#else
        let category: UIContentSizeCategory
        switch type {
        case .xSmall: category = .extraSmall
        case .small: category = .small
        case .medium: category = .medium
        case .large: category = .large
        case .xLarge: category = .extraLarge
        case .xxLarge: category = .extraExtraLarge
        case .xxxLarge: category = .extraExtraExtraLarge
        case .accessibility1: category = .accessibilityMedium
        case .accessibility2: category = .accessibilityLarge
        case .accessibility3: category = .accessibilityExtraLarge
        case .accessibility4: category = .accessibilityExtraExtraLarge
        case .accessibility5: category = .accessibilityExtraExtraExtraLarge
        @unknown default: category = .large
        }
        let metrics = UIFontMetrics(forTextStyle: .subheadline)
        return metrics.scaledFont(for: .systemFont(ofSize: 15, weight: bold ? .bold : .regular),
                                  compatibleWith: UITraitCollection(preferredContentSizeCategory: category))
#endif
    }

    /// The widest word in a cell, as it is drawn: a column narrower than this breaks the word in two, which no
    /// table should do. The header is bold, so its words measure wider — and so do words the cell marks bold with
    /// `**…**`: measuring those at the regular weight left a column too narrow for them, and "PWABuilder" came out
    /// as "PWABuilde / r". Markdown markers and citation superscripts are not part of the word.
    private static func widestWord(_ markdown: String, bold: Bool, scale: CGFloat, type: DynamicTypeSize) -> CGFloat {
        let plain = markdown
            .replacingOccurrences(of: #"<br\s*/?>"#, with: " ", options: [.regularExpression, .caseInsensitive])
            .replacingOccurrences(of: #"\]\([^)]*\)"#, with: "]", options: [.regularExpression])
        // Which of the cell's words are drawn bold: the whole cell when it's a header, and each `**…**` span.
        var boldWords = Set<Substring>()
        if let strong = try? NSRegularExpression(pattern: #"\*\*(.+?)\*\*"#, options: [.dotMatchesLineSeparators]) {
            let whole = String(plain)
            for match in strong.matches(in: whole, range: NSRange(whole.startIndex..., in: whole)) {
                guard let range = Range(match.range(at: 1), in: whole) else { continue }
                for word in whole[range].split(whereSeparator: \.isWhitespace) { boldWords.insert(word) }
            }
        }
        let stripped = plain.replacingOccurrences(of: #"[\*_`~#]"#, with: "", options: [.regularExpression])
        let regular = Self.cellFont(bold: bold, scale: scale, type: type)
        let heavy = Self.cellFont(bold: true, scale: scale, type: type)
        return stripped.split(whereSeparator: \.isWhitespace).reduce(0) { widest, word in
            let word = word.trimmingCharacters(in: CharacterSet(charactersIn: "*_`~#"))
            let font = bold || boldWords.contains(Substring(word)) ? heavy : regular
            return max(widest, (String(word) as NSString).size(withAttributes: [.font: font as Any]).width)
        }
    }

    private func cell(_ markdown: String, alignment: HorizontalAlignment, width: CGFloat) -> some View {
        // Models put <br> in cells for line breaks.
        let text = markdown.replacingOccurrences(of: #"<br\s*/?>"#, with: "\n", options: [.regularExpression, .caseInsensitive])
        return Text(inline(text))
            .scaledFont(.subheadline)
            .multilineTextAlignment(alignment == .trailing ? .trailing : alignment == .center ? .center : .leading)
            // `width` counts the cell's padding, which goes inside. A word that still does not fit shrinks a
            // little rather than being broken in two.
            .frame(width: max(width - 20, 1), alignment: Alignment(horizontal: alignment, vertical: .top))
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .gridColumnAlignment(alignment)
    }

    /// A piece of a text block: a heading, a paragraph (or list), a quote or a rule.
    enum Part: Equatable {
        case heading(level: Int, text: String)
        case paragraph([String])
        /// List items: marker ("•" or "3."), text and nesting depth.
        case list([ListItem])
        case quote([String])
        case rule
    }

    struct ListItem: Equatable {
        let marker: String
        let text: String
        let depth: Int
    }

    /// Splits text into headings, paragraphs, lists and quotes at blank lines, headings and rules. A line that is
    /// all bold ("**Structure**") is a heading too: models often write section titles that way.
    static func parts(_ body: String) -> [Part] {
        var parts: [Part] = []
        var lines: [String] = []
        var items: [ListItem] = []
        var quoting = false
        func flush() {
            if !lines.isEmpty { parts.append(quoting ? .quote(lines) : .paragraph(lines)) }
            if !items.isEmpty { parts.append(.list(items)) }
            lines = []
            items = []
        }
        for raw in body.components(separatedBy: "\n") {
            let trimmed = raw.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                // A blank line between list items keeps the list together.
                if items.isEmpty { flush() }
            } else if let bullet = trimmed.range(of: #"^([-*+•]|\d+[.)])\s+"#, options: .regularExpression) {
                if !lines.isEmpty || quoting {
                    let pending = items
                    items = []
                    flush()
                    items = pending
                }
                quoting = false
                let marker = trimmed[bullet].trimmingCharacters(in: .whitespaces)
                let indent = raw.prefix { $0 == " " || $0 == "\t" }.count
                items.append(ListItem(marker: marker.first?.isNumber == true ? marker.replacingOccurrences(of: ")", with: ".") : "•",
                                      text: String(trimmed[bullet.upperBound...]), depth: min(indent / 2, 4)))
            } else if !items.isEmpty, raw.hasPrefix("  "), let last = items.indices.last {
                // A wrapped continuation line of the last list item.
                items[last] = ListItem(marker: items[last].marker, text: items[last].text + " " + trimmed, depth: items[last].depth)
            } else if let title = trimmed.range(of: #"^\*\*([^*]{1,80})\*\*:?$"#, options: .regularExpression), title.lowerBound == trimmed.startIndex {
                flush()
                parts.append(.heading(level: 4, text: trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "*:"))))
            } else if let heading = trimmed.range(of: #"^#{1,6}\s+"#, options: .regularExpression) {
                flush()
                parts.append(.heading(level: trimmed[heading].filter { $0 == "#" }.count, text: String(trimmed[heading.upperBound...])))
            } else if trimmed.range(of: #"^([-*_])(\s*\1){2,}$"#, options: .regularExpression) != nil {
                flush()
                parts.append(.rule)
            } else if trimmed.hasPrefix(">") {
                if !quoting { flush() }
                quoting = true
                lines.append(String(trimmed.dropFirst()).trimmingCharacters(in: .whitespaces))
            } else {
                if quoting || !items.isEmpty { flush() }
                quoting = false
                lines.append(raw)
            }
        }
        flush()
        return parts
    }

    @ViewBuilder
    private func partView(_ part: Part) -> some View {
        switch part {
        case let .heading(level, text):
            Text(inline(text))
                .font(Self.headingFont(level: level, scale: textScale))
                .padding(.top, level <= 2 ? 12 : 8)
                .accessibilityAddTraits(.isHeader)
        case let .paragraph(lines):
            Text(attributed(lines))
                .scaledFont(.body)
                .lineSpacing(3)
        case let .list(items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(item.marker)
                            .scaledFont(.body)
                            .foregroundStyle(.secondary)
                            .frame(minWidth: item.marker == "•" ? 10 : 20, alignment: .trailing)
                        Text(inline(item.text))
                            .scaledFont(.body)
                            .lineSpacing(3)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.leading, CGFloat(item.depth) * 20)
                }
            }
        case let .quote(lines):
            Text(attributed(lines))
                .scaledFont(.body)
                .lineSpacing(3)
                .foregroundStyle(.secondary)
                .padding(.leading, 12)
                .overlay(alignment: .leading) { Capsule().fill(Theme.gradient).frame(width: 3) }
        case .rule:
            Divider().padding(.vertical, 6)
        }
    }

    private static func headingFont(level: Int, scale: CGFloat) -> Font {
#if os(macOS)
        let size: CGFloat = level == 1 ? 21 : level == 2 ? 18 : level == 3 ? 16 : 15
        return .system(size: size * scale, weight: level <= 2 ? .bold : .semibold)
#else
        return .system(level == 1 ? .title2 : level == 2 ? .title3 : .headline, weight: level <= 2 ? .bold : .semibold)
#endif
    }

    /// The parts of a text block as one attributed string, styled like `partView`, for a single selectable Text.
    private func selectable(_ parts: [Part]) -> AttributedString {
        var out = AttributedString()
        for (index, part) in parts.enumerated() {
            if index > 0 { out += AttributedString("\n\n") }
            switch part {
            case let .heading(level, text):
                var heading = inline(text)
                heading.font = Self.headingFont(level: level, scale: textScale)
                out += heading
            case let .paragraph(lines):
                out += attributed(lines)
            case let .list(items):
                for (n, item) in items.enumerated() {
                    if n > 0 { out += AttributedString("\n") }
                    var marker = AttributedString(String(repeating: "    ", count: item.depth) + item.marker + "  ")
                    marker.foregroundColor = .secondary
                    out += marker + inline(item.text)
                }
            case let .quote(lines):
                var bar = AttributedString("▎ ")
                bar.foregroundColor = .accentColor
                var quote = attributed(lines)
                quote.foregroundColor = .secondary
                out += bar + quote
            case .rule:
                var rule = AttributedString(String(repeating: "─", count: 24))
                rule.foregroundColor = .secondary
                out += rule
            }
        }
        return out
    }

    private func attributed(_ lines: [String]) -> AttributedString {
        var result = AttributedString()
        for (index, raw) in lines.enumerated() {
            if index > 0 { result += AttributedString("\n") }
            result += line(raw)
        }
        return result
    }

    private func line(_ raw: String) -> AttributedString {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        if let bullet = trimmed.range(of: #"^([-*+]|\d+\.)\s+"#, options: .regularExpression) {
            let marker = trimmed[bullet].trimmingCharacters(in: .whitespaces)
            let indent = String(repeating: "    ", count: raw.prefix { $0 == " " }.count / 2)
            var prefix = AttributedString(indent + (marker.first?.isNumber == true ? marker : "•") + " ")
            prefix.foregroundColor = .secondary
            return prefix + inline(String(trimmed[bullet.upperBound...]))
        }
        return inline(trimmed)
    }

    private func inline(_ string: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        var text = (try? AttributedString(markdown: string, options: options)) ?? AttributedString(string)
        // Source numbers like [3] or [3][7] become small raised marks, so they don't break up the sentence.
        let plain = String(text.characters)
        guard let regex = try? NSRegularExpression(pattern: #"\s?(\[\d{1,3}\])+"#) else { return text }
        for match in regex.matches(in: plain, range: NSRange(plain.startIndex..., in: plain)).reversed() {
            guard let range = Range(match.range, in: plain) else { continue }
            let start = text.characters.index(text.startIndex, offsetBy: plain.distance(from: plain.startIndex, to: range.lowerBound))
            let end = text.characters.index(start, offsetBy: plain.distance(from: range.lowerBound, to: range.upperBound))
            let marks = plain[range].trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "][", with: ",")
            var replacement = AttributedString(marks)
            replacement.font = .system(size: 10 * textScale, weight: .medium)
            replacement.foregroundColor = .secondary
            replacement.baselineOffset = 5
            text.replaceSubrange(start..<end, with: replacement)
        }
        return text
    }
}

private struct CodeBlock: View {
    let language: String
    let code: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(language.isEmpty ? "code" : language)
                Spacer()
                CodeActions(language: language, code: code)
                    .buttonStyle(.plain)
            }
            .scaledFont(.caption)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

            ScrollView(.horizontal, showsIndicators: false) {
                Text(code)
                    .scaledFont(.footnote, design: .monospaced)
                    .padding(12)
            }
        }
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
    }
}

/// Full answer in a text view where any range can be selected, like Gemini's "Select text".
private struct SelectTextView: View {
    let text: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            TextEditor(text: .constant(text))
                .padding(.horizontal)
                .navigationTitle("Select text")
#if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
#endif
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }
                    }
                    ToolbarItem(placement: .primaryAction) {
                        Button("Copy all") {
                            Clipboard.copy(text)
                            dismiss()
                        }
                    }
                }
        }
#if os(macOS)
        .frame(minWidth: 500, minHeight: 400)
#endif
    }
}

/// The model's thinking trace, folded to its last line while the model thinks (and to the title afterwards);
/// tapping it shows all of it.
/// A thinking trace cut into pieces small enough to draw: at paragraph breaks, and a paragraph longer than `limit`
/// at line breaks or, failing those, anywhere.
enum ThinkingChunks {
    static func split(_ text: String, limit: Int = 2000) -> [String] {
        var chunks: [String] = []
        for paragraph in text.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n\n") {
            let paragraph = paragraph.trimmingCharacters(in: .newlines)
            if paragraph.isEmpty { continue }
            var current = ""
            for line in paragraph.components(separatedBy: "\n") {
                var line = Substring(line)
                while line.count > limit {
                    if !current.isEmpty { chunks.append(current); current = "" }
                    chunks.append(String(line.prefix(limit)))
                    line = line.dropFirst(limit)
                }
                if !current.isEmpty && current.count + line.count + 1 > limit {
                    chunks.append(current)
                    current = ""
                }
                current += current.isEmpty ? String(line) : "\n" + line
            }
            if !current.isEmpty { chunks.append(current) }
        }
        return chunks
    }
}

private struct ThinkingView: View {
    let text: String
    let isThinking: Bool
    @State private var expanded = false
    @State private var verb = PotatoVerbs.random

    /// The last line written, found from the end so a long trace isn't scanned on every update.
    private var lastLine: Substring {
        let trimmed = text[..<(text.lastIndex { !$0.isWhitespace }.map(text.index(after:)) ?? text.startIndex)]
        let start = trimmed.lastIndex(of: "\n").map(trimmed.index(after:)) ?? trimmed.startIndex
        return trimmed[start...]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.spring(duration: 0.25)) { expanded.toggle() }
            } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Image(systemName: "brain")
                            .symbolEffect(.pulse, isActive: isThinking)
                        Text(isThinking ? verb : "Thought process")
                        Image(systemName: "chevron.right")
                            .scaledFont(.caption, weight: .semibold)
                            .rotationEffect(.degrees(expanded ? 90 : 0))
                    }
                    .scaledFont(.subheadline)
                    if isThinking && !expanded {
                        Text(String(lastLine))
                            .scaledFont(.callout)
                            .lineLimit(1)
                            .truncationMode(.head)
                            .opacity(0.8)
                    }
                }
                .foregroundStyle(.secondary)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(expanded ? "Hides the thinking" : "Shows all of the thinking")

            if expanded {
                ScrollViewReader { proxy in
                    ScrollView {
                        // In pieces, drawn only when scrolled to: one Text of a long trace (an audit's runs to
                        // hundreds of kilobytes) is too big to draw, and the box stayed empty.
                        LazyVStack(alignment: .leading, spacing: 8) {
                            ForEach(Array(ThinkingChunks.split(text).enumerated()), id: \.offset) { _, chunk in
                                Text(chunk)
                                    .scaledFont(.callout)
                                    .foregroundStyle(.secondary)
                                    .textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                        }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .frame(maxHeight: 260)
                    .onChange(of: text) { _, _ in
                        if isThinking { proxy.scrollTo("end", anchor: .bottom) }
                    }
                }
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    Rectangle().fill(.secondary.opacity(0.3)).frame(width: 2)
                }
            }
        }
    }
}

/// Links in replies and sources open only on the web or as email. Other schemes (file:, app URL schemes…)
/// could launch apps or files from text a model or search result wrote.
enum SafeLinks {
    static func allows(_ url: URL) -> Bool {
        ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "")
    }

    @MainActor static func open(_ url: URL) {
#if os(macOS)
        NSWorkspace.shared.open(url)
#else
        UIApplication.shared.open(url)
#endif
    }

    static let action = OpenURLAction { url in allows(url) ? .systemAction : .discarded }
}
