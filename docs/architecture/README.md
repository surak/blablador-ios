# Blablador architecture

Blablador is a set of clients for the
[Helmholtz Blablador service](https://helmholtz-blablador.fz-juelich.de). The clients build requests, run
local tools and manage their own UI and state. The configured service runs model inference. This repository
contains the clients, their shared assets, the [distribution site](../index.html) and release automation.

## Which program handles a message?

Follow **solid arrows** for an ordinary text question. **Dashed arrows** show optional subprocess calls,
including the memory and chat bridges to the native Mac app, which only the `bla` built into it may use. The two Mac interfaces have different
state, renderers and chat loops. Both can launch `bla` for selected operations.

```mermaid
flowchart LR
    ios["iPhone / iPad"] --> swift["SwiftUI<br/>ChatStore"]
    mac["Native Mac"] --> swift
    swift --> api["Configured<br/>chat API"]
    mac -. "proof, audit,<br/>Telegram setup" .-> bla["bla<br/>Rust agent"]
    terminal["Terminal"] --> bla
    desk["Rust desktop"] -. "proof, audit,<br/>Telegram setup" .-> bla
    bla -. "Mac storage, built-in bla only" .-> mem["Blablador<br/>--memory or --chats"]
    desk --> rust["egui<br/>chat::run"]
    rust --> engine["shared agent engine<br/>turn::run"]
    bla --> engine
    engine --> api
    android["Android"] --> compose["Compose<br/>ChatViewModel"]
    compose --> api
    xbox["Xbox"] --> tv["UWP and egui<br/>Chat::send"]
    tv --> fixed["Blablador API<br/>fixed endpoint"]
```

The configured endpoint defaults to `https://api.blablador.fz-juelich.de/v1`. Xbox uses that URL directly.
The other clients let users select an endpoint. A compatible endpoint may only support a subset of the tools
and specialized models. See [what leaves the device](storage.md#what-leaves-the-device).

Plain `http` would put the API key on the wire in the clear, so it is accepted only for this computer: the
host has to parse out as exactly `localhost`, `127.0.0.1` or `[::1]`, and anything that is neither `http` nor
`https` is refused outright. The two Rust clients differ in what happens next. [bla](../../cli/src/plugins/openai.rs)
fails the request and names the `allowInsecureHttp` setting that waives the check. The
[desktop app](../../desktop/src/api.rs) has no such waiver: `Api::endpoint_error` is stored on the client so
nothing is sent anywhere while it is set, and saving settings puts the endpoint back to Blablador with a
notice saying why.

## Start with the process you ran

| Process | Entry and state | Request and response |
| --- | --- | --- |
| Native Mac, iPhone, iPad | [Launcher and ChatWindow](../../Blablador/Blablador/BlabladorApp.swift), [ChatStore](../../Blablador/Blablador/ChatStore.swift) | `respond` builds context, `runTurn` consumes [BlabladorAPI.streamChat](../../Blablador/Blablador/BlabladorAPI.swift). [MessageView](../../Blablador/Blablador/MessageView.swift) draws the reply. |
| Android | [MainActivity](../../android/app/src/main/java/de/fz_juelich/blablador/MainActivity.kt), [ChatViewModel](../../android/app/src/main/java/de/fz_juelich/blablador/ChatViewModel.kt) | Kotlin `runTurn` collects [BlabladorApi.streamChat](../../android/app/src/main/java/de/fz_juelich/blablador/data/BlabladorApi.kt) events. [ChatScreen](../../android/app/src/main/java/de/fz_juelich/blablador/ui/ChatScreen.kt) renders state. |
| Windows, Linux, Raspberry Pi, Rust GUI on Mac | [eframe host](../../desktop/src/main.rs), [App](../../desktop/src/app.rs) | [chat::run](../../desktop/src/chat.rs) runs the shared [turn::run](../../shared/engine/src/turn.rs) on a blocking Tokio thread. [agent.rs](../../desktop/src/agent.rs) supplies the tools, permission questions and the [Api](../../desktop/src/api.rs) transport. Events carry replies and approval requests back to egui. |
| `bla` in Terminal, scripts and child processes | [main.rs](../../cli/src/main.rs), [Session](../../cli/src/session.rs), [TUI](../../cli/src/tui.rs) | [Agent::turn](../../cli/src/agent.rs) runs the shared [turn::run](../../shared/engine/src/turn.rs) with a [plugin host](../../cli/src/plugin.rs) and the shared [OpenAI-compatible provider](../../shared/engine/src/openai.rs) over bla's own [transport](../../cli/src/plugins/openai.rs). |
| Xbox | [CoreWindow and Direct3D 11](../../xbox/src/main.rs), [Chat](../../xbox/src/chat.rs) | One in-memory conversation. A worker thread posts history via `ureq` and returns a complete answer through a channel. |

## What is actually shared?

This diagram shows **build dependencies**. An arrow points from a consumer to the source it uses. It is
separate from the network and subprocess paths above.

```mermaid
flowchart LR
    android["Android assets"] -->|"symlink"| skills["shared/skills"]
    swift["Swift BuiltInSkills"] -. "test checks copy" .-> skills
    cli["cli/"] -->|"include_str!"| skills
    cli --> models["shared/src<br/>blablador-models"]
    desktop["desktop/"] --> models
    cli --> engine["shared/engine<br/>blablador-engine"]
    desktop --> engine
    engine --> models
    cli --> vault["shared/vault<br/>blablador-vault"]
    desktop --> vault
    xbox["xbox/"] -->|"two constants"| models
    android -->|"assets"| web["shared/web<br/>preview page and libraries"]
    swift2["Apple app resources"] --> web
    assets["scripts/web-assets.py"] -->|"writes, CI verifies"| web
```

- [CLI](../../cli/Cargo.toml), [desktop](../../desktop/Cargo.toml) and [Xbox](../../xbox/Cargo.toml) depend on
  the local [Rust library](../../shared/src/lib.rs). The library also contains
  [key handoff](../../shared/src/handoff.rs), [shell classification](../../shared/src/shell.rs),
  [when outside content makes a chat ask](../../shared/src/outside.rs),
  [which addresses a page fetch may reach](../../shared/src/public_net.rs),
  [audit rules](../../shared/src/audit.rs), [molecular job definitions](../../shared/src/molecular.rs) and
  [text decoding and encoding](../../shared/src/text.rs) (UTF-8 and UTF-16, for files and command output), and
  [the voice rules](../../shared/src/voice.rs) both Rust clients use in a spoken conversation: echo, barge-in,
  stop, language and the model's `end_voice` tool.
  Each client uses a subset.
- bla and the desktop app share one agent engine, [blablador-engine](../../shared/engine/src/lib.rs): the
  [turn loop](../../shared/engine/src/turn.rs), the message types and `Provider` seam, forgiving tool-call parsing,
  read, write, edit, glob and grep, context windows, [compaction](../../shared/engine/src/compaction.rs) and the
  [OpenAI-compatible wire](../../shared/engine/src/openai.rs) with its retries. It knows no terminal or window: what
  the user sees goes through its `Events` trait, and each host supplies its tools, permission rules and HTTP
  `Transport` through `Harness`. bla keeps its plugins, approvals, jobs and `bash`; the desktop app keeps its own
  tools, approval dialogs and per-chat state. Xbox does not use it.
- Swift and Kotlin implement model selection and tool handling independently. Changing a Rust alias cannot
  update either client. See [shared definitions](../../shared/CLAUDE.md) for paired changes. The address rule in
  `outside.rs` has Swift and Kotlin copies, `KnownAddresses` in
  [WebSearch.swift](../../Blablador/Blablador/WebSearch.swift) and
  [KnownAddresses.kt](../../android/app/src/main/java/de/fz_juelich/blablador/data/KnownAddresses.kt), with the
  same test cases.
- Android packages [skill assets](../../android/app/build.gradle.kts), the CLI
  [embeds Markdown](../../cli/src/plugins/skills.rs) and
  [a Swift test](../../Tests/BlabladorTests/BuiltInSkillsTests.swift) checks the native copy. These are
  product skills. [Contributor workflows](../../.claude/skills) are separate.
- The previews and Python in both apps load their page and libraries from [shared/web](../../shared/web):
  Android [as assets](../../android/app/build.gradle.kts), Apple as bundle resources. The libraries come from npm
  through [web-assets.py](../../scripts/web-assets.py); see [Previews](integrations.md#previews).
- Mac packaging adds executables to the app bundle. That does not change the Swift chat loop. See
  [how the GUI finds bla](agent-engine.md#which-bla-runs).

## Trace a change

| Question | Follow |
| --- | --- |
| Why does a slash command only work in Terminal? | [Command map](../commands.md) and [dispatch paths](agent-engine.md) |
| What happens to a queued message, edit, goal or side question? | [Conversation lifecycle](conversations.md) |
| Who holds the key, history, memories and indexes? | [Storage and external data](storage.md) |
| Where do documents, media, jobs and device actions run? | [Service and device integrations](integrations.md) |
| Which builds verify the change? | [Contributing](../../CONTRIBUTING.md) and [release packaging](../development/releases.md) |

Keep the diagrams tied to the code. When adding a client, changing who starts a process, or moving an
implementation into a shared crate, update the relevant arrows, source links and affected tests together.
