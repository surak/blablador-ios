# Rust desktop

This is the egui client, including the Rust GUI available on macOS. For the SwiftUI app see
[Apple](../Blablador/CLAUDE.md). Run `cargo test` and `cargo run` here. Check
[Linux dependencies](README.md#building) before diagnosing missing native libraries.

- [app.rs](src/app.rs) owns window state. [chat.rs](src/chat.rs) runs turns on Tokio and returns events to the
  window. The model and tool rounds are bla's [shared engine](../shared/engine/src/turn.rs); [agent.rs](src/agent.rs)
  gives it the app's transport, tools and permission rules. Fix the loop there, never with a copy here. The file
  tools must not leave the workspace, and a permission rule may only get stricter. Keep chat IDs on asynchronous
  updates. Use `model::saved` when persisting chats so disappearing conversations stay out of history.
- Keep suggestions and parsing in [commands.rs](src/commands.rs) consistent with `App::run_command` and
  toolbar actions. `/default`, `/careful` and `/yolo` select `Settings.ask_mode`. Check the
  [shared shell rules](../shared/src/shell.rs) before changing command approval.
- In [api.rs](src/api.rs) preserve HTTP/2 pings and TCP keep-alives. A video request can go quiet for minutes.
  The ignored `media::live_video_probe` makes a real video. Keep [media.rs](src/media.rs) replay and
  [audio.rs](src/audio.rs) interruption behavior aligned with
  [the shared voice rules](../shared/src/voice.rs) and
  [other clients](../.claude/rules/cross-platform.md).
- The GUI starts a separate `bla` for audits, proofs and [Telegram setup](src/telegram.rs).
  [find_bla](src/audit.rs) checks beside the executable first. Ensure integration tests use the intended binary. See
  [process boundaries](../docs/architecture/agent-engine.md).
- [mcp.rs](src/mcp.rs) asks once per server, for the session or always. Changing a server's address or command
  ends its permission. Its results lock memory.
- Use a temporary `BLABLADOR_DATA_DIR` and `BLABLADOR_NO_KEYRING=1` for storage tests. Keep the encrypted
  memory format compatible with [the CLI](../cli/src/plugins/memory.rs).
- Preserve the Windows renderer fallback and first-frame input focus. The
  [desktop workflow](../.github/workflows/desktop.yml) checks app launch on Windows and typed input on x64.
  Check both Windows architectures when changing installer paths.
