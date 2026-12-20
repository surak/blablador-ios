---
paths:
  - "Blablador/**/*.swift"
  - "Tests/BlabladorTests/**/*.swift"
  - "android/app/src/**/*.kt"
  - "cli/src/**/*.rs"
  - "desktop/src/**/*.rs"
  - "shared/**"
  - "xbox/src/**/*.rs"
---

# Changes with more than one implementation

Start at the [client map](../../docs/architecture/README.md). Keep Apple and Android features in sync. Compare
the Rust clients where they support the feature. A shared product name does not imply the same implementation.

## Model or service changes

- Update [Rust definitions](../../shared/src/lib.rs) alongside Swift `RemoteModel.isChatCapable` and
  `BlabladorAPI`, and Kotlin `BlabladorApi` and `RemoteModel`. Check the default, helper model, non-chat
  exclusions, alias routing and any explicit fallbacks. Xbox consumes `DEFAULT_MODEL` directly.
- When the served models change, review `audit::ROSTER` in [audit.rs](../../shared/src/audit.rs).
  `bla audit --roster` compares with the service when access is available. Two aliases for one family must
  never confirm each other. Keep unavailable services and local fixture tests distinct.
- For effort changes, compare accepted levels, fallback order and saved preferences. The
  [command example](../../docs/architecture/agent-engine.md#where-a-command-goes) shows why testing a CLI
  command alone leaves the GUI untested.

## Composer and message changes

- Update the [command map](../../docs/commands.md) when a spelling, platform gate, action or UI
  equivalent changes. Compare the actual result and permission scope, even for identical names.
- Keep panel actions, slash suggestions and dispatch consistent within each client. Match whole names. Test a
  valid argument, a partial name, unknown input such as `/etc/hosts` and cancellation.
- Enter sends. Modified Enter inserts a line break where the keyboard exposes it. On the Mac and the Rust desktop a
  setting ("Send with ⌘↩", `ComposerReturn.commandSends`; desktop `command_enter_sends`) swaps them: Cmd/Ctrl+Enter
  sends and Enter makes the line. Preserve Shift or Cmd/Ctrl
  handling in GUI clients and Shift/Alt handling in `cli/src/tui.rs`. Grow to six rows before scrolling,
  including wrapped lines. Check focus, paste and editing a queued message.
- Check tables in Swift `MarkdownText.columnWidths`, Kotlin `ui/Markdown.kt` and Rust
  `desktop/src/markdown.rs`. Measure the longest word in its rendered font, including bold headers and inline
  code. Keep horizontal scrolling when minimum widths exceed the window. `TableWidthTests` and
  `MarkdownTableTest` cover regressions.
- Keep the four sets of ten greetings consistent in Swift `ChatView.swift`, Android `ui/ChatScreen.kt` and
  desktop `src/ideas.rs`. Check a known name and a failed lookup.

## Updates and Telegram

- Use `<version> — <four or five cheerful words about what's new>` for release titles. Verify the tagline
  against Swift `AppUpdater.tagline`, Android `Updates.tagline` and [desktop update.rs](../../desktop/src/update.rs).
  Preserve version comparison against the tag even if the display title changes.
- Mac and desktop start `bla telegram … --json`. Keep the `pair` event compatible with the QR views.
  iOS and Android explain computer setup and open the bot instead of running the service.

## Voice and timing

- Compare `VoiceConversation.said`, Android `Talk.interrupts` and desktop `audio::is_barge_in`. A stop word
  or at least three new words making up most of the turn can interrupt playback. Preserve the stem comparison
  and echo window. Test an echoed sentence with a few transcription errors as well as a real interruption.
- bla and desktop share [shared/src/voice.rs](../../shared/src/voice.rs): change echo, barge-in, stop, language
  or `end_voice` rules there, never in one client. Echo is told from the user by word order, not vocabulary, since
  a follow-up reuses the answer's words. A turn that runs on from the echo keeps what follows (`after_echo`). The
  model ends a conversation through `end_voice`, never a phrase list. Swift and Kotlin don't use these rules yet: they
  keep their vocabulary-based echo checks and have no `after_echo` or `end_voice`, so compare them by hand.
- During playback and while a request runs, bla accepts only a short stop request (`is_stop`). Test language
  switching separately: a short turn never settles the conversation's language, and the voice follows the answer's.
- Check first-word latency and generation throughput separately. Compare Swift `Planning.swift`, Android
  `data/Latency.kt`, desktop `timing.rs` and CLI `speed.rs`. Preserve first-request queue time and per-model
  baselines. Look for corresponding latency tests and the CLI JSON `speed` event.
