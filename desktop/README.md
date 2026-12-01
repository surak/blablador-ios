# Blablador for Windows, Linux and Raspberry Pi

A native desktop client written in Rust (egui), sharing the version number and release with the iOS/Mac and Android apps.

Features: streaming chat with model and thinking-effort choice, encrypted chat history (AES-GCM, key in the
system keyring or a private file when there is none), web search and page reading, long-term memory, search of
earlier chats, shell commands in a chosen folder after approval, attached PDFs and text files, and knowledge bases
(embeddings and rerank on Blablador), and 3D room: photos mapped into a floor plan and a point cloud by `alias-visual-geometry` (`src/mapper.rs`). Security audit (side panel): asks for a folder, then runs `bla audit <folder> --json` — several models hunt for vulnerabilities and two other model families must confirm each finding — showing each step live, with Stop and Resume; the report lands in the history as its own chat (`src/audit.rs`). It needs `bla`, which every desktop archive and the Windows installer put next to the app (it is also found in the Mac app or on the PATH).

Proteins (`src/proteins.rs`): the five molecular models — ESMFold2, BioEmu2, RFdiffusion3, BindCraft and
Proteina-Complexa. They are job APIs, not chat models: a submitted job is kept here (encrypted, like everything
else) because the service has no job list of its own, is polled while the app is open, and its result archive is
downloaded as soon as it finishes, since results are deleted upstream after 48 hours. There is no progress
percentage and no ETA — the service publishes neither. Every downloaded structure is measured before it is
shown: a job can finish, report success and hand back a backbone that no chemistry allows. The protocol, the
five forms and that check live in the shared crate (`../shared`, `blablador-models`), which also says which
models can chat, so `bla` and the app always agree.

    cargo run --release     # build and start
    cargo test

Linux needs `libxkbcommon`, GTK 3 (file dialogs) and D-Bus (Secret Service). `BLABLADOR_API_KEY` overrides the
saved key; `BLABLADOR_DATA_DIR` moves the data folder; `BLABLADOR_NO_KEYRING=1` keeps secrets in files.

Releases: `.github/workflows/desktop.yml` builds `Blablador-<version>-windows-x86_64.zip`, `Blablador-<version>-linux-arm64.tar.gz` (Raspberry Pi OS 64-bit), `Blablador-<version>-macos-arm64-desktop.tar.gz` and
`Blablador-<version>-linux-x86_64.tar.gz` when a release is published and adds them to `SHA256SUMS.txt`.
Bump `version` in `Cargo.toml` with the other apps.

`/btw <question>` asks something aside while a long reply is being written: it is answered in a card above the
composer (`src/aside.rs`), reading the chat up to where that reply started, and the reply is told to carry on. The
answer is kept as a chat of its own, with the chat it came from as context.

Pictures, sound and video (`src/media.rs`, `src/audio.rs`): reply modes above the message box (Text, Image, Video,
Speech; also `/text`, `/image [ask]`, `/video [ask]`, `/speech [text]`) that stay on until ended or the chat changes.
Image draws with alias-flux2, or edits an attached picture with alias-image; Video is alias-video (`videos/sync`, an
attached picture as first frame), played in the system's player from a decrypted temporary copy; Speech is Drama 3.
The chat model also gets `generate_image` on Blablador. Every file is kept encrypted in `media/` with the chat, has
Save…, and Regenerate makes it again the same way. 🎤 Dictate records with cpal and writes Whisper's text into the
box; 🔊 Read aloud says a reply with Drama 3; 🗣 Talk (`/talk`) listens continuously, sends each turn after a pause
and says the answer (the microphone is ignored while it speaks, there is no echo cancellation). Linux needs ALSA
(`libasound2-dev`) to build.

Not yet ported: OCR of scanned PDFs, voice cloning, agent file tools, MCP, skills, scheduled tasks.
