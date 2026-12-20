import ImageIO
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct ChatView: View {
    @EnvironmentObject private var store: ChatStore
    @StateObject private var speech = SpeechRecognizer()
    @StateObject private var synthesizer = SpeechSynthesizer()
    @ObservedObject private var siri = SiriCommandCenter.shared
#if os(macOS)
    /// Only the front window takes shared items and Siri commands.
    @Environment(\.controlActiveState) private var windowState
#endif

    @State private var draft = ""
    @State private var attachments: [Data] = []
    @State private var documents: [DocumentAttachment] = []
    @State private var mentions: [Mention] = []
    @State private var imageMode = false
    /// The ask a picture, voice or video was just made from, so the composer can offer it again.
    @State private var lastRequest = ""
    /// The picture an edit changed, kept so the next ask changes the same one again.
    @State private var lastSource: Data?
    @State private var videoMode = false
    @State private var speechMode = false
    @State private var showHistory = false
    @State private var drawerDrag: CGFloat = 0
    @State private var droppedFiles: [URL] = []
    /// When a share last filled the composer: macOS submits a text field when its text is replaced while it is
    /// being edited, which must not send the previous draft.
    @State private var shareArrived = Date.distantPast
    @State private var dropTargeted = false
    @State private var showSettings = false
    @State private var renamingChat: Conversation?
    /// Settings opened because there was no key yet, so a key from the hand-off closes the whole setup.
    @State private var settingsForMissingKey = false
    @State private var showDecision = false
    @State private var showCloneVoice = false
    @State private var whatsNew: (version: String, items: [WhatsNewItem])?
    @State private var showWhatsNew = false
    @State private var whatsNewDestination: WhatsNewDestination?
    @ObservedObject private var knowledge = KnowledgeLibrary.shared
    @State private var showKnowledge = false
    @State private var openedKnowledge: UUID?
    @State private var namingKnowledge = false
    @State private var newKnowledgeName = ""
    @FocusState private var inputFocused: Bool
    @State private var focusTask: Task<Void, Never>?
    @Environment(\.scenePhase) private var scenePhase
    /// The chat keeps the end of the reply in view until the user scrolls away from it.
    @State private var followsReply = true
#if os(iOS)
    @Environment(\.horizontalSizeClass) private var sizeClass
    private var usesSidebar: Bool { sizeClass == .regular }
#else
    private let usesSidebar = true
#endif

    var body: some View {
        Group {
            if usesSidebar {
                // iPad and Mac: permanent, collapsible chat list.
                NavigationSplitView {
                    HistoryView {}
                        .navigationTitle("Chats")
#if os(macOS)
                        .navigationSplitViewColumnWidth(min: 220, ideal: 280)
#endif
                } detail: {
                    NavigationStack {
                        chat
#if os(macOS)
                            // Names the window and its tab.
                            .navigationTitle(store.current?.title ?? "New chat")
#endif
                    }
                }
            } else {
                NavigationStack { chat }
                    .overlay { historyDrawer }
            }
        }
        .sheet(isPresented: $showSettings) {
            SettingsView(openedForMissingKey: settingsForMissingKey)
                .environmentObject(store)
                .onDisappear { settingsForMissingKey = false }
        }
        .sheet(isPresented: $showKnowledge) {
            NavigationStack {
                Group {
                    if let openedKnowledge {
                        KnowledgeBaseView(baseID: openedKnowledge)
                    } else {
                        KnowledgeListView()
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { showKnowledge = false }
                    }
                }
            }
            .environmentObject(store)
#if os(macOS)
            .frame(minWidth: 480, minHeight: 480)
#endif
        }
        .alert("New knowledge base", isPresented: $namingKnowledge) {
            TextField("Name", text: $newKnowledgeName)
            Button("Cancel", role: .cancel) {}
            Button("Create") {
                let name = newKnowledgeName.trimmingCharacters(in: .whitespaces)
                guard !name.isEmpty else { return }
                // Use it right away and open it to add documents.
                let base = knowledge.create(name: name)
                store.toggleKnowledge(base.id)
                openedKnowledge = base.id
                showKnowledge = true
            }
        } message: {
            Text("Add PDFs and text files next. It is switched on for this chat.")
        }
        .task {
            await store.loadModels()
            await store.loadUserName()
            if store.apiKey.isEmpty { settingsForMissingKey = true; showSettings = true }
        }
        .onChange(of: store.settingsRequested) { _, requested in
            if requested {
                showSettings = true
                store.settingsRequested = false
            }
            handleSiri(siri.pendingCommand)
        }
        .onChange(of: siri.pendingCommand) { _, command in handleSiri(command) }
        .onChange(of: siri.pendingShare) { _, _ in handleShare() }
        .onChange(of: siri.pendingChat) { _, id in
            guard let id, isFrontWindow, let chat = store.conversations.first(where: { $0.id == id }) else { return }
            siri.pendingChat = nil
            store.select(chat)
        }
        .onAppear { handleShare() }
        .task { focusComposer() }
#if os(macOS)
        .onChange(of: windowState) { _, state in
            handleShare()
            handleSiri(siri.pendingCommand)
            // Back in this window: the keyboard goes to the composer again, not wherever it was left.
            if state == .key { focusComposer() }
        }
#endif
        // Back from the background (or the lock screen): ready to type again.
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { focusComposer() }
        }
        .onChange(of: speech.transcript) { _, text in
            if speech.isRecording { draft = text }
        }
        .alert("Voice input", isPresented: Binding(
            get: { speech.errorMessage != nil },
            set: { if !$0 { speech.errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(speech.errorMessage ?? "")
        }
    }

    private var chat: some View {
        chatContent
            .sheet(isPresented: $showDecision) { DecisionView().environmentObject(store) }
            .sheet(isPresented: $showCloneVoice) { AddVoiceView().environmentObject(store) }
#if os(iOS)
            .fullScreenCover(isPresented: $store.talking) { VoiceConversationView().environmentObject(store) }
#else
            .sheet(isPresented: $store.talking) { VoiceConversationView().environmentObject(store) }
#endif
            .sheet(isPresented: $showWhatsNew, onDismiss: WhatsNew.markSeen) {
                if let whatsNew {
                    WhatsNewView(version: whatsNew.version, items: whatsNew.items, onTry: tryWhatsNew) { showWhatsNew = false }
#if os(macOS)
                        .frame(width: 460, height: 640)
#endif
                }
            }
            .sheet(item: $whatsNewDestination) { destination in
                NavigationStack {
                    Group {
                        if destination.id == "tasks" { TasksView() } else { PermissionsView() }
                    }
                    .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { whatsNewDestination = nil } } }
                }
#if os(macOS)
                .frame(minWidth: 480, minHeight: 520)
#endif
            }
            .onAppear {
                guard !showWhatsNew, let unseen = WhatsNew.unseen(hasChats: !store.conversations.isEmpty) else { return }
                whatsNew = unseen
                Task {
                    try? await Task.sleep(for: .milliseconds(600))
                    showWhatsNew = true
                }
            }
    }

    /// The composer has the keyboard as soon as the app opens or comes back, so typing, pasting an image and
    /// choosing a suggestion all go there without a click or a tap; on the phone the keyboard is up. A request made
    /// before the field can take the focus is silently dropped (the window still opening, a label holding the
    /// focus), so it is asked for again until the field really has it, for up to three seconds.
    private func focusComposer() {
        focusTask?.cancel()
        focusTask = Task { @MainActor in
            for _ in 0..<20 {
                if Task.isCancelled || inputFocused { return }
                if isFrontWindow && !showHistory { inputFocused = true }
                try? await Task.sleep(for: .milliseconds(150))
            }
        }
    }

    /// On the phone the focused composer means the keyboard is up; the Mac has no keyboard to make room for.
    private var keyboardUp: Bool {
#if os(iOS)
        inputFocused && UIDevice.current.userInterfaceIdiom == .phone
#else
        false
#endif
    }

    private var chatContent: some View {
        VStack(spacing: 0) {
            UpdateBanner()
            if let conversation = store.current, !conversation.messages.isEmpty {
                messageList(conversation)
            } else {
                WelcomeView(compact: keyboardUp) { suggestion in
                    inputFocused = false
                    switch suggestion.action {
                    case .send:
                        store.send(suggestion.text, mentions: suggestion.mentions)
                    case let .fill(text):
                        draft = text
                        inputFocused = true
                    case let .panel(action, fill):
                        if let fill { draft = fill }
                        NotificationCenter.default.post(name: WhatsNew.runPanelAction, object: action)
                    case .decision:
                        showDecision = true
                    case .talk:
                        store.talking = true
                    case .cloneVoice:
                        if VoiceLibrary.shared.cloned.isEmpty {
                            showCloneVoice = true
                        } else {
                            speechMode = true
                            draft = "Hello! This is my own voice, made by Blablador."
                        }
                    case let .video(prompt):
                        videoMode = true
                        draft = prompt
                        inputFocused = true
                    case let .image(prompt):
                        imageMode = true
                        draft = prompt
                        inputFocused = true
                    }
                }
            }
            if let approval = store.commandApproval {
                CommandApprovalCard(approval: approval) { store.answerApproval($0) }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
#if os(macOS)
            if let offer = store.folderOffer {
                FolderOfferCard(offer: offer) { store.answerFolderOffer($0) }
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
#endif
            if let goal = store.current?.goal {
                GoalBanner(goal: goal)
            }
            if store.isDisappearing {
                DisappearingBanner { store.newChat() }
            }
            if store.showsMemoryPause {
                MemoryLockBanner { store.unlockMemory() }
            }
            ForEach(store.currentAsides) { aside in
                AsideCard(aside: aside) {
                    store.openAside(aside.id)
                } onClose: {
                    withAnimation(.snappy) { store.dismissAside(aside.id) }
                }
            }
            ForEach(store.queued) { item in
                QueuedMessageRow(item: item) {
                    // Back into the composer to change it.
                    guard let item = store.takeQueued(item.id) else { return }
                    draft = item.text
                    attachments = item.attachments
                    documents = item.documents
                    mentions = item.mentions
                    inputFocused = true
                }
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            ComposerView(draft: $draft, attachments: $attachments, documents: $documents, mentions: $mentions, imageMode: $imageMode, videoMode: $videoMode, speechMode: $speechMode, droppedFiles: $droppedFiles, speech: speech, focused: $inputFocused, onSend: send)
        }
        // Drop images and PDFs from Finder or Files onto the chat to attach them.
        .dropDestination(for: URL.self) { urls, _ in
            let files = urls.filter(\.isFileURL)
            guard !files.isEmpty else { return false }
            droppedFiles += files
            return true
        } isTargeted: { dropTargeted = $0 }
        .overlay {
            if dropTargeted {
                RoundedRectangle(cornerRadius: 20)
                    .strokeBorder(Theme.gradient, style: StrokeStyle(lineWidth: 3, dash: [10, 6]))
                    .background(Theme.background.opacity(0.6), in: RoundedRectangle(cornerRadius: 20))
                    .overlay { Label("Drop images or PDFs to attach", systemImage: "paperclip").scaledFont(.title3, weight: .semibold) }
                    .padding()
                    .allowsHitTesting(false)
            }
        }
        .animation(.spring(duration: 0.25), value: store.commandApproval?.id)
        .animation(.spring(duration: 0.25), value: store.folderOffer?.id)
        .animation(.spring(duration: 0.25), value: store.queued.map(\.id))
        .onChange(of: store.currentID) { _, _ in store.sendQueued() }
        .background(Theme.background)
        .toolbar { toolbar }
        .sheet(item: $renamingChat) { chat in
            RenameChatSheet(chat: chat)
        }
#if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
#endif
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if !usesSidebar {
            ToolbarItem(placement: .navigation) {
                Button {
                    withAnimation(.spring(duration: 0.3)) { showHistory = true }
                } label: {
                    Label("Chats", systemImage: "line.3.horizontal")
                }
            }
        }
#if os(macOS)
        ToolbarItem(placement: .navigation) {
            ModelMenu()
        }
        ToolbarItem(placement: .navigation) {
            knowledgeMenu
        }
        ToolbarItem(placement: .navigation) {
            agentModeButton
        }
#else
        ToolbarItem(placement: .principal) {
            HStack(spacing: 12) {
                ModelMenu()
                knowledgeMenu
            }
        }
#endif
        ToolbarItemGroup(placement: .primaryAction) {
            if let current = store.current, !current.isEphemeral {
                Button {
                    renamingChat = current
                } label: {
                    Label("Rename chat", systemImage: "pencil")
                }
                .help("Rename this chat")
            }
            Button {
                store.newChat()
                draft = ""
                attachments = []
                documents = []
                // A new chat is a conversation: image mode's prepared ask would otherwise appear in it, and its
                // picture would be drawn as if it were the question.
                imageMode = false
                videoMode = false
                speechMode = false
                lastRequest = ""
                lastSource = nil
            } label: {
                Label("New chat", systemImage: "square.and.pencil")
            }
            .disabled(store.currentID == nil)
            Button {
                showSettings = true
            } label: {
                Label("Settings", systemImage: "gearshape")
            }
#if os(iOS)
            .keyboardShortcut(",", modifiers: .command)
#endif
        }
    }

#if os(macOS)
    /// Agent mode in one click: pick a folder for the agent to work in, or stop working in it.
    private var agentModeButton: some View {
        let folder = store.workspace
        return Button {
            if folder != nil {
                store.workspace = nil
            } else if let url = chooseWorkspace() {
                store.workspace = url
            }
        } label: {
            Label(folder.map { "Agent · \($0.lastPathComponent)" } ?? "Agent mode",
                  systemImage: folder == nil ? "terminal" : "terminal.fill")
                .labelStyle(.titleAndIcon)
        }
        .help(folder == nil ? "Agent mode: choose a folder the agent can read, edit and run code in"
                            : "Stop working in \(folder!.path)")
    }
#endif

    /// Knowledge bases for this chat, plus creating a new one.
    private var knowledgeMenu: some View {
        Menu {
            Section("Use in this chat") {
                if knowledge.bases.isEmpty {
                    Text("No knowledge bases yet")
                }
                ForEach(knowledge.bases) { base in
                    Toggle(isOn: Binding(
                        get: { store.activeKnowledge.contains(base.id) },
                        set: { _ in store.toggleKnowledge(base.id) }
                    )) {
                        Text(base.name)
                    }
                }
            }
            Divider()
            Button {
                newKnowledgeName = ""
                namingKnowledge = true
            } label: {
                Label("New knowledge base…", systemImage: "plus")
            }
            Button {
                openedKnowledge = nil
                showKnowledge = true
            } label: {
                Label("Manage knowledge…", systemImage: "gearshape")
            }
        } label: {
            Label("Knowledge", systemImage: store.activeKnowledge.isEmpty ? "books.vertical" : "books.vertical.fill")
                .labelStyle(.iconOnly)
                .foregroundStyle(store.activeKnowledge.isEmpty ? AnyShapeStyle(.primary) : AnyShapeStyle(Theme.gradient))
        }
        .accessibilityLabel("Knowledge bases")
    }

    private func messageList(_ conversation: Conversation) -> some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 20) {
                    ForEach(conversation.messages) { message in
                        MessageView(
                            message: message,
                            isLast: message.id == conversation.messages.last?.id,
                            isStreaming: store.isStreaming,
                            synthesizer: synthesizer,
                            models: store.chatModels,
                            onRegenerate: { store.regenerate(with: $0) },
                            onEdit: { store.edit(message.id, to: $0) },
                            onShowVersion: { store.showVersion(of: message.id, offset: $0) }
                        )
                        .id(message.id)
                    }
                    Color.clear.frame(height: 1).id("bottom")
                }
                .padding(.horizontal)
                .padding(.vertical, 12)
                .frame(maxWidth: 800)
                .frame(maxWidth: .infinity)
            }
            .scrollDismissesKeyboard(.interactively)
#if os(macOS)
            // Selecting text in a reply takes the focus from the composer; otherwise the first ⌘C goes to the
            // composer and only the second copies the selection.
            .background(MouseDownObserver { if inputFocused { inputFocused = false } })
#endif
            .modifier(FollowsBottom(following: $followsReply))
            .onAppear { followToBottom(proxy) }
            .onChange(of: conversation.id) { _, _ in followToBottom(proxy) }
            .onChange(of: conversation.messages.count) { _, _ in
                // A new question brings the reply back into view.
                if conversation.messages.last?.role != .assistant || conversation.messages.dropLast().last?.role == .user {
                    followsReply = true
                }
                if followsReply { proxy.scrollTo("bottom", anchor: .bottom) }
            }
            .onChange(of: conversation.messages.last?.content) { _, _ in
                if followsReply { proxy.scrollTo("bottom", anchor: .bottom) }
            }
            .onChange(of: conversation.messages.last?.reasoning.utf8.count) { _, _ in
                if followsReply { proxy.scrollTo("bottom", anchor: .bottom) }
            }
            .overlay(alignment: .bottom) {
                if !followsReply {
                    Button { withAnimation { followToBottom(proxy) } } label: {
                        Image(systemName: "arrow.down")
                            .scaledFont(.body, weight: .semibold)
                            .frame(width: 36, height: 36)
                            .background(.regularMaterial, in: Circle())
                            .overlay(Circle().strokeBorder(.secondary.opacity(0.25)))
                    }
                    .buttonStyle(.plain)
                    .padding(.bottom, 8)
                    .accessibilityLabel("Scroll to the end")
                    .transition(.opacity.combined(with: .scale))
                }
            }
            .animation(.easeOut(duration: 0.2), value: followsReply)
            .environment(\.editImage, ImageEditAction(edit: editImage, continueVideo: continueVideo))
            .environment(\.openURL, SafeLinks.action)
        }
    }

    private func followToBottom(_ proxy: ScrollViewProxy) {
        followsReply = true
        proxy.scrollTo("bottom", anchor: .bottom)
    }

    /// Puts an image from the chat into the composer in edit mode.
    private func editImage(_ name: String) {
        guard let data = ImageStore.data(for: name) else { return }
        attachments = [data]
        speechMode = false
        imageMode = true
        inputFocused = true
    }

    /// Puts a video's last frame into the composer in video mode, to make the next clip.
    private func continueVideo(_ name: String) {
        Task {
            guard let frame = await VideoStore.lastFrame(of: name) else { return }
            attachments = [frame]
            if draft.isEmpty { draft = store.prompt(forVideo: name) ?? "" }
            videoMode = true
            inputFocused = true
        }
    }

    @ViewBuilder
    private var historyDrawer: some View {
        if showHistory {
            ZStack(alignment: .leading) {
                Color.black.opacity(0.3)
                    .ignoresSafeArea()
                    .onTapGesture { withAnimation(.spring(duration: 0.3)) { showHistory = false } }
                HistoryView(closable: true) { closeHistory() }
                .frame(width: 320)
                .frame(maxHeight: .infinity)
                .background(Theme.background)
                .offset(x: min(0, drawerDrag))
                .transition(.move(edge: .leading))
            }
            .transition(.opacity)
            // Swipe left anywhere to go back to the chat, also while searching.
            .simultaneousGesture(
                DragGesture(minimumDistance: 20)
                    .onChanged { value in
                        if abs(value.translation.width) > abs(value.translation.height) { drawerDrag = value.translation.width }
                    }
                    .onEnded { value in
                        if value.translation.width < -80 || value.predictedEndTranslation.width < -160 { closeHistory() }
                        withAnimation(.spring(duration: 0.25)) { drawerDrag = 0 }
                    }
            )
        }
    }

    private func closeHistory() {
#if os(iOS)
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
#endif
        withAnimation(.spring(duration: 0.3)) { showHistory = false }
    }

    private func tryWhatsNew(_ tryIt: WhatsNewItem.TryIt) {
        showWhatsNew = false
        WhatsNew.markSeen()
        Task {
            try? await Task.sleep(for: .milliseconds(450))
            switch tryIt {
            case let .prompt(text, mention):
                store.newChat()
                draft = text
                mentions = MentionCatalog.tools.filter { $0.value == mention }
                inputFocused = true
            case .panel: NotificationCenter.default.post(name: WhatsNew.openPanel, object: nil)
            case .permissions: whatsNewDestination = WhatsNewDestination(id: "permissions")
            case .tasks: whatsNewDestination = WhatsNewDestination(id: "tasks")
            }
        }
    }


    private func send() {
        guard Date().timeIntervalSince(shareArrived) > 1 else { return }
        if speech.isRecording { speech.stop() }
#if os(iOS)
        // Hides the phone's keyboard. On the Mac the box keeps the keyboard: typing on, or Up to edit, needs it.
        inputFocused = false
#endif
        let text = draft
        lastRequest = text
        let images = attachments
        lastSource = images.last
        let pdfs = documents
        let mentioned = mentions
        draft = ""
        attachments = []
        documents = []
        mentions = []
        if store.isStreaming, AsideTools.command(text) == nil {
            // Waits above the composer until the reply ends, unless the user steers with it — still as a picture,
            // a voice or a video if that is what it was sent as.
            store.enqueue(text, attachments: images, documents: pdfs, mentions: mentioned,
                          createImage: imageMode, createVideo: videoMode, speak: speechMode)
            keepModeForTheNextAsk()
            return
        }
        // /btw goes through send even while a reply streams: the store answers it aside.
        store.send(text, attachments: images, documents: pdfs, mentions: mentioned,
                   createImage: imageMode, createVideo: videoMode, speak: speechMode)
        keepModeForTheNextAsk()
    }

    /// Making a picture, a voice or a video is a mode, not one message: after it is sent the mode stays on, so the
    /// next ask is the same kind (an edit used to come back as a normal chat once the mode was gone). The text box is
    /// emptied like after any message; "Draw it again" and editing the ask repeat a request.
    private func keepModeForTheNextAsk() {
        guard imageMode || videoMode || speechMode else { return }
        // An edit goes on changing the picture it started from: without it here the next ask would draw a new one.
        if imageMode, let source = lastSource { attachments = [source] }
    }

    /// Something shared with or opened in Blablador: a new chat with it in the composer, ready to ask about.
    private func handleShare() {
        guard isFrontWindow, siri.pendingShare != nil, let share = SiriCommandCenter.shared.claimShare() else { return }
        shareArrived = Date()
        store.newChat()
        if share.locked { store.lockNewChat() }
        draft = share.text
        droppedFiles += share.files
        inputFocused = true
    }

    private var isFrontWindow: Bool {
#if os(macOS)
        windowState == .key
#else
        true
#endif
    }

    private func handleSiri(_ command: String?) {
        guard let command, !command.isEmpty, isFrontWindow else { return }
        SiriCommandCenter.shared.consumePendingCommand()
        store.newChat()
        store.send(command)
    }
}

private struct ModelMenu: View {
    @EnvironmentObject private var store: ChatStore

    /// The model's name with its thinking effort, like "DeepSeek-V4.1-Flash · Medium".
    private var modelLabel: String {
        guard let effort = store.effort(for: store.selectedModel) else { return store.selectedModelName }
        return "\(store.selectedModelName) · \(effort.name)"
    }

    var body: some View {
        Menu {
            if store.chatModels.isEmpty {
                Text(store.modelsError ?? "Loading models…")
            }
            ForEach(store.chatModels) { model in
                let levels = ReasoningEffort.levels(for: model.id)
                if levels.isEmpty {
                    Button {
                        store.selectedModel = model.id
                    } label: {
                        if model.id == store.selectedModel {
                            Label(model.displayName, systemImage: "checkmark")
                        } else {
                            Text(model.displayName)
                        }
                    }
                } else {
                    // Models whose thinking can be set: pick the model with an effort.
                    Menu {
                        Section("Thinking effort") {
                            ForEach(levels) { level in
                                Button {
                                    store.selectedModel = model.id
                                    store.setEffort(level, for: model.id)
                                } label: {
                                    if model.id == store.selectedModel && store.effort(for: model.id) == level {
                                        Label(level.name, systemImage: "checkmark")
                                    } else {
                                        Text(level.name)
                                    }
                                }
                            }
                        }
                    } label: {
                        if model.id == store.selectedModel {
                            Label("\(model.displayName) · \(store.effort(for: model.id)?.name ?? "")", systemImage: "checkmark")
                        } else {
                            Text(model.displayName)
                        }
                    } primaryAction: {
                        store.selectedModel = model.id
                    }
                }
            }
        } label: {
#if os(macOS)
            // The window title already shows "Blablador"; use a native pop-up for the model.
            // No avatar: macOS 26 toolbars ignore the image frame and draw it full size.
            HStack(spacing: 5) {
                LatencyDot(model: store.selectedModel)
                Text(modelLabel)
            }
#else
            VStack(spacing: 0) {
                HStack(spacing: 6) {
                    Image("Avatar")
                        .resizable()
                        .interpolation(.high)
                        .frame(width: 20, height: 20)
                    Text("Blablador")
                        .scaledFont(.headline)
                        .foregroundStyle(.primary)
                }
                HStack(spacing: 2) {
                    // "deepseek-v4.1-flash-at-hzdr · Medium" is wider than a phone's title: rather than end
                    // in "…", show the effort only when it fits.
                    ViewThatFits(in: .horizontal) {
                        Text(modelLabel).fixedSize()
                        Text(store.selectedModelName).fixedSize()
                    }
                    .lineLimit(1)
                    LatencyDot(model: store.selectedModel)
                    Image(systemName: "chevron.down")
                        .imageScale(.small)
                }
                .scaledFont(.caption)
                .foregroundStyle(.secondary)
            }
#endif
        }
#if os(macOS)
        .menuStyle(.button)
        .fixedSize()
        .help("Model")
#else
        .menuStyle(.button)
        .buttonStyle(.plain)
#endif
    }
}

/// An example on the empty chat that shows something the app can do.
struct Suggestion: Hashable {
    /// What tapping the example does.
    enum Action: Hashable {
        /// Send the text right away (with its mentions).
        case send
        /// Put text in the composer for the user to finish, e.g. by pasting a link.
        case fill(String)
        /// Open something from the + panel (files, scan text…), with optional text in the composer.
        case panel(ToolsPanel.Action, fill: String?)
        case decision, cloneVoice, talk
        case video(String), image(String)
    }

    let icon: String
    let text: String
    var mentions: [Mention] = []
    var action = Action.send

    /// Always among the examples: features people otherwise don't find.
    var isFeatured: Bool {
        switch action {
        case .cloneVoice, .talk: true
        default: text.contains("Google Doc")
        }
    }

    /// `count` examples at random, with the featured ones.
    @MainActor
    static func pick(_ count: Int) -> [Suggestion] {
        let featured = all.filter(\.isFeatured)
        return (featured + all.filter { !$0.isFeatured }.shuffled().prefix(count - featured.count)).shuffled()
    }

    private static func tool(_ value: String) -> [Mention] { MentionCatalog.tools.filter { $0.value == value } }

    @MainActor
    static var all: [Suggestion] {
        var all: [Suggestion] = [
            Suggestion(icon: "doc.text", text: "Summarise a Google Doc: paste its link", action: .fill("Summarise this Google Doc and list what needs doing: ")),
            Suggestion(icon: "waveform", text: "Talk with Blablador: just speak and listen", action: .talk),
            Suggestion(icon: "person.wave.2", text: "Speak in my own voice: clone it in a few seconds", action: .cloneVoice),
            Suggestion(icon: "flag", text: "/goal Compare three electric cars under €40,000 and make a table", mentions: tool("web")),
            Suggestion(icon: "chart.xyaxis.line", text: "Plot the world population since 1950 and fit a trend line", mentions: tool("python")),
            Suggestion(icon: "tablecells", text: "Analyse a spreadsheet and chart the trends", action: .panel(.files, fill: "Analyse this file and make a chart of the main trends")),
            Suggestion(icon: "doc.richtext", text: "Ask questions about a PDF", action: .panel(.files, fill: "What are the key points of this document?")),
            Suggestion(icon: "text.viewfinder", text: "Read the text in a photo of a page", action: .panel(.scanText, fill: "Translate this into English")),
            Suggestion(icon: "arrow.triangle.branch", text: "Help me make a decision, step by step", action: .decision),
            Suggestion(icon: "newspaper", text: "What's new in supercomputing this week?", mentions: tool("web")),
            Suggestion(icon: "doc.text.magnifyingglass", text: "Read fz-juelich.de and tell me what's new there", mentions: tool("web")),
            Suggestion(icon: "calendar", text: "What's on my calendar this week?", mentions: tool("device")),
            Suggestion(icon: "clock", text: "Every weekday at 8, summarise the top AI news for me", mentions: tool("schedule")),
            Suggestion(icon: "checklist", text: "Plan a weekend trip to Jülich with a budget and a packing list", mentions: tool("plan")),
            Suggestion(icon: "paintbrush.pointed", text: "Draw a fox reading a book in a cosy library", action: .image("A fox reading a book in a cosy library, warm lamp light")),
            Suggestion(icon: "film", text: "Make a short video with sound", action: .video("A red panda sipping coffee in a café while rain falls outside")),
            Suggestion(icon: "function", text: "Solve x³ − 6x² + 11x − 6 = 0 and show the steps", mentions: tool("python")),
            Suggestion(icon: "brain", text: "What do you remember about me?", mentions: tool("memory")),
            Suggestion(icon: "text.magnifyingglass", text: "What did we talk about last week?", mentions: tool("chats")),
            Suggestion(icon: "books.vertical", text: "Answer from your own documents: make a knowledge base", action: .panel(.newKnowledge, fill: nil)),
            Suggestion(icon: "lightbulb", text: "Explain quantum computing in simple terms"),
            Suggestion(icon: "timer", text: "Set a timer for 12 minutes for the pasta"),
            Suggestion(icon: "alarm", text: "Wake me up at 7 tomorrow"),
            Suggestion(icon: "atom", text: "Fold a protein from its sequence on the GPUs", action: .panel(.proteins, fill: nil)),
            Suggestion(icon: "cube.transparent", text: "Turn photos of a room into a 3D model", action: .panel(.mapRoom, fill: nil)),
            Suggestion(icon: "sum", text: "Hunt for a counterexample: is n² + n + 41 always prime?", mentions: tool("python"))
        ]
#if os(macOS)
        all.append(Suggestion(icon: "terminal", text: "Work on code in a folder: read, edit, run", action: .panel(.workspace(), fill: nil)))
        all.append(Suggestion(icon: "checkmark.shield", text: "Check a code folder for security holes with several models", action: .panel(.securityAudit(), fill: nil)))
        all.append(Suggestion(icon: "square.stack.3d.up", text: "Which Shortcuts do I have? Run one for me"))
        all.append(Suggestion(icon: "function", text: "Prove that √2 is irrational, checked by Lean", action: .panel(.proof(text: "the square root of 2 is irrational"), fill: nil)))
#endif
        return all
    }
}

private struct WelcomeView: View {
    /// The keyboard is up on the phone: little room is left above the composer, so the greeting moves up and
    /// shrinks to stay whole instead of running under it.
    var compact = false
    let onPick: (Suggestion) -> Void

    /// Six examples, picked when the empty chat appears; More ideas shows them all.
    @State private var suggestions = Suggestion.pick(6)
    @State private var showingAll = false

    @EnvironmentObject private var store: ChatStore

    /// One of the greetings for this time of day, picked once when the screen appears, with the name after it.
    @State private var salutation = Greetings.now()

    private var greeting: String {
        store.userName.isEmpty ? salutation : "\(salutation), \(store.userName)"
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                Spacer(minLength: compact ? 4 : 40)
                VStack(alignment: .leading, spacing: 4) {
                    Text(greeting)
                        .foregroundStyle(Theme.gradient)
                    Text("How can I help you today?")
                        .foregroundStyle(.secondary.opacity(0.6))
                }
                .font(.system(size: compact ? 28 : 36, weight: .semibold))
                .animation(.easeOut(duration: 0.2), value: compact)

                // Two or three columns of compact cards: icon beside the text, no empty space.
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 210), spacing: 10)], spacing: 10) {
                    ForEach(showingAll ? Suggestion.all : suggestions, id: \.text) { suggestion in
                        Button { onPick(suggestion) } label: {
                            HStack(spacing: 12) {
                                Image(systemName: suggestion.icon)
                                    .foregroundStyle(Theme.gradient)
                                    .frame(width: 34, height: 34)
                                    .background(Theme.background, in: Circle())
                                Text(suggestion.text)
                                    .scaledFont(.subheadline)
                                    .multilineTextAlignment(.leading)
                                    .lineLimit(3)
                                    .foregroundStyle(.primary)
                                Spacer(minLength: 0)
                            }
                            .padding(12)
                            .frame(maxWidth: .infinity, minHeight: 74, alignment: .leading)
                            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
                            .contentShape(RoundedRectangle(cornerRadius: 16))
                        }
                        .buttonStyle(.plain)
                    }
                }
                Button {
                    withAnimation(.spring(duration: 0.3)) { showingAll.toggle() }
                } label: {
                    Label(showingAll ? "Fewer ideas" : "More ideas", systemImage: showingAll ? "chevron.up" : "sparkles")
                        .scaledFont(.subheadline, weight: .medium)
                        .foregroundStyle(Theme.gradient)
                }
                .buttonStyle(.plain)
                .frame(maxWidth: .infinity)
            }
            .padding(.horizontal, 24)
            .frame(maxWidth: 800)
            .frame(maxWidth: .infinity)
        }
    }
}

private struct ComposerView: View {
    @Binding var draft: String
    @Binding var attachments: [Data]
    @Binding var documents: [DocumentAttachment]
    @Binding var mentions: [Mention]
    @Binding var imageMode: Bool
    @Binding var videoMode: Bool
    @Binding var speechMode: Bool
    @Binding var droppedFiles: [URL]
    @ObservedObject var speech: SpeechRecognizer
#if os(macOS)
    @Environment(\.controlActiveState) private var controlActiveState
#else
    @State private var clipboardHasImage = false
    @State private var dismissedClipboard = -1
#endif
    var focused: FocusState<Bool>.Binding
    let onSend: () -> Void

    @EnvironmentObject private var store: ChatStore
    @State private var photoItems: [PhotosPickerItem] = []
    @State private var showPhotoPicker = false
    @State private var showCamera = false
    @State private var showFileImporter = false
    @State private var showKnowledge = false
    @State private var showOCRPicker = false
    /// Scan text: asks where the pictures come from; the file importer and camera then read text instead of attaching.
    @State private var showScanChoice = false
    @State private var showCloneVoice = false
    @State private var scanning = false
    @State private var showDecision = false
    @State private var showRoomMapper = false
    @State private var showProteins = false
    @State private var ocrItems: [PhotosPickerItem] = []
    @State private var readingPDFs = 0
    @State private var pdfError: String?
    @State private var showPanel = false
    /// Something picked in the panel that opens another sheet once the panel has closed.
    @State private var pendingAction: ToolsPanel.Action?
    /// A page of the panel opened by a / command.
    @State private var page: ToolsPanel.Page?
    /// A short line above the field saying what a / command switched (a toggle has nothing else to show).
    @State private var notice: String?
    /// The user message Up put back in the box (macOS): sending edits it with `ChatStore.edit` instead.
    @State private var editingID: UUID?

    /// Lines the field grows with; beyond that it scrolls inside itself.
    private static let maxLines = 6

    /// An "@name" being typed at the end of the draft.
    private static let mentionReference = #"(^|\s)@[^\s@]*$"#

    private var mentionQuery: String? {
        guard let range = draft.range(of: Self.mentionReference, options: .regularExpression) else { return nil }
        return String(draft[range].drop { $0 != "@" }.dropFirst())
    }

    /// A "#name" being typed at the end of the draft.
    private static let knowledgeReference = #"(^|\s)#[^\s#]*$"#

    private var knowledgeQuery: String? {
        guard let range = draft.range(of: Self.knowledgeReference, options: .regularExpression) else { return nil }
        return String(draft[range].drop { $0 != "#" }.dropFirst())
    }

    /// A "/command" being typed as the whole draft.
    private var slashQuery: String? {
        guard draft.hasPrefix("/"), !draft.contains(" "), !draft.contains("\n") else { return nil }
        return String(draft.dropFirst())
    }

    private var canSend: Bool {
        readingPDFs == 0 && (!draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !attachments.isEmpty || !documents.isEmpty)
    }

    /// What the send button says in its tooltip: Enter sends, once there is more than one line the key that
    /// starts a new one.
    private var sendHelp: String {
        draft.contains("\n") ? "Send (↩)" : ""
    }

    private var placeholder: String {
        if speech.isRecording { return "Listening…" }
        if speechMode { return "What should be said?" }
        if videoMode { return attachments.isEmpty ? "Describe a video, with its sounds" : "Describe what happens next" }
        if imageMode { return attachments.isEmpty ? "Describe an image" : "Describe the change" }
        return "Ask Blablador"
    }

    /// The text field and its buttons; `body` adds pickers and sheets (split so the compiler can type-check it).
    private var field: some View {
        VStack(alignment: .leading, spacing: 8) {
#if os(iOS)
            if clipboardHasImage {
                pasteBar
            }
#endif
            if !attachments.isEmpty {
                attachmentStrip
            }
            if !documents.isEmpty || readingPDFs > 0 {
                documentStrip
            }
            WorkspaceChip()
            if !store.activeKnowledge.isEmpty {
                ActiveKnowledgeStrip()
            }
            if !mentions.isEmpty {
                MentionChips(mentions: mentions) { mention in mentions.removeAll { $0.id == mention.id } }
            }
            if let query = mentionQuery {
                MentionSuggestions(query: query) { mention in
                    if let range = draft.range(of: Self.mentionReference, options: .regularExpression) {
                        draft.replaceSubrange(range, with: draft[range].first == "@" ? "" : " ")
                    }
                    if !mentions.contains(mention) { mentions.append(mention) }
                }
            }
            if editingID != nil {
                Label("Editing your last message · Esc to cancel", systemImage: "pencil")
                    .scaledFont(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.top, 4)
            }
            if let notice {
                Label(notice, systemImage: "checkmark.circle")
                    .scaledFont(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.top, 4)
                    .transition(.opacity)
            }
            if let query = slashQuery {
                SlashSuggestions(query: query) { command in draft = "/\(command) " }
            }
            if let query = knowledgeQuery {
                KnowledgeSuggestions(query: query) { base in
                    // Replace the typed #reference with the chip.
                    if let range = draft.range(of: Self.knowledgeReference, options: .regularExpression) {
                        draft.replaceSubrange(range, with: draft[range].first == "#" ? "" : " ")
                    }
                    if !store.activeKnowledge.contains(base.id) { store.toggleKnowledge(base.id) }
                }
            }
            if imageMode {
                imageModeChip
            }
            if videoMode {
                videoModeChip
            }
            if speechMode {
                HStack(spacing: 8) {
                    SpeechModeChip { speechMode = false }
                    SpeechMarkupMenu(draft: $draft)
                }
                .padding(.leading, 8)
                .padding(.top, 4)
            }
            HStack(alignment: .bottom, spacing: 4) {
                Button { showPanel = true } label: {
                    Image(systemName: "plus")
                        .scaledFont(.title3)
                        .frame(width: 40, height: 40)
                        .foregroundStyle(.primary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Attach and tools")
                .help("Attach and tools")

                // The field grows with the text up to six lines, then scrolls inside itself (the end stays in view).
                TextField(placeholder, text: $draft, axis: .vertical)
                    .textFieldStyle(.plain)
                    .scaledFont(.body)
                    .focused(focused)
                    .padding(.vertical, 10)
                    .padding(.leading, 4)
                    .onSubmit { if canSend { submit() } }
                    .lineLimit(1...Self.maxLines)
                    .fixedSize(horizontal: false, vertical: true)
                    .composerReturnKey(send: submit, canSend: { canSend }, draft: $draft)
#if os(macOS)
                    // Up and Esc are caught before the field's text view, which uses the arrows to move the caret
                    // and never lets SwiftUI's onKeyPress see them.
                    .background(ComposerKeys(
                        up: {
                            guard focused.wrappedValue, draft.isEmpty, !store.isStreaming,
                                  let last = store.current?.messages.last(where: { $0.role == .user && !$0.content.isEmpty })
                            else { return false }
                            editingID = last.id
                            draft = last.content
                            return true
                        },
                        escape: {
                            guard focused.wrappedValue, editingID != nil else { return false }
                            editingID = nil
                            draft = ""
                            return true
                        }))
#endif

                Button {
                    speech.toggle()
                } label: {
                    Image(systemName: speech.isRecording ? "waveform" : "mic")
                        .symbolEffect(.variableColor.iterative, isActive: speech.isRecording)
                        .scaledFont(.title3)
                        .frame(width: 40, height: 40)
                        .foregroundStyle(speech.isRecording ? AnyShapeStyle(Theme.gradient) : AnyShapeStyle(.primary))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(speech.isRecording ? "Stop dictation" : "Dictate")

                if store.isStreaming && !canSend {
                    Button(action: store.stop) {
                        Image(systemName: "stop.fill")
                            .scaledFont(.body)
                            .frame(width: 40, height: 40)
                            .foregroundStyle(Theme.background)
                            .background(.primary, in: Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Stop generating")
                } else if canSend {
                    Button(action: submit) {
                        Image(systemName: speechMode ? "waveform" : imageMode ? "paintbrush.pointed.fill" : videoMode ? "film.fill" : "arrow.up")
                            .scaledFont(.body, weight: .semibold)
                            .frame(width: 40, height: 40)
                            .foregroundStyle(.white)
                            .background(Theme.gradient, in: Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(store.isStreaming ? "Queue message" : speechMode ? "Speak" : imageMode ? "Create image" : videoMode ? "Create video" : "Send")
                    .help(store.isStreaming ? "Send when the reply is done; Steer sends it now" : sendHelp)
                    .transition(.scale.combined(with: .opacity))
                } else if !speech.isRecording {
                    Button { store.talking = true } label: {
                        Image(systemName: "waveform")
                            .scaledFont(.body, weight: .semibold)
                            .frame(width: 40, height: 40)
                            .foregroundStyle(.white)
                            .background(Theme.gradient, in: Circle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Talk with Blablador")
                    .help("Talk with Blablador: speak and hear the answers")
                    .transition(.scale.combined(with: .opacity))
                }
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 28))
        .overlay {
            RoundedRectangle(cornerRadius: 28)
                .strokeBorder(Theme.gradient, lineWidth: speech.isRecording ? 2 + CGFloat(speech.audioLevel) * 3 : 0)
                .animation(.easeOut(duration: 0.1), value: speech.audioLevel)
        }
        .animation(.spring(duration: 0.25), value: canSend)
        .animation(.spring(duration: 0.25), value: attachments.count)
        .animation(.spring(duration: 0.25), value: documents.count)
        .onChange(of: draft) { _, text in if text.isEmpty { editingID = nil } }
        .onChange(of: store.current?.id) { _, _ in editingID = nil }
        .onChange(of: imageMode) { _, on in if on { speechMode = false; videoMode = false } }
        .onChange(of: speechMode) { _, on in if on { imageMode = false; videoMode = false } }
        .onChange(of: videoMode) { _, on in if on { imageMode = false; speechMode = false } }
        .padding(.horizontal)
        .padding(.bottom, 8)
        .padding(.top, 4)
        .frame(maxWidth: 800)
        .frame(maxWidth: .infinity)
    }

    var body: some View {
        field
        .onReceive(NotificationCenter.default.publisher(for: WhatsNew.openPanel)) { _ in showPanel = true }
        .onReceive(NotificationCenter.default.publisher(for: VoiceConversation.open)) { note in
            VoiceConversation.firstQuestion = note.object as? String
            store.talking = true
        }
        .onReceive(NotificationCenter.default.publisher(for: WhatsNew.runPanelAction)) { note in
            guard let action = note.object as? ToolsPanel.Action else { return }
            pendingAction = action
            runPendingAction()
        }
        .sheet(isPresented: $showPanel, onDismiss: runPendingAction) {
            ToolsPanel(imageMode: $imageMode, videoMode: $videoMode, speechMode: $speechMode) { action in
                pendingAction = action
                showPanel = false
            }
            .environmentObject(store)
#if os(iOS)
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
#else
            .frame(minWidth: 440, minHeight: 620)
#endif
        }
        .photosPicker(isPresented: $showPhotoPicker, selection: $photoItems, maxSelectionCount: 4, matching: .images)
        .onChange(of: photoItems) { _, items in
            guard !items.isEmpty else { return }
            Task {
                for item in items {
                    if let data = try? await item.loadTransferable(type: Data.self) {
                        attachments.append(ImageStore.jpeg(from: data, maxPixelSize: 2048, quality: 0.9) ?? data)
                    }
                }
                photoItems = []
            }
        }
        .sheet(isPresented: $showDecision) {
            DecisionView().environmentObject(store)
        }
        .sheet(item: $page) { page in
            NavigationStack {
                Group {
                    switch page {
                    case .voices: VoicesView()
                    case .connect: MCPServersView()
                    case .skills: SkillsView()
                    case .tasks: TasksView()
                    case .permissions: PermissionsView()
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) { Button("Done") { self.page = nil } }
                }
            }
            .environmentObject(store)
#if os(macOS)
            .frame(minWidth: 480, minHeight: 480)
#endif
        }
        .sheet(isPresented: $showRoomMapper) {
            RoomMapperView().environmentObject(store)
        }
        .sheet(isPresented: $showProteins) {
            ProteinsView().environmentObject(store)
        }
        .photosPicker(isPresented: $showOCRPicker, selection: $ocrItems, maxSelectionCount: 10, matching: .images)
        .onChange(of: ocrItems) { _, items in
            guard !items.isEmpty else { return }
            ocrItems = []
            readingPDFs += 1
            Task {
                defer { readingPDFs -= 1 }
                for (number, item) in items.enumerated() {
                    let name = items.count > 1 ? "Photo text \(number + 1)" : "Photo text"
                    do {
                        guard let data = try await item.loadTransferable(type: Data.self) else { continue }
                        documents.append(try await PDFExtractor.extract(photo: data, name: name, api: store.api))
                    } catch {
                        pdfError = "\(name): \(error.localizedDescription)"
                    }
                }
            }
        }
        .fileImporter(isPresented: $showFileImporter, allowedContentTypes: scanning ? [.image, .pdf] : [.image, .pdf] + DataFiles.contentTypes, allowsMultipleSelection: true) { result in
            let scan = scanning
            scanning = false
            guard case .success(let urls) = result else { return }
            if scan { scanFiles(urls) } else { addFiles(urls) }
        }
        .sheet(isPresented: $showCloneVoice) { AddVoiceView().environmentObject(store) }
        .confirmationDialog("Read text from", isPresented: $showScanChoice) {
            if CameraPicker.isAvailable {
                Button("Camera") { scanning = true; showCamera = true }
            }
            Button("Photos") { showOCRPicker = true }
            Button("Files") { scanning = true; showFileImporter = true }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Blablador reads the text in pictures and attaches it to your message.")
        }
#if os(iOS)
        .onAppear { refreshClipboard() }
        .onReceive(NotificationCenter.default.publisher(for: UIPasteboard.changedNotification)) { _ in refreshClipboard() }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in refreshClipboard() }
        .animation(.spring(duration: 0.25), value: clipboardHasImage)
#endif
#if os(macOS)
        .onReceive(NotificationCenter.default.publisher(for: .pasteAttachment)) { note in
            // Any window of the app may take it: the picture goes into the composer either way, and refusing it
            // because this window isn't the key one is how a ⌘V on a screenshot did nothing at all.
            if pasteImage() { (note.object as? PasteRequest)?.handled = true }
        }
#endif
        .onChange(of: droppedFiles) { _, urls in
            guard !urls.isEmpty else { return }
            droppedFiles = []
            addFiles(urls)
        }
        .sheet(isPresented: $showKnowledge) {
            NavigationStack {
                KnowledgeListView()
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { showKnowledge = false }
                        }
                    }
            }
            .environmentObject(store)
#if os(macOS)
            .frame(minWidth: 480, minHeight: 480)
#endif
        }
        .alert("Couldn't read text", isPresented: Binding(get: { pdfError != nil }, set: { if !$0 { pdfError = nil } })) {
            Button("OK") {}
        } message: {
            Text(pdfError ?? "")
        }
#if os(iOS)
        .fullScreenCover(isPresented: $showCamera) {
            CameraPicker { data in cameraPicture(data) }
                .ignoresSafeArea()
        }
#else
        .sheet(isPresented: $showCamera) {
            CameraPicker { data in cameraPicture(ImageStore.jpeg(from: data, maxPixelSize: 2048, quality: 0.9) ?? data) }
        }
#endif
    }

#if os(iOS)
    /// Offers a copied image with the system Paste button, which needs no permission prompt.
    private var pasteBar: some View {
        HStack(spacing: 10) {
            Image(systemName: "photo.on.rectangle").foregroundStyle(.secondary)
            Text("Image on the clipboard").scaledFont(.subheadline).foregroundStyle(.secondary)
            Spacer()
            PasteButton(supportedContentTypes: [.image]) { providers in
                Task { await attach(providers) }
            }
            .labelStyle(.titleAndIcon)
            .buttonBorderShape(.capsule)
            .controlSize(.small)
            Button { dismissedClipboard = UIPasteboard.general.changeCount; clipboardHasImage = false } label: {
                Image(systemName: "xmark").scaledFont(.caption, weight: .semibold)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .accessibilityLabel("Hide")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(Theme.surface, in: Capsule())
    }

    /// Checks the clipboard without reading it, so iOS doesn't ask for permission.
    private func refreshClipboard() {
        let board = UIPasteboard.general
        clipboardHasImage = board.hasImages && board.changeCount != dismissedClipboard
    }

    private func attach(_ providers: [NSItemProvider]) async {
        for provider in providers {
            guard let type = provider.registeredContentTypes.first(where: { $0.conforms(to: .image) }) else { continue }
            let data: Data? = await withCheckedContinuation { continuation in
                _ = provider.loadDataRepresentation(for: type) { data, _ in continuation.resume(returning: data) }
            }
            if let data {
                attachments.append(ImageStore.jpeg(from: data, maxPixelSize: 2048, quality: 0.9) ?? data)
            }
        }
        dismissedClipboard = UIPasteboard.general.changeCount
        clipboardHasImage = false
    }
#endif

    /// Attaches an image, or image and PDF files, from the clipboard. Returns whether there was one.
    @discardableResult
    private func pasteImage() -> Bool {
#if os(iOS)
        guard UIPasteboard.general.hasImages else {
            pdfError = "The clipboard has no image. Copy an image first, then choose Paste image."
            return false
        }
        // Wait for the menu to close, or iOS can't show its "Allow Paste" question.
        Task {
            try? await Task.sleep(for: .milliseconds(400))
            await attach(UIPasteboard.general.itemProviders)
        }
        return true
#else
        let board = NSPasteboard.general
        let files = (board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? [])
            .filter { url in
                guard let type = UTType(filenameExtension: url.pathExtension) else { return false }
                return type.conforms(to: .image) || type.conforms(to: .pdf)
            }
        if !files.isEmpty {
            addFiles(files)
            return true
        }
        guard let image = NSImage(pasteboard: board), let tiff = image.tiffRepresentation else { return false }
        attachments.append(ImageStore.jpeg(from: tiff, maxPixelSize: 2048, quality: 0.9) ?? tiff)
        return true
#endif
    }

    /// Images become photo attachments; PDFs are read into text.
    private func addFiles(_ urls: [URL]) {
        for url in urls {
            let type = UTType(filenameExtension: url.pathExtension)
            if type?.conforms(to: .image) == true {
                let accessing = url.startAccessingSecurityScopedResource()
                defer { if accessing { url.stopAccessingSecurityScopedResource() } }
                if let data = try? Data(contentsOf: url) {
                    attachments.append(ImageStore.jpeg(from: data, maxPixelSize: 2048, quality: 0.9) ?? data)
                } else {
                    pdfError = "\(url.lastPathComponent): couldn't open the image."
                }
            } else if type?.conforms(to: .pdf) == true {
                readingPDFs += 1
                Task {
                    defer { readingPDFs -= 1 }
                    do {
                        documents.append(try await PDFExtractor.extract(from: url, api: store.api))
                    } catch {
                        pdfError = "\(url.lastPathComponent): \(error.localizedDescription)"
                    }
                }
            } else if DataFiles.supports(url) {
                do {
                    documents.append(try DataFiles.attach(url))
                } catch {
                    pdfError = "\(url.lastPathComponent): \(error.localizedDescription)"
                }
            } else {
                pdfError = "\(url.lastPathComponent): only images, PDFs and data files (CSV, Excel, JSON…) can be attached."
            }
        }
    }

    /// A camera picture: attached, or read as text when scanning.
    private func cameraPicture(_ data: Data) {
        guard scanning else { return attachments.append(data) }
        scanning = false
        readingPDFs += 1
        Task {
            defer { readingPDFs -= 1 }
            do {
                documents.append(try await PDFExtractor.extract(photo: data, name: "Scanned text", api: store.api))
            } catch {
                pdfError = "Scanned text: \(error.localizedDescription)"
            }
        }
    }

    /// Reads the text of picture files; PDFs are read as usual (scanned pages included).
    private func scanFiles(_ urls: [URL]) {
        let pdfs = urls.filter { UTType(filenameExtension: $0.pathExtension)?.conforms(to: .pdf) == true }
        addFiles(pdfs)
        let pictures = urls.filter { !pdfs.contains($0) }
        guard !pictures.isEmpty else { return }
        readingPDFs += 1
        Task {
            defer { readingPDFs -= 1 }
            for url in pictures {
                let accessing = url.startAccessingSecurityScopedResource()
                defer { if accessing { url.stopAccessingSecurityScopedResource() } }
                do {
                    let data = try Data(contentsOf: url)
                    documents.append(try await PDFExtractor.extract(photo: data, name: url.deletingPathExtension().lastPathComponent, api: store.api))
                } catch {
                    pdfError = "\(url.lastPathComponent): \(error.localizedDescription)"
                }
            }
        }
    }

    /// Sends the draft, unless it is a / command for something in the + panel: then that runs instead.
    private func submit() {
        if let id = editingID {
            editingID = nil
            if store.current?.messages.contains(where: { $0.id == id }) == true, !store.isStreaming {
                store.edit(id, to: draft)
                draft = ""
                return
            }
        }
        if runSlashCommand() { return }
        onSend()
    }

    private func runSlashCommand() -> Bool {
        guard let (_, argument) = SlashCommand.parse(draft), let action = SlashCommand.action(for: draft) else { return false }
#if os(macOS)
        // Typed /proof goes to bla as it is, bare too (it then says what is installed and how to start).
        if case let .proof(text) = action {
            draft = ""
            LeanProof.shared.begin(text, store: store)
            return true
        }
        if case let .paper(text) = action {
            draft = ""
            LeanProof.shared.beginPaper(text, store: store)
            return true
        }
#endif
        switch action {
        case let .mode(_, ask): draft = ask
        case .securityAudit, .workspace, .proof, .toggle(_, on: .some): draft = ""
        default: draft = argument
        }
        pendingAction = action
        runPendingAction()
        return true
    }

    private func showNotice(_ text: String) {
        withAnimation { notice = text }
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.5))
            if notice == text { withAnimation { notice = nil } }
        }
    }

    private func runPendingAction() {
        guard let action = pendingAction else { return }
        pendingAction = nil
        switch action {
        case .camera: showCamera = true
        case .photos: showPhotoPicker = true
        case .files: showFileImporter = true
        case .paste: pasteImage()
        case .scanText: showScanChoice = true
        case .decide: showDecision = true
        case .mapRoom: showRoomMapper = true
        case .proteins: showProteins = true
        case let .paper(text):
#if os(macOS)
            if text.isEmpty {
                draft = "/paper "
                focused.wrappedValue = true
            } else {
                LeanProof.shared.beginPaper(text, store: store)
            }
#else
            _ = text
#endif
        case let .proof(text):
#if os(macOS)
            // From the + panel the statement still has to be typed; from an idea it is given.
            if text.isEmpty {
                draft = "/proof "
                focused.wrappedValue = true
            } else {
                LeanProof.shared.begin(text, store: store)
            }
#endif
        case let .securityAudit(path):
#if os(macOS)
            if let message = SecurityAudit.shared.begin(typed: (path as NSString).expandingTildeInPath, store: store) {
                showNotice(message)
            }
#endif
        case let .mode(mode, _):
            imageMode = mode == .image
            videoMode = mode == .video
            speechMode = mode == .speech
            focused.wrappedValue = true
        case let .toggle(tool, on):
            let on = on ?? !tool.isOn(store)
            tool.set(on, store)
            showNotice("\(tool.title) is \(on ? "on" : "off")")
        case let .page(page): self.page = page
        case .newKnowledge: showKnowledge = true
        case .cloneVoice: showCloneVoice = true
        case .talk: store.talking = true
        case let .workspace(path):
#if os(macOS)
            let typed = (path as NSString).expandingTildeInPath
            var isFolder: ObjCBool = false
            if !typed.isEmpty, FileManager.default.fileExists(atPath: typed, isDirectory: &isFolder), isFolder.boolValue {
                store.workspace = URL(fileURLWithPath: typed, isDirectory: true)
            } else if let url = chooseWorkspace() {
                store.workspace = url
            }
#endif
        }
    }

    private var videoModeChip: some View {
        HStack(spacing: 6) {
            Menu {
                Picker("Length", selection: Binding(get: { store.videoSeconds }, set: { store.videoSeconds = $0 })) {
                    ForEach(BlabladorAPI.videoDurations, id: \.self) { Text("\($0) seconds").tag($0) }
                }
                if attachments.isEmpty {
                    Picker("Shape", selection: Binding(get: { store.videoAspect }, set: { store.videoAspect = $0 })) {
                        ForEach(BlabladorAPI.videoAspects, id: \.id) { Text("\($0.name) \($0.id)").tag($0.id) }
                    }
                }
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "film.fill")
                    Text(attachments.isEmpty ? "Video · \(store.videoSeconds) s · \(store.videoAspectName)" : "Video from image · \(store.videoSeconds) s")
                    Image(systemName: "chevron.down")
                        .imageScale(.small)
                }
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .fixedSize()
            .accessibilityLabel("Video length and shape")
            Button {
                videoMode = false
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Leave video mode")
        }
        .scaledFont(.caption, weight: .medium)
        .foregroundStyle(.white)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Theme.gradient, in: Capsule())
        .padding(.leading, 8)
        .padding(.top, 4)
    }

    private var imageModeChip: some View {
        HStack(spacing: 6) {
            if attachments.isEmpty {
                // Model for new images can be switched right here.
                Menu {
                    ForEach(BlabladorAPI.imageModels, id: \.id) { model in
                        Button {
                            store.imageModel = model.id
                        } label: {
                            if model.id == store.imageModel {
                                Label(model.name, systemImage: "checkmark")
                            } else {
                                Text(model.name)
                            }
                        }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "paintbrush.pointed.fill")
                        Text(store.imageModelName)
                        Image(systemName: "chevron.down")
                            .imageScale(.small)
                    }
                }
                .menuStyle(.button)
                .buttonStyle(.plain)
                .fixedSize()
                .accessibilityLabel("Image model, \(store.imageModelName)")
            } else {
                Image(systemName: "paintbrush.pointed.fill")
                Text("Edit image · Qwen-Image")
            }
            Button {
                imageMode = false
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Leave image mode")
        }
        .scaledFont(.caption, weight: .medium)
        .foregroundStyle(.white)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Theme.gradient, in: Capsule())
        .padding(.leading, 8)
        .padding(.top, 4)
    }

    private var attachmentStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Array(attachments.enumerated()), id: \.offset) { index, data in
                    ZStack(alignment: .topTrailing) {
                        AttachmentThumbnail(data: data)
                            .frame(width: 64, height: 64)
                            .clipShape(RoundedRectangle(cornerRadius: 12))
                        Button {
                            attachments.remove(at: index)
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .symbolRenderingMode(.palette)
                                .foregroundStyle(.white, .black.opacity(0.6))
                        }
                        .buttonStyle(.plain)
                        .padding(3)
                        .accessibilityLabel("Remove image")
                    }
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 6)
        }
    }
}

extension ComposerView {
    private var documentStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(documents) { document in
                    DocumentChip(document: document) {
                        documents.removeAll { $0.id == document.id }
                    }
                }
                if readingPDFs > 0 {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.small)
                        Text("Reading text…")
                    }
                    .scaledFont(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 6)
        }
    }
}

/// A PDF attachment: file name, page count and whether OCR was used.
struct DocumentChip: View {
    let document: DocumentAttachment
    var onRemove: (() -> Void)?

    private var detail: String {
        if document.dataFile != nil { return "Data file" }
        let pages = document.pageCount == 1 ? "1 page" : "\(document.pageCount) pages"
        return document.ocrPageCount > 0 ? "\(pages) · OCR" : pages
    }

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: document.dataFile != nil ? "tablecells" : "doc.richtext")
                .scaledFont(.title3)
                .foregroundStyle(Theme.gradient)
            VStack(alignment: .leading, spacing: 1) {
                Text(document.name)
                    .scaledFont(.caption, weight: .medium)
                    .lineLimit(1)
                Text(detail)
                    .scaledFont(.caption2)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: 180, alignment: .leading)
            if onRemove == nil, let url = DataFiles.namedCopy(of: document) {
#if os(macOS)
                Button { NSWorkspace.shared.open(url) } label: { Image(systemName: "arrow.up.forward.app") }
                    .buttonStyle(.plain)
                    .help("Open \(document.name)")
                    .accessibilityLabel("Open \(document.name)")
#endif
                ShareLink(item: url) { Image(systemName: "square.and.arrow.up") }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Share or save \(document.name)")
            }
            if let onRemove {
                Button(action: onRemove) {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove \(document.name)")
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(Theme.background.opacity(0.6), in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.secondary.opacity(0.3)))
    }
}

private struct AttachmentThumbnail: View {
    let data: Data

    var body: some View {
        if let source = CGImageSourceCreateWithData(data as CFData, nil),
           let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
               kCGImageSourceCreateThumbnailFromImageAlways: true,
               kCGImageSourceCreateThumbnailWithTransform: true,
               kCGImageSourceThumbnailMaxPixelSize: 200
           ] as CFDictionary) {
            Image(decorative: image, scale: 1)
                .resizable()
                .scaledToFill()
        } else {
            Color.gray
        }
    }
}

#if os(macOS)
extension Notification.Name {
    /// Asks the key window's composer to attach what's on the clipboard.
    static let pasteAttachment = Notification.Name("pasteAttachment")
}

/// Lets the composer report that it took the paste, so the text field doesn't paste too.
final class PasteRequest {
    var handled = false

    /// An image (a screenshot, a copied picture), or copied image/PDF files from Finder.
    ///
    /// Text alongside the picture doesn't change that: web pages and many apps put a plain-text fallback on the
    /// clipboard next to the image, and insisting there be no text made ⌘V paste only that text and quietly lose the
    /// picture.
    static var clipboardHasAttachment: Bool {
        let board = NSPasteboard.general
        let files = board.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        if files.contains(where: { ["png", "jpg", "jpeg", "heic", "gif", "tiff", "webp", "bmp", "pdf"].contains($0.pathExtension.lowercased()) }) {
            return true
        }
        return NSImage.canInit(with: board)
    }
}
#endif

/// Keeps the end of the chat in view while a reply streams; scrolling up stops that, scrolling back to the end
/// starts it again. Older systems always follow.
private struct FollowsBottom: ViewModifier {
    @Binding var following: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18, macOS 15, *) {
            content.modifier(FollowsBottomTracking(following: $following))
        } else {
            content
        }
    }
}

@available(iOS 18, macOS 15, *)
private struct FollowsBottomTracking: ViewModifier {
    @Binding var following: Bool

    private struct Position: Equatable {
        var offset: CGFloat
        var atBottom: Bool
        var height: CGFloat
        var visible: CGFloat
    }

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: Position.self) { geometry in
                Position(offset: geometry.contentOffset.y,
                         atBottom: geometry.contentOffset.y + geometry.containerSize.height >= geometry.contentSize.height - 60,
                         height: geometry.contentSize.height,
                         visible: geometry.containerSize.height)
            } action: { old, new in
                // The app only ever scrolls down, so moving up is the user: stop following at once, before the
                // next piece of the reply pulls the view back. Scroll phases aren't enough on the Mac, where a
                // mouse wheel scrolls without them. Following starts again when the user scrolls back to the end.
                // Content that got shorter (a status line gone, thinking folded) or a view that changed size (the
                // keyboard) moves the offset by itself; that isn't the user, and taking it for them stopped following
                // the reply in the middle of a search.
                // A reply shorter than the screen also moves the offset (below zero) while the view stays at the end.
                if new.offset < old.offset - 1, !new.atBottom, new.height >= old.height - 1, abs(new.visible - old.visible) < 1 {
                    if following { following = false }
                } else if !following, new.atBottom, new.offset > old.offset {
                    following = true
                }
            }
    }
}

#if os(macOS)
/// Calls `action` when the mouse goes down inside this view's area, without taking the click.
private struct MouseDownObserver: NSViewRepresentable {
    let action: () -> Void

    func makeNSView(context: Context) -> ObserverView {
        let view = ObserverView()
        view.action = action
        return view
    }

    func updateNSView(_ view: ObserverView, context: Context) {
        view.action = action
    }

    final class ObserverView: NSView {
        var action: (() -> Void)?
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
                if let self, event.window === self.window, self.bounds.contains(self.convert(event.locationInWindow, from: nil)) {
                    self.action?()
                }
                return event
            }
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}
#endif

private extension View {
    /// Enter sends the draft; Shift+Enter, and Cmd+Enter (Ctrl+Enter too), start a new line instead. A multiline
    /// `TextField` on macOS would otherwise take Return as "submit" in a way we can't see, so the key is handled
    /// here: ours sends, and a modified one puts the line break in at the caret. Only a hardware keyboard gets this
    /// far — a phone's on-screen keyboard delivers no key events, so its Return still makes the line, and the send
    /// button is how a message goes.
    @ViewBuilder
    func composerReturnKey(send: @escaping () -> Void, canSend: @escaping () -> Bool, draft: Binding<String>) -> some View {
        onKeyPress(keys: [.return], phases: .down) { press in
            switch ComposerReturn.action(shift: press.modifiers.contains(.shift),
                                         command: press.modifiers.contains(.command),
                                         control: press.modifiers.contains(.control),
                                         commandSends: ComposerReturn.commandSends) {
            case .send:
                if canSend() { send() }
                return .handled
            case .newLine:
#if os(macOS)
                ComposerEditing.insertLineBreak(in: draft)
                return .handled
#else
                // iOS inserts the line break in a field with more than one line by itself; handling it here would
                // drop it.
                return .ignored
#endif
            }
        }
    }
}

/// Which way the return key goes in the composer. A type of its own so the rule can be tested without a view.
enum ComposerReturn {
    enum Action { case send, newLine }

    /// The setting "Send with Cmd+Enter": Enter makes a new line and Cmd+Enter (or Ctrl+Enter) sends.
    static let commandSendsKey = "commandEnterSends"
    static var commandSends: Bool { UserDefaults.standard.bool(forKey: commandSendsKey) }

    /// Enter sends. Any modifier — Shift for a line, Cmd or Ctrl for the habit — makes a new line instead.
    /// With `commandSends`, Cmd+Enter or Ctrl+Enter sends and Enter (or Shift+Enter) makes the line.
    static func action(shift: Bool = false, command: Bool = false, control: Bool = false, commandSends: Bool = false) -> Action {
        if commandSends {
            return !shift && (command || control) ? .send : .newLine
        }
        return shift || command || control ? .newLine : .send
    }
}

#if os(macOS)
/// A line break where the caret is: SwiftUI has no way to put one into its `TextField` from outside.
enum ComposerEditing {
    static func insertLineBreak(in draft: Binding<String>) {
        // While the text is being edited, the field's editor is the window's first responder: it holds the text
        // and knows where the caret is.
        if let editor = NSApp.keyWindow?.firstResponder as? NSTextView {
            editor.insertText("\n", replacementRange: editor.selectedRange())
            // The editor reports the change to SwiftUI, which writes it back into `draft`.
            if draft.wrappedValue == editor.string { return }
            draft.wrappedValue = editor.string
            return
        }
        draft.wrappedValue += "\n"
    }
}
#endif

/// A message waiting for the reply to end, above the composer: Steer sends it now, the bin removes it,
/// and tapping it puts it back into the composer to change.
private struct QueuedMessageRow: View {
    @EnvironmentObject private var store: ChatStore
    let item: ChatStore.QueuedMessage
    let onEdit: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "text.line.first.and.arrowtriangle.forward")
                .foregroundStyle(.secondary)
            Text(item.text.isEmpty ? "Attachment" : item.text)
                .scaledFont(.subheadline)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
                .onTapGesture(perform: onEdit)
            Button { store.steer(item.id) } label: {
                Label("Steer", systemImage: "arrow.turn.down.right")
            }
            .buttonStyle(.borderless)
            .scaledFont(.subheadline)
            .help("Stop the reply and send this now")
            Button { store.removeQueued(item.id) } label: {
                Image(systemName: "trash")
            }
            .buttonStyle(.borderless)
            .foregroundStyle(.secondary)
            .accessibilityLabel("Remove from queue")
            Menu {
                Button { onEdit() } label: { Label("Edit", systemImage: "pencil") }
                Button { store.steer(item.id) } label: { Label("Send now", systemImage: "arrow.up") }
                Button(role: .destructive) { store.removeQueued(item.id) } label: { Label("Remove", systemImage: "trash") }
            } label: {
                Image(systemName: "ellipsis")
                    .frame(width: 24, height: 24)
            }
            .menuStyle(.button)
            .buttonStyle(.borderless)
            .foregroundStyle(.secondary)
            .fixedSize()
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(.thinMaterial, in: RoundedRectangle(cornerRadius: 14))
        .padding(.horizontal, 12)
        .padding(.bottom, 4)
    }
}

/// Cheerful, short and a little potato: a greeting for each part of the day. No commas inside, since the name follows
/// one. Kept the same as `Greetings` on Android (`ui/ChatScreen.kt`).
enum Greetings {
    static let morning = ["Good morning", "Rise and shine", "Rise and spud", "Top of the morning", "Hash brown hour", "Fresh from the field", "Up and sprouting", "Sunshine spud morning", "Breakfast potatoes ready", "Bright and early tater"]
    static let afternoon = ["Good afternoon", "Happy afternoon", "Peak potato hours", "Chips and cheers", "Lunch-powered and ready", "Golden afternoon", "Spud-tacular afternoon", "Afternoon mash-up", "Sunny side of the spud", "Midday fries and smiles"]
    static let evening = ["Good evening", "Lovely evening", "Roast potato o'clock", "Fry friends assemble", "Mashed and mellow", "Golden-fried evening", "Jacket potato weather", "Cozy gratin hour", "Evening spud check", "Dinner's in the oven"]
    static let night = ["Still up", "Night owl spud", "Midnight snack time", "Moonlit mash", "Late-night tater", "Stars and starches", "Couch potato hours", "Midnight fries", "Sleepy spud shift", "Warm chips for night owls"]

    static func list(hour: Int) -> [String] {
        switch hour {
        case 5..<12: morning
        case 12..<18: afternoon
        case 18..<22: evening
        default: night
        }
    }

    static func now() -> String {
        list(hour: Calendar.current.component(.hour, from: Date())).randomElement() ?? "Good day"
    }
}

#if os(macOS)
/// Up in an empty composer (edit the last question) and Esc (stop editing), caught with a local key monitor: the
/// multi-line field's text view takes the arrow keys for the caret before SwiftUI's `onKeyPress` sees them. The
/// handlers say whether they used the key; only Up and Esc without Shift, Control, Option or Command are offered.
struct ComposerKeys: NSViewRepresentable {
    var up: () -> Bool
    var escape: () -> Bool

    final class Coordinator {
        var up: () -> Bool = { false }
        var escape: () -> Bool = { false }
        var monitor: Any?
        deinit { if let monitor { NSEvent.removeMonitor(monitor) } }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSView {
        let coordinator = context.coordinator
        coordinator.monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak coordinator] event in
            guard let coordinator,
                  event.modifierFlags.intersection([.shift, .control, .option, .command]).isEmpty else { return event }
            switch event.keyCode {
            case 126: return coordinator.up() ? nil : event      // Up
            case 53: return coordinator.escape() ? nil : event   // Esc
            default: return event
            }
        }
        return NSView()
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        context.coordinator.up = up
        context.coordinator.escape = escape
    }
}
#endif
