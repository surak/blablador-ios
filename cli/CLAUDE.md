# bla

Build and test from `cli/` with `cargo build` and `cargo test`. Use the resulting local binary when validating
changes. An installed `bla` or an app bundle may contain a different revision. Keep `#![forbid(unsafe_code)]`.

## Find the owner

Start with the [command map](../docs/commands.md). Keep [the CLI README](README.md) focused on first
use. Update the relevant [guide](docs/) for options, settings, plugins or long-running tasks. The release
archive ships the guides, so keep local links between them relative.

- [main.rs](src/main.rs) handles arguments, built-in commands and the chat loop. [agent.rs](src/agent.rs) prepares
  each turn for the shared [turn loop](../shared/engine/src/turn.rs), which the desktop app runs too: change the
  loop, tool-call parsing, read/write/edit/glob/grep, compaction or the wire in [the engine](../shared/engine/src/lib.rs)
  and run the desktop tests as well. Preserve tolerant tool-name and argument parsing, including fenced JSON. Keep
  read-only searches eligible for parallel execution.
- Check [plugin.rs](src/plugin.rs), [the registry](src/plugins/mod.rs) and
  [external plugin protocol](PLUGINS.md) before changing tool behavior. Maintain trust boundaries for project
  settings, external processes and credentials. See [data rules](../.claude/rules/data-integrity.md).
- [tui.rs](src/tui.rs) handles keyboard input and rendering. Test queued input, replay with `-c` and `-r`,
  narrow terminals and scrolling. Keep `Screen::suspend` around login so credentials go to the right prompt.
  Providers read the live key on subsequent requests.
- Check [session.rs](src/session.rs) and all [JSON consumers](../docs/architecture/agent-engine.md) for event
  changes. Resolve new workers through `util::own_exe()`. After an in-place upgrade `current_exe()` can point
  to a deleted path.
- [app_chats.rs](src/app_chats.rs) exchanges interactive chat history with the Mac app through `--chats`.
  Preserve the distinction between an imported app chat and a CLI session. Keep automated jobs out of history.
- [Telegram](src/telegram.rs) must refuse to start without an allow list and reject unknown chats before
  calling a model. Keep approvals scoped to the requesting chat. Use a fake API through `BLA_TELEGRAM_API` for
  tests. [Setup](src/telegram_setup.rs) can install a login service and take over a Hermes bot. Keep
  `give-back` reversible and avoid changing a real machine’s services during testing.
- For voice, preserve the [cross-client interruption rules](../.claude/rules/cross-platform.md). Linux also
  needs ALSA headers. For models, roster or built-in product skills follow
  [the shared guide](../shared/CLAUDE.md).

To measure a change to prompts, tools or the agent loop, run [the eval set](evals/bench/README.md) before and after.

Use an isolated `BLA_HOME` for test sessions. It does **not** isolate the system keyring or the apps' shared
memory. Use the existing test doubles for those. See [storage](../docs/architecture/storage.md).
