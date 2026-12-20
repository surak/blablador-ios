import SwiftUI
#if os(macOS)
import Security
#endif

/// Starts the app, or on the Mac the `bla` command when the binary is run with `--cli`.
@main
enum Launcher {
    static func main() {
#if os(macOS)
        let arguments = CommandLine.arguments.dropFirst()
        if arguments.first == "--cli" {
            Task { @MainActor in await BlaCommand.run(Array(arguments.dropFirst())) }
            dispatchMain()
        }
        // Decrypted chats and memories go only to Blablador's own programs (the bla it ships), not to whatever else
        // runs as this user: the app opens its key without asking, so the caller has to be checked here.
        if arguments.first == "--chats" || arguments.first == "--memory", !CommandCaller.isOurs() {
            FileHandle.standardError.write(Data("Blablador \(arguments.first ?? ""): only programs signed by Blablador's developer may use this.\n".utf8))
            exit(77)
        }
        if arguments.first == "--chats" {
            exit(ChatsCommand.run(Array(arguments.dropFirst())))
        }
        if arguments.first == "--memory" {
            let rest = Array(arguments.dropFirst())
            Task { @MainActor in exit(MemoryCommand.run(rest)) }
            dispatchMain()
        }
#endif
        BlabladorApp.main()
    }
}

#if os(macOS)
/// Who started the app with a command.
enum CommandCaller {
    /// Whether the program that started this one is signed by the same Apple developer team as the app. Checked by
    /// its process id, which stays its own while it waits for this one; once it has gone, the parent is launchd.
    static func isOurs() -> Bool {
        let parent = getppid()
        guard parent > 1, let team = team() else { return false }
        var code: SecCode?
        var requirement: SecRequirement?
        guard SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributePid: parent] as CFDictionary, [], &code) == errSecSuccess, let code,
              SecRequirementCreateWithString("anchor apple generic and certificate leaf[subject.OU] = \"\(team)\"" as CFString, [], &requirement) == errSecSuccess,
              let requirement else { return false }
        return SecCodeCheckValidity(code, [], requirement) == errSecSuccess
    }

    /// The app's own developer team; an app signed without one can't tell its programs from others.
    private static func team() -> String? {
        var me: SecCode?
        var staticMe: SecStaticCode?
        var info: CFDictionary?
        guard SecCodeCopySelf([], &me) == errSecSuccess, let me,
              SecCodeCopyStaticCode(me, [], &staticMe) == errSecSuccess, let staticMe,
              SecCodeCopySigningInformation(staticMe, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let team = (info as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String,
              !team.isEmpty, team.allSatisfy({ $0.isLetter || $0.isNumber }) else { return nil }
        return team
    }
}
#endif

struct BlabladorApp: App {
#if os(macOS)
    @NSApplicationDelegateAdaptor private var appDelegate: AppDelegate
#endif

    init() {
        Notifier.shared.install()
    }

    var body: some Scene {
        WindowGroup(id: "chat") {
            ChatWindow()
                .onOpenURL { SiriCommandCenter.shared.open($0) }
                // Links and opened files go to an open window instead of a new one.
                .handlesExternalEvents(preferring: ["*"], allowing: ["*"])
                .modifier(ShareInboxPickup())
        }
        .commands {
            TextSizeCommands()
#if os(macOS)
            AppCommands()
#endif
        }
    }
}

/// Takes items from the share extension whenever the app comes to the front.
private struct ShareInboxPickup: ViewModifier {
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        content
            .onAppear { SiriCommandCenter.shared.takeInbox() }
            .onChange(of: phase) { _, phase in
                if phase == .active {
                    SiriCommandCenter.shared.takeInbox()
                    TaskScheduler.shared.check()
                } else if phase == .background {
                    // Leaving the app: no plain copies stay behind in the temp folder.
                    EncryptedStorage.removeDecryptedCopies()
                }
            }
    }
}

/// View → Bigger Text (⌘+), Smaller Text (⌘−), Actual Size (⌘0).
private struct TextSizeCommands: Commands {
    @AppStorage(TextSize.key) private var step = 0

    var body: some Commands {
        CommandGroup(before: .toolbar) {
            Button("Bigger Text") { step = min(step + 1, TextSize.range.upperBound) }
                .keyboardShortcut("+", modifiers: .command)
                .disabled(step >= TextSize.range.upperBound)
            Button("Smaller Text") { step = max(step - 1, TextSize.range.lowerBound) }
                .keyboardShortcut("-", modifiers: .command)
                .disabled(step <= TextSize.range.lowerBound)
            Button("Actual Size") { step = 0 }
                .keyboardShortcut("0", modifiers: .command)
                .disabled(step == 0)
            Divider()
        }
    }
}

/// One window (or tab) with its own open conversation; the chat history is shared.
private struct ChatWindow: View {
    @StateObject private var store = ChatStore()
    @AppStorage(TextSize.key) private var textSizeStep = 0
    @Environment(\.scenePhase) private var phase

    var body: some View {
        ChatView()
            .environmentObject(store)
            .focusedSceneObject(store)
            // A greeting name the first lookup could not fetch (started offline, the token generator away, a key that
            // was not accepted yet) is tried again whenever the app comes back to the front.
            .onChange(of: phase) { _, phase in
                if phase == .active, store.userName.isEmpty { Task { await store.loadUserName() } }
            }
            // Scheduled tasks run in the first window's chat list (shared by all windows).
            .onAppear { if TaskScheduler.shared.store == nil { TaskScheduler.shared.start(with: store) } }
            // Molecular jobs run for hours: pick up anything still unfinished, and keep its chat up to date.
            .onAppear {
                MolecularStore.shared.chats = store
                if MolecularStore.shared.hasUnfinished { MolecularStore.shared.start() }
            }
#if os(macOS)
            .environment(\.textScale, pow(1.1, CGFloat(textSizeStep)))
            .scaledFont(.body)
#else
            .dynamicTypeSize(TextSize.dynamicType(textSizeStep))
#endif
#if os(macOS)
            .frame(minWidth: 700, minHeight: 600)
#endif
    }
}

#if os(macOS)
private struct AppCommands: Commands {
    @FocusedObject private var store: ChatStore?
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        CommandGroup(after: .appInfo) {
            Button("Check for Updates…") { Task { await AppUpdater.shared.check(force: true) } }
        }
        CommandGroup(after: .help) {
            Link("Send Feedback…", destination: AppUpdater.feedbackURL)
        }
        CommandGroup(replacing: .appSettings) {
            Button("Settings…") { store?.settingsRequested = true }
                .keyboardShortcut(",", modifiers: .command)
                .disabled(store == nil)
        }
        CommandGroup(replacing: .newItem) {
            Button("New Window") {
                // Opened windows join the current one as tabs unless tabbing is briefly off.
                NSWindow.allowsAutomaticWindowTabbing = false
                openWindow(id: "chat")
                DispatchQueue.main.async { NSWindow.allowsAutomaticWindowTabbing = true }
            }
            .keyboardShortcut("n", modifiers: .command)
            Button("New Tab") { openWindow(id: "chat") }
                .keyboardShortcut("t", modifiers: .command)
        }
    }
}
#endif

#if os(macOS)
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var monitor: Any?

    /// ⌘C doesn't reach SwiftUI's selectable Text, although Edit → Copy does.
    /// Send the shortcut down the same responder chain as the menu item.
    func applicationDidFinishLaunching(_ notification: Notification) {
        // New windows join the current window as tabs.
        UserDefaults.standard.set("always", forKey: "AppleWindowTabbingMode")
        NSWindow.allowsAutomaticWindowTabbing = true
        // macOS 26 puts an icon not drawn on its rounded-square template in a grey square. In the Dock, show the
        // face on its own, as the desktop app does.
        if let icon = NSImage(named: "DockIcon") { NSApp.applicationIconImage = icon }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            // ⌘V with an image (or image/PDF files) on the clipboard attaches it instead of pasting text.
            if flags == .command, event.charactersIgnoringModifiers == "v", PasteRequest.clipboardHasAttachment {
                let request = PasteRequest()
                NotificationCenter.default.post(name: .pasteAttachment, object: request)
                if request.handled { return nil }
            }
            guard flags == .command, event.charactersIgnoringModifiers == "c" else { return event }
            return NSApp.sendAction(#selector(NSText.copy(_:)), to: nil, from: nil) ? nil : event
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        EncryptedStorage.removeDecryptedCopies()
    }
}
#endif

