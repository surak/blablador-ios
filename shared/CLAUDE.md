# Shared definitions and product assets

[blablador-models](src/lib.rs) is a path dependency of [bla](../cli/Cargo.toml),
[desktop](../desktop/Cargo.toml) and [Xbox](../xbox/Cargo.toml). Check which exports each caller uses. Run
`cargo test` here and the affected clients' tests. `make test-all` omits this crate's own tests.

- Keep model aliases, `kind`, `is_chat_capable`, image choices and helper selection aligned with Swift and
  Kotlin. Specialized job models must stay out of the chat picker. Check [audit::ROSTER](src/audit.rs) when
  the served catalog changes. Keep family identities consistent across routes. See
  [model and command rules](../.claude/rules/cross-platform.md).
- [engine/](engine/src/lib.rs) is `blablador-engine`, bla's agent engine shared with desktop: the turn loop, core
  file tools, compaction and the OpenAI-compatible wire. Keep it free of terminal and window code; hosts plug in
  through `Events`, `Harness` and `Transport`. Run `cargo test` in `engine/`, `cli/` and `desktop/` after a change.
- [vault/](vault/src/lib.rs) is `blablador-vault`, the AES-GCM seal and the key it is made under: what the desktop app saves, what `bla` saves, and the memory they both read. One implementation, so a file sealed by one is opened by the other. Run `cargo test` in `vault/`, `cli/` and `desktop/` after a change.
- [voice.rs](src/voice.rs) holds the spoken-conversation rules of bla and desktop; their tests live here. See the
  [voice rules](../.claude/rules/cross-platform.md#voice-and-timing).
- [handoff.rs](src/handoff.rs) defines token request and response data. CLI and desktop use different HTTP
  clients. [shell.rs](src/shell.rs) is consumed by both permission paths. [molecular.rs](src/molecular.rs)
  supplies desktop job types and checks.
- [skills/](skills) contains **user-facing** skills. Preserve `skills-assets/skills` as a link to `../skills`
  for Android. Register each built-in in [CLI BUILT_IN](../cli/src/plugins/skills.rs) and mirror the Markdown
  in [Swift BuiltInSkills](../Blablador/Blablador/Skills.swift). Run
  [BuiltInSkillsTests](../Tests/BlabladorTests/BuiltInSkillsTests.swift). Never reseed a user's deleted or
  edited skill. Repository workflows live in [the contributor directory](../.claude/skills).
- For Clef presets, run `node scripts/generate-decision-examples.js ../decision-model-frontend/static/app.js`
  from the repository root with the sibling frontend available. Review both generated outputs together,
  [Swift](../Blablador/Blablador/DecisionExamples.swift) and
  [Android](../android/app/src/main/assets/decision-examples.json). Do not hand-edit them.
- [web/](web) holds the page and libraries both apps use for previews and Python. The six `*.min.*` files and
  `LICENSES.txt` come from [web-assets.py](../scripts/web-assets.py), which pins each npm package's SHA-512; CI runs
  it with `--verify`. Never edit them by hand: change the version and hash there and run it. A preview must reach
  no network. [python-head.html](web/python-head.html) pins Pyodide's version, its file hashes and the Office
  wheels, and allows scripts only from Pyodide's folder: no `'strict-dynamic'`.
