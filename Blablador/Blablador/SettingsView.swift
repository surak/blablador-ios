import SwiftUI

struct SettingsView: View {
    @State private var responseTimeout = BlabladorAPI.responseTimeoutMinutes
    @EnvironmentObject private var store: ChatStore
    @Environment(\.dismiss) private var dismiss
    /// Opened by itself because there was no key: a key that arrives by the hand-off closes it again.
    var openedForMissingKey = false
    @StateObject private var keyRequester = KeyRequester()
    @State private var apiKey = ""
    @State private var endpoint = BlabladorAPI.endpoint
    @State private var confirmDelete = false
    @State private var confirmForgetEverything = false
    /// So a tap anywhere in the instructions box starts typing there, not only on the line of the text.
    @FocusState private var writingInstructions: Bool
#if os(macOS)
    @State private var blaInstalled = BlaCommand.installed?.path
    @State private var blaMessage: String?
#endif
    @AppStorage("ocrEngine") private var ocrEngine: OCREngine = .onDevice
    /// GoalTools.maxRounds, as @AppStorage so the picker follows the saved value.
    @AppStorage("goalRounds") private var goalRounds = 1000
    @AppStorage(ComposerReturn.commandSendsKey) private var commandEnterSends = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack {
                        TextField("Endpoint", text: $endpoint)
                            .autocorrectionDisabled()
#if os(iOS)
                            .textInputAutocapitalization(.never)
                            .keyboardType(.URL)
#endif
                        if endpoint != BlabladorAPI.defaultEndpoint {
                            Button("Blablador") {
                                endpoint = BlabladorAPI.defaultEndpoint
                                save()
                            }
                            .help("Use Blablador again")
                        }
                    }
                    SecureField("API key", text: $apiKey)
                        .textContentType(.password)
                        .autocorrectionDisabled()
#if os(iOS)
                        .textInputAutocapitalization(.never)
#endif
                    if endpoint.trimmingCharacters(in: .whitespacesAndNewlines) == BlabladorAPI.defaultEndpoint {
                        KeyRequestView(requester: keyRequester) {
#if os(iOS)
                            let returnURL: String? = KeyHandoff.returnURL
#else
                            let returnURL: String? = nil
#endif
                            keyRequester.start(name: BlabladorAPI.keyName, returnURL: returnURL) { token in
                                // Saved exactly as a pasted key is.
                                apiKey = token
                                save()
                                if !KeyHandoff.settingsStaysOpen(openedForMissingKey: openedForMissingKey) { dismiss() }
                            }
                        }
                    } else {
                        Link("Get a Blablador API key", destination: BlabladorAPI.newKeyURL())
                    }
                } header: {
                    Text("Blablador API")
                } footer: {
                    VStack(alignment: .leading, spacing: 4) {
                        if let error = store.modelsError {
                            Text(error).foregroundStyle(.red).textSelection(.enabled)
                        } else if !store.models.isEmpty {
                            Text("Connected – \(store.chatModels.count) chat models available.")
                        }
                        Text("The endpoint is Blablador unless you change it. Get a Blablador API key opens your browser: sign in with your institution (JSC Login), approve the request showing the same code, and the key is saved here by itself. You can also paste a key.")
                    }
                }

                Section {
                    Picker("Default model", selection: Binding(
                        get: { store.selectedModel },
                        set: { store.selectedModel = $0 }
                    )) {
                        if !store.chatModels.contains(where: { $0.id == store.selectedModel }) {
                            Text(store.selectedModelName).tag(store.selectedModel)
                        }
                        ForEach(store.chatModels) { model in
                            Text(model.displayName).tag(model.id)
                        }
                    }
                    if let effort = store.effort(for: store.selectedModel) {
                        Picker("Thinking effort", selection: Binding(
                            get: { effort },
                            set: { store.setEffort($0, for: store.selectedModel) }
                        )) {
                            ForEach(ReasoningEffort.levels(for: store.selectedModel)) { level in
                                Text(level.name).tag(level)
                            }
                        }
                    }
                    Button("Reset to \(BlabladorAPI.defaultModel)") {
                        store.selectedModel = BlabladorAPI.defaultModel
                    }
                    Picker("Wait for a reply", selection: $responseTimeout) {
                        ForEach(BlabladorAPI.responseTimeoutChoices, id: \.self) { minutes in
                            Text(BlabladorAPI.timeoutLabel(minutes)).tag(minutes)
                        }
                    }
                    .onChange(of: responseTimeout) { _, minutes in BlabladorAPI.responseTimeoutMinutes = minutes }
                } header: {
                    Text("Model")
                } footer: {
                    Text("Thinking effort: how long the model thinks before answering, for models that let you choose (also in the model menu). Wait for a reply: how long to wait for a model that is slow to start or pauses while thinking, before giving up.")
                }

                Section {
                    Picker("Image model", selection: Binding(
                        get: { store.imageModel },
                        set: { store.imageModel = $0 }
                    )) {
                        ForEach(BlabladorAPI.imageModels, id: \.id) { model in
                            Text(model.name).tag(model.id)
                        }
                    }
                    Toggle("Let the assistant create images", isOn: Binding(
                        get: { store.imageToolsEnabled },
                        set: { store.imageToolsEnabled = $0 }
                    ))
                } header: {
                    Text("Images")
                } footer: {
                    Text("Used for new images. Editing photos always uses Qwen-Image 2.1, the model that supports editing.")
                }

                Section {
                    Picker("Text recognition", selection: $ocrEngine) {
                        ForEach(OCREngine.allCases) { Text($0.title).tag($0) }
                    }
                } header: {
                    Text("Documents")
                } footer: {
                    Text("Reads scanned PDF pages and text from photos. On device is private and works offline; Blablador's LightOnOCR keeps tables and layout better. If Blablador fails, the app reads on device.")
                }

                Section {
                    NavigationLink("Knowledge bases") { KnowledgeListView() }
                } footer: {
                    Text("PDF and text collections that chats can answer from.")
                }

                Section {
                    NavigationLink("Memory") {
                        MemoryView { id in
                            guard let chat = store.conversations.first(where: { $0.id == id }) else { return }
                            store.select(chat)
                            dismiss()
                        }
                    }
                    NavigationLink("Skills") { SkillsView() }
                    NavigationLink("Connected tools (MCP)") { MCPServersView() }
                    NavigationLink("Scheduled tasks") { TasksView() }
                    NavigationLink("Permissions") { PermissionsView() }
                } footer: {
                    Text("Facts about you the assistant remembers across chats, instructions for tasks you repeat, prompts that run at set times, and what the assistant may do without asking.")
                }

                VoiceSettingsSection()

                Section {
                    Toggle("Web search", isOn: Binding(
                        get: { store.webSearchEnabled },
                        set: { store.webSearchEnabled = $0 }
                    ))
                    Toggle("Calendar, reminders, contacts and location", isOn: Binding(
                        get: { DeviceTools.enabled },
                        set: { DeviceTools.enabled = $0; store.objectWillChange.send() }
                    ))
#if os(macOS)
                    Toggle("Timers, alarms, Shortcuts and AppleScript", isOn: Binding(
                        get: { SystemActions.enabled },
                        set: { SystemActions.enabled = $0; store.objectWillChange.send() }
                    ))
#else
                    Toggle("Timers and alarms", isOn: Binding(
                        get: { SystemActions.enabled },
                        set: { SystemActions.enabled = $0; store.objectWillChange.send() }
                    ))
#endif
                } footer: {
                    Text("Lets the model search the web via search.blablador.fz-juelich.de when it needs current information.")
                }

                Section {
                    Toggle("Run Python code", isOn: Binding(
                        get: { store.pythonEnabled },
                        set: { store.pythonEnabled = $0 }
                    ))
                } footer: {
                    Text("Lets the model run Python on this device for calculations, data analysis and plots, with numpy, pandas and matplotlib. The code runs in a sandbox without access to your files; the first run downloads about 20 MB.")
                }

#if os(macOS)
                Section {
                    Toggle("Send with ⌘↩ (↩ makes a new line)", isOn: $commandEnterSends)
                } footer: {
                    Text("Off: Return sends, and Shift-Return or ⌘-Return makes a new line. On: the other way round.")
                }
#endif
                Section {
                    Toggle("Check results before finishing", isOn: Binding(
                        get: { SelfCheck.enabled },
                        set: { SelfCheck.enabled = $0; store.objectWillChange.send() }
                    ))
                    Picker("Goal rounds", selection: $goalRounds) {
                        // A saved number outside the list still shows, rather than snapping to another.
                        if !GoalTools.roundChoices.contains(goalRounds) {
                            Text("\(goalRounds) tool rounds").tag(goalRounds)
                        }
                        ForEach(GoalTools.roundChoices, id: \.self) { rounds in
                            Text("\(rounds) tool rounds").tag(rounds)
                        }
                    }
                } footer: {
                    Text("After a task with a plan, a goal or several tools, Blablador looks over its answer once more and fixes what's wrong before showing it. Type /goal and what you want to have it keep working until it's done. Goal rounds: how many steps one reply on a goal may take before it has to answer with what it has.")
                }
                Section {
                    // The placeholder went inside the field, where grey text reads as something already typed, and
                    // only its first line took a tap. The hint sits above and the field is tall enough to hit.
                    Text("e.g. Answer concisely.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                        .onTapGesture { writingInstructions = true }
                    TextField("", text: Binding(
                        get: { store.systemPrompt },
                        set: { store.systemPrompt = $0 }
                    ), axis: .vertical)
                    .lineLimit(3...8)
                    .labelsHidden()
                    .focused($writingInstructions)
                    // The whole box takes the cursor, not just the line the text is on.
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .topLeading)
                } header: {
                    Text("Custom instructions")
                } footer: {
                    Text("Sent as a system prompt with every chat.")
                }

                Section {
                    Button("Delete all chats", role: .destructive) { confirmDelete = true }
                    Button("Forget everything", role: .destructive) { confirmForgetEverything = true }
                } header: {
                    Text("Chats and memory")
                } footer: {
                    Text("Delete all chats removes every chat and what went with them — photos, documents, audio, videos — and forgets the history: earlier chats can't be searched any more. Memory is kept. Forget everything does that and also deletes every memory in Settings → Memory, so the assistant starts over knowing nothing about you. Knowledge bases, skills, scheduled tasks, MCP servers and custom instructions are kept. Neither can be undone.")
                }

                TelegramSection()

#if os(macOS)
                Section {
                    Button(blaInstalled == nil ? "Install the bla command" : "Reinstall the bla command") {
                        do {
                            blaInstalled = try BlaCommand.install().path
                            blaMessage = "Installed at \(blaInstalled ?? ""). Try: bla \"hello\""
                        } catch {
                            blaMessage = error.localizedDescription
                        }
                    }
                    if let blaMessage { Text(blaMessage).textSelection(.enabled) }
                } header: {
                    Text("Command line")
                } footer: {
                    Text("bla is a coding agent for the Terminal: bla \"fix the failing test\", or pipe text in (git diff | bla \"write a commit message\"). It reads and edits files and runs commands, asking first. bla alone starts a chat; bla --help shows the options. Installing gives it a copy of this app's key; install again after changing the key.")
                }
#endif

                Section("About") {
                    LabeledContent("Version", value: AppUpdater.currentVersion)
                    // The answer to "Check for updates": a newer version has a banner of its own, but being current
                    // must be said here, since that is what was asked.
                    if let status = AppUpdater.shared.status {
                        Text(status).font(.callout).foregroundStyle(.secondary)
                    }
                    if let release = WhatsNew.releases.first {
                        NavigationLink("What's new in \(release.version)") {
                            WhatsNewView(version: release.version, items: release.items.map { item in
                                var item = item
                                item.tryIt = nil
                                return item
                            }, onTry: { _ in }, onClose: { dismiss() })
                        }
                    }
                    Button("Check for updates") { Task { await AppUpdater.shared.check(force: true) } }
                    Link("Send feedback", destination: AppUpdater.feedbackURL)
                }
            }
            .formStyle(.grouped)
            .navigationTitle("Settings")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        save()
                        dismiss()
                    }
                }
            }
            .confirmationDialog("Delete all chats?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete all", role: .destructive) { store.deleteAll() }
            } message: {
                Text("Every chat is deleted and the history is forgotten. This can't be undone.")
            }
            .confirmationDialog("Forget everything?", isPresented: $confirmForgetEverything, titleVisibility: .visible) {
                Button("Forget everything", role: .destructive) { store.forgetEverything() }
            } message: {
                Text("Every chat is deleted and every memory is forgotten — what Blablador learned about you, the memories you added and what it remembers of your chats. This can't be undone.")
            }
        }
        .onAppear { apiKey = store.apiKey }
        .onSubmit(save)
#if os(macOS)
        .frame(minWidth: 460, minHeight: 480)
#endif
    }

    private func save() {
        let trimmed = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        let newEndpoint = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
        let endpointChanged = newEndpoint != BlabladorAPI.endpoint
        if endpointChanged { BlabladorAPI.endpoint = newEndpoint.isEmpty ? BlabladorAPI.defaultEndpoint : newEndpoint }
        if trimmed != store.apiKey { store.apiKey = trimmed }
        else if endpointChanged { Task { await store.loadModels() } }
    }
}
