# Apple clients

Applies to this Xcode project and [Swift tests](../Tests/BlabladorTests). Start at
[BlabladorApp.swift](Blablador/BlabladorApp.swift). Compose declarative views and put state and work in
observable stores. Use PascalCase for types and camelCase for functions and variables. Use `@StateObject` for
an owned store and derive control state with modifiers like `.disabled(!store.canGoBack)`.

## Build and test

- From the root run `make build-sim` before source changes. Check for compile errors and use `make sim` for
  shared UI changes. Use `make build` and `make run` for macOS. See
  [tooling and test limits](../CONTRIBUTING.md).
- Add new Swift files to the appropriate targets in [project.pbxproj](Blablador.xcodeproj/project.pbxproj).
  Check the diff if regenerating with XcodeGen. The checked-in project includes a share extension and a
  Mac-only Rust build phase that [project.yml](project.yml) does not describe.
- `swift test` builds `BlabladorCore`. Keep types needed by tests outside `BlabladorApp.swift`. Use an
  isolated Keychain service for **both** API and storage keys. See
  [data rules](../.claude/rules/data-integrity.md).
- Keep platform APIs behind the appropriate OS and availability guards. Check both the app and share extension
  when changing [ShareInbox.swift](Blablador/ShareInbox.swift), App Groups, entitlements or usage
  descriptions.
- The Mac app and its extension run with the hardened runtime. A new device, Apple Events or personal-data
  feature on the Mac needs its entitlement in
  [Blablador-macOS.entitlements](Blablador/Blablador-macOS.entitlements) as well as its usage description, or
  macOS denies it without asking. Bundled code must be signed by the app's team.

## Where changes belong

Compare [the Apple composer, Swift CLI fallback and Rust terminal](../docs/commands.md) before changing commands.

- [ChatStore.swift](Blablador/ChatStore.swift) owns turns per chat. Route background updates by conversation
  and reply IDs. `isStreaming` describes the open chat, `isBusy` covers all of them. Preserve
  [replay, queue and disappearing-chat behavior](../docs/architecture/conversations.md).
- [Goals.swift](Blablador/Goals.swift) maps composer commands to panel actions. Keep the + panel, suggestions
  and dispatch aligned. [ChatView.swift](Blablador/ChatView.swift) owns composer focus. Request it at window
  creation, again after layout and when the window becomes key. Keep the local key monitor for Up and Esc,
  since the text view can consume arrows first.
- Allow image or Finder image/PDF paste even when the clipboard has a text fallback. The app-wide monitor and
  `PasteRequest` must handle non-key windows too. Run `PasteImageTests`, `ComposerReturnTests` and
  `SlashCommandTests` for these changes.
- For changes to file access or approval, follow
  [the native agent path](../docs/architecture/agent-engine.md). Check `WorkspaceTests`, `AgentChangesTests`
  and `LocalMCPTests`. For `bla` consumers also inspect the [CLI guide](../cli/CLAUDE.md).
- For [Telegram](Blablador/TelegramSetup.swift) and release banners, check the
  [cross-platform rules](../.claude/rules/cross-platform.md#updates-and-telegram).
- [DecisionExamples.swift](Blablador/DecisionExamples.swift) is generated together with Android's examples.
  See the [shared guide](../shared/CLAUDE.md). For media, device actions and generated documents see the
  [integration notes](../docs/architecture/integrations.md).
