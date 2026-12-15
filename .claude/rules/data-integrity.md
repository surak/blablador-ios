---
paths:
  - "Blablador/Blablador/{Key*,Chat*,Agent*,Memory,Recall,Permissions,MCP,WebSearch,ShareInbox,TelegramSetup}.swift"
  - "Tests/BlabladorTests/**/*.swift"
  - "android/app/src/**/{ChatViewModel,Storage,Memory,Recall,Permissions,WebPage,Mcp,Key*,TelegramScreen}.kt"
  - "desktop/src/{storage,model,chat,app,handoff,tools,telegram,mcp}.rs"
  - "cli/src/{secret,config,session,handoff,telegram*,app_chats}.rs"
  - "cli/src/plugins/**/*.rs"
  - "shared/src/{handoff,shell}.rs"
  - "xbox/src/chat.rs"
---

# Data integrity and permission checks

Use the [storage map](../../docs/architecture/storage.md) to identify the actual data owner before testing.

- Keep credentials out of source, logs and fixtures. Use temporary stores, fake servers and test identities.
  In Swift tests isolate **both** `KeychainHelper.service` and `EncryptedStorage.keychainService`. A fake API
  key written to the real service can replace a user's key.
- Preserve update-in-place, then add, then remove the obsolete entry **after success**. A failed write must
  leave the previous API or storage key usable. Decide whether to use the test keychain from process identity,
  never from a transient Keychain error.
- Keep the last known user name on lookup failure. Clear it on key or endpoint changes. Restrict
  Blablador-specific lookups and key handoff to that service. An app return URL brings the app forward and
  must not carry a key.
- Check deletion across message versions, attachments, search indexes and memories. Disappearing chats must
  stay out of history, indexing, title generation and memory learning. Reopen the store when testing
  persistence.
- Keep outside content separate from user instructions. Preserve the memory lock after documents, knowledge
  excerpts, workspace content or external tool results. Check redirects as well as the original address when
  fetching public pages.
- Respect per-chat permissions, denials, cancellation and scoped grants. Resolve symlinks before deciding
  whether a path leaves a workspace. Test external reads and writes independently.
- Keep CLI project trust checks ahead of loading executable configuration. Do not pass the model credential
  into user shell commands, hooks or external plugins. Account for the explicit app-to-`bla` credential
  handoff when reviewing subprocess changes.
- In Telegram setup pass a new BotFather token only through `BLA_TELEGRAM_NEW_TOKEN`. Keep it out of
  command arguments and logs. Use fixtures to test pairing, allow lists and reversible Hermes handoff.
