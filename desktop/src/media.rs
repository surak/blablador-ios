//! Pictures, sound and video: the reply modes (Image, Video, Speech), the requests they make, and the files they
//! leave in a chat. The same requests as the Mac, iPhone and Android apps and `bla`: `images/generations` with
//! alias-flux2, `images/edits` with alias-image when a picture is attached, multipart `videos/sync` with alias-video,
//! Drama 3 on `audio/speech` and Whisper on `audio/transcriptions`. Every file is kept encrypted in `media/`, next to
//! the chats that name it, so it is in the history and survives a restart.

use crate::api::Api;
use crate::storage;
use anyhow::{anyhow, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use blablador_models::{IMAGE_EDIT_MODEL, IMAGE_MODELS, SPEECH_MODEL, TRANSCRIPTION_MODEL, VIDEO_MODEL};

/// What the composer makes of what is sent. Stays on after sending until it is ended or the chat changes, as in the
/// other apps: a mode that went away after one send turned every second picture into a chat message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Text,
    Image,
    Video,
    Speech,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Text, Mode::Image, Mode::Video, Mode::Speech];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Text => "Text",
            Mode::Image => "Image",
            Mode::Video => "Video",
            Mode::Speech => "Speech",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Mode::Text => "Message Blablador",
            Mode::Image => "Describe a picture, or attach one and say what to change",
            Mode::Video => "Describe a video with sound, or attach its first frame",
            Mode::Speech => "Text for Drama 3 to say",
        }
    }

    /// The task a reply made in this mode remembers, so Regenerate does it again; an attached picture makes an
    /// image an edit.
    pub fn task(self, picture: bool) -> Option<&'static str> {
        match self {
            Mode::Text => None,
            Mode::Image if picture => Some(TASK_EDIT_IMAGE),
            Mode::Image => Some(TASK_IMAGE),
            Mode::Video => Some(TASK_VIDEO),
            Mode::Speech => Some(TASK_SPEECH),
        }
    }

    /// The mode that made a reply with this task.
    pub fn of_task(task: &str) -> Option<Mode> {
        match task {
            TASK_IMAGE | TASK_EDIT_IMAGE => Some(Mode::Image),
            TASK_VIDEO => Some(Mode::Video),
            TASK_SPEECH => Some(Mode::Speech),
            _ => None,
        }
    }
}

pub const TASK_IMAGE: &str = "generate_image";
pub const TASK_EDIT_IMAGE: &str = "edit_image";
pub const TASK_VIDEO: &str = "generate_video";
pub const TASK_SPEECH: &str = "generate_speech";

/// The image model for a new picture.
pub fn image_model() -> &'static str {
    IMAGE_MODELS[0]
}

/// The prompt for a video made from a picture alone.
pub const CONTINUE_PROMPT: &str = "Continue the scene naturally, with matching sound.";

/// Video lengths offered, in seconds, and the shapes with the size each is made at.
pub const VIDEO_SECONDS: [u32; 3] = [4, 6, 10];
pub const VIDEO_ASPECTS: [(&str, &str); 3] = [("16:9", "Landscape"), ("9:16", "Portrait"), ("1:1", "Square")];

pub fn video_size(aspect: &str) -> (u32, u32) {
    match aspect {
        "9:16" => (768, 1344),
        "1:1" => (768, 768),
        _ => (1344, 768),
    }
}

// ── multipart forms ──────────────────────────────────────────────────────────

/// A multipart/form-data body, built by hand as the other apps do.
pub struct Form {
    boundary: String,
    body: Vec<u8>,
}

impl Form {
    pub fn new() -> Form {
        Form::with_boundary(format!("Boundary-{}", uuid::Uuid::new_v4().simple()))
    }

    pub fn with_boundary(boundary: String) -> Form {
        Form { boundary, body: Vec::new() }
    }

    pub fn field(mut self, name: &str, value: &str) -> Form {
        self.body.extend(format!("--{}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n", self.boundary).as_bytes());
        self
    }

    pub fn file(mut self, name: &str, filename: &str, content_type: &str, bytes: &[u8]) -> Form {
        self.body.extend(
            format!("--{}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n", self.boundary)
                .as_bytes(),
        );
        self.body.extend(bytes);
        self.body.extend(b"\r\n");
        self
    }

    /// The Content-Type header and the body.
    pub fn finish(mut self) -> (String, Vec<u8>) {
        self.body.extend(format!("--{}--\r\n", self.boundary).as_bytes());
        (format!("multipart/form-data; boundary={}", self.boundary), self.body)
    }
}

impl Default for Form {
    fn default() -> Form {
        Form::new()
    }
}

/// A picture sent to a service: PNG stays PNG, anything else is JPEG.
fn picture_file(bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(b"\x89PNG") {
        ("png", "image/png")
    } else {
        ("jpg", "image/jpeg")
    }
}

pub fn image_generation_body(model: &str, prompt: &str) -> Value {
    json!({ "model": model, "prompt": prompt, "n": 1, "size": "1024x1024" })
}

pub fn image_edit_form(form: Form, prompt: &str, picture: &[u8]) -> Form {
    let (ext, mime) = picture_file(picture);
    form.field("model", IMAGE_EDIT_MODEL).field("prompt", prompt).file("image", &format!("image.{ext}"), mime, picture)
}

/// The video request: with a first frame the clip takes its shape from the picture, so no shape or size is sent.
pub fn video_form(form: Form, prompt: &str, seconds: u32, aspect: &str, first_frame: Option<&[u8]>) -> Form {
    let mut form = form.field("model", VIDEO_MODEL).field("prompt", prompt).field("extra_params", &format!("{{\"duration\":{seconds}}}"));
    match first_frame {
        Some(frame) => {
            let (ext, mime) = picture_file(frame);
            form = form.file("first_frame", &format!("frame.{ext}"), mime, frame);
        }
        None => {
            let (width, height) = video_size(aspect);
            form = form.field("aspect_ratio", aspect).field("width", &width.to_string()).field("height", &height.to_string());
        }
    }
    form
}

pub fn transcription_form(form: Form, wav: &[u8], language: Option<&str>) -> Form {
    let mut form = form.field("model", TRANSCRIPTION_MODEL);
    if let Some(language) = language.filter(|l| !l.is_empty()) {
        form = form.field("language", language);
    }
    form.file("file", "speech.wav", "audio/wav", wav)
}

pub fn speech_body(text: &str, format: &str) -> Value {
    json!({ "model": SPEECH_MODEL, "input": text, "response_format": format })
}

/// The picture in an `images/*` answer: `data[0].b64_json`.
pub fn image_from_answer(answer: &[u8]) -> Result<Vec<u8>> {
    let value: Value = serde_json::from_slice(answer).map_err(|_| anyhow!("The image service sent no picture: {}", preview(answer)))?;
    let encoded = value["data"][0]["b64_json"].as_str().ok_or_else(|| anyhow!("No image in the answer."))?;
    base64::engine::general_purpose::STANDARD.decode(encoded.trim()).map_err(|e| anyhow!("The image came back garbled: {e}"))
}

/// An MP4 starts with an "ftyp" box. Anything else (an error page, a cut-off answer) would be saved as a black video.
pub fn is_mp4(bytes: &[u8]) -> bool {
    bytes.len() > 12 && &bytes[4..8] == b"ftyp"
}

pub fn transcription_text(answer: &[u8]) -> Result<String> {
    let value: Value = serde_json::from_slice(answer).map_err(|_| anyhow!("Whisper answered: {}", preview(answer)))?;
    Ok(value["text"].as_str().unwrap_or_default().trim().to_string())
}

fn preview(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).trim().to_string()
}

// ── the requests ─────────────────────────────────────────────────────────────

pub async fn generate_image(api: &Api, prompt: &str) -> Result<Vec<u8>> {
    let answer = api.post_for_bytes("images/generations", &image_generation_body(image_model(), prompt), Duration::from_secs(300)).await?;
    image_from_answer(&answer)
}

pub async fn edit_image(api: &Api, prompt: &str, picture: &[u8]) -> Result<Vec<u8>> {
    let picture = jpeg(picture, 1024).unwrap_or_else(|_| picture.to_vec());
    let answer = api.post_form("images/edits", image_edit_form(Form::new(), prompt, &picture), Duration::from_secs(300)).await?;
    image_from_answer(&answer)
}

pub async fn generate_video(api: &Api, prompt: &str, seconds: u32, aspect: &str, first_frame: Option<&[u8]>) -> Result<Vec<u8>> {
    let frame = first_frame.map(|f| jpeg(f, 1920).unwrap_or_else(|_| f.to_vec()));
    let form = video_form(Form::new(), prompt, seconds, aspect, frame.as_deref());
    let answer = api.post_form("videos/sync", form, Duration::from_secs(2 * 60 * 60)).await?;
    if !is_mp4(&answer) {
        let text = preview(&answer);
        return Err(if text.is_empty() {
            anyhow!("The video service sent no video ({} bytes). Try again, and keep the app open while it works.", answer.len())
        } else {
            anyhow!("The video service sent no video: {text}")
        });
    }
    Ok(answer)
}

/// Drama 3: the sound of `text`, in `format` (wav to play at once, mp3 to keep). The service may answer MP3 either
/// way; `audio::decode` reads both.
pub async fn speech(api: &Api, text: &str, format: &str) -> Result<Vec<u8>> {
    let bytes = api.post_for_bytes("audio/speech", &speech_body(text, format), Duration::from_secs(300)).await?;
    if bytes.is_empty() {
        return Err(anyhow!("Drama 3 sent nothing back."));
    }
    Ok(bytes)
}

pub async fn transcribe(api: &Api, wav: &[u8], language: Option<&str>) -> Result<String> {
    let answer = api.post_form("audio/transcriptions", transcription_form(Form::new(), wav, language), Duration::from_secs(300)).await?;
    transcription_text(&answer)
}

/// A picture as JPEG, at most `max` pixels on its long side.
pub fn jpeg(bytes: &[u8], max: u32) -> Result<Vec<u8>> {
    let picture = image::load_from_memory(bytes).map_err(|e| anyhow!("Can't open this picture: {e}"))?;
    let picture = if picture.width().max(picture.height()) > max { picture.resize(max, max, image::imageops::FilterType::Triangle) } else { picture };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&picture.to_rgb8()).map_err(|e| anyhow!("Can't convert this picture: {e}"))?;
    Ok(out)
}

// ── the files ────────────────────────────────────────────────────────────────

fn folder() -> PathBuf {
    storage::path("media")
}

/// A safe file name: only what `save` makes is ever read, deleted or opened.
fn valid(name: &str) -> bool {
    !name.is_empty() && name.len() < 80 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && !name.starts_with('.')
}

/// Keeps `bytes` encrypted and returns the name a message stores.
pub fn save(bytes: &[u8], extension: &str) -> String {
    let name = format!("{}.{extension}", uuid::Uuid::new_v4().simple());
    storage::write(&folder().join(&name), bytes);
    name
}

pub fn load(name: &str) -> Option<Vec<u8>> {
    valid(name).then(|| storage::read(&folder().join(name))).flatten()
}

pub fn delete(name: &str) {
    if valid(name) {
        let _ = std::fs::remove_file(folder().join(name));
    }
}

/// The extension for a picture's bytes.
pub fn picture_extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "jpg"
    }
}

/// The extension for Drama 3's sound.
pub fn sound_extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"RIFF") {
        "wav"
    } else {
        "mp3"
    }
}

/// Where plain copies live: a private folder, owner-only, under the user's temp folder. The name carries the uid so
/// another user of the machine cannot pre-create a fixed name and read what is written there.
fn decrypted_folder() -> PathBuf {
    #[cfg(unix)]
    let tag = format!("{}-{}", std::process::id(), unix_uid());
    #[cfg(not(unix))]
    let tag = format!("{}-{}", std::process::id(), std::env::var("USERNAME").unwrap_or_default());
    let dir = std::env::temp_dir().join(format!("blablador-decrypted-{tag}"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    dir
}

/// The process's user id without pulling in a crate: the owner of `/proc/self` on Linux, else unset.
fn unix_uid() -> u32 {
    #[cfg(target_os = "linux")]
    {
        std::fs::metadata("/proc/self").ok().map(|m| {
            use std::os::unix::fs::MetadataExt;
            m.uid()
        }).unwrap_or(0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// Deletes saved files no chat names any more — a disappearing chat's media after the app quit, or a crash
/// between saving a file and saving the chat.
pub fn sweep(keep: &std::collections::HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(folder()) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !keep.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes the folder of plain copies and everything in it.
pub fn clear_decrypted() {
    let _ = std::fs::remove_dir_all(decrypted_folder());
    // The fixed-name folder older versions used.
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("blablador-decrypted"));
}

/// A decrypted copy of a saved file, for the system's player, created owner-only from the start.
pub fn decrypted_copy(name: &str) -> Result<PathBuf> {
    let bytes = load(name).ok_or_else(|| anyhow!("The file is gone."))?;
    let dir = decrypted_folder();
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    // A name from the store can carry a path separator? Keep the copy inside the folder.
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let path = dir.join(base);
    crate::storage::write_private(&path, &bytes)?;
    Ok(path)
}


/// Opens a file with the system's own program for it.
pub fn open_with_system(path: &Path) -> Result<()> {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    command.spawn().map(|_| ()).map_err(|e| anyhow!("Couldn't open the player: {e}"))
}

/// Writes a saved file, decrypted, where the user chose.
pub fn save_as(name: &str, suggested: &str) -> Result<bool> {
    let bytes = load(name).ok_or_else(|| anyhow!("The file is gone."))?;
    let extension = name.rsplit('.').next().unwrap_or("");
    let Some(path) = rfd::FileDialog::new().set_file_name(format!("{suggested}.{extension}")).add_filter(extension, &[extension]).save_file() else {
        return Ok(false);
    };
    std::fs::write(path, bytes)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(form: Form) -> (String, String) {
        let (kind, body) = form.finish();
        (kind, String::from_utf8_lossy(&body).into_owned())
    }

    #[cfg(unix)]
    #[test]
    fn a_decrypted_copy_is_owner_only_in_a_private_folder() {
        let _env = crate::storage::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("blablador-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let previous = std::env::var("BLABLADOR_DATA_DIR").ok();
        let previous_keyring = std::env::var_os("BLABLADOR_NO_KEYRING");
        std::env::set_var("BLABLADOR_DATA_DIR", &dir);
        std::env::set_var("BLABLADOR_NO_KEYRING", "1");
        let name = save(b"RIFF....", "wav");
        let path = decrypted_copy(&name).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        clear_decrypted();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
        match previous {
            Some(value) => std::env::set_var("BLABLADOR_DATA_DIR", value),
            None => std::env::remove_var("BLABLADOR_DATA_DIR"),
        }
        match previous_keyring {
            Some(value) => std::env::set_var("BLABLADOR_NO_KEYRING", value),
            None => std::env::remove_var("BLABLADOR_NO_KEYRING"),
        }
    }

    #[test]
    fn a_sweep_removes_only_files_no_chat_names() {
        let _env = crate::storage::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("blablador-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let previous = std::env::var("BLABLADOR_DATA_DIR").ok();
        let previous_keyring = std::env::var_os("BLABLADOR_NO_KEYRING");
        std::env::set_var("BLABLADOR_DATA_DIR", &dir);
        std::env::set_var("BLABLADOR_NO_KEYRING", "1");
        let kept = save(b"kept", "jpg");
        let orphan = save(b"orphan", "jpg");
        let keep = std::collections::HashSet::from([kept.clone()]);
        sweep(&keep);
        assert!(load(&kept).is_some());
        assert!(load(&orphan).is_none());
        let _ = std::fs::remove_dir_all(&dir);
        match previous {
            Some(value) => std::env::set_var("BLABLADOR_DATA_DIR", value),
            None => std::env::remove_var("BLABLADOR_DATA_DIR"),
        }
        match previous_keyring {
            Some(value) => std::env::set_var("BLABLADOR_NO_KEYRING", value),
            None => std::env::remove_var("BLABLADOR_NO_KEYRING"),
        }
    }

    #[test]
    fn a_video_without_a_picture_has_a_shape_and_size() {
        let (kind, body) = text(video_form(Form::with_boundary("B".into()), "a cat", 6, "9:16", None));
        assert_eq!(kind, "multipart/form-data; boundary=B");
        assert!(body.starts_with("--B\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nalias-video\r\n"));
        assert!(body.contains("name=\"prompt\"\r\n\r\na cat\r\n"));
        assert!(body.contains("name=\"extra_params\"\r\n\r\n{\"duration\":6}\r\n"));
        assert!(body.contains("name=\"aspect_ratio\"\r\n\r\n9:16\r\n"));
        assert!(body.contains("name=\"width\"\r\n\r\n768\r\n"));
        assert!(body.contains("name=\"height\"\r\n\r\n1344\r\n"));
        assert!(!body.contains("first_frame"));
        assert!(body.ends_with("--B--\r\n"));
    }

    #[test]
    fn a_video_from_a_picture_sends_the_frame_and_no_shape() {
        let png = b"\x89PNG\r\n\x1a\nrest";
        let (_, body) = text(video_form(Form::with_boundary("B".into()), "go on", 4, "16:9", Some(png)));
        assert!(body.contains("name=\"first_frame\"; filename=\"frame.png\"\r\nContent-Type: image/png\r\n\r\n"));
        assert!(!body.contains("aspect_ratio"));
        assert!(!body.contains("width"));
    }

    #[test]
    fn an_edit_sends_the_edit_model_and_the_picture() {
        let (_, body) = text(image_edit_form(Form::with_boundary("B".into()), "make it blue", &[0xFF, 0xD8, 0xFF, 0x00]));
        assert!(body.contains("name=\"model\"\r\n\r\nalias-image\r\n"));
        assert!(body.contains("name=\"prompt\"\r\n\r\nmake it blue\r\n"));
        assert!(body.contains("name=\"image\"; filename=\"image.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n"));
    }

    #[test]
    fn a_transcription_names_whisper_and_the_language() {
        let (_, body) = text(transcription_form(Form::with_boundary("B".into()), b"RIFF", Some("de")));
        assert!(body.contains("name=\"model\"\r\n\r\nfaster-whisper-large-v3\r\n"));
        assert!(body.contains("name=\"language\"\r\n\r\nde\r\n"));
        assert!(body.contains("name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF\r\n"));
        let (_, body) = text(transcription_form(Form::with_boundary("B".into()), b"RIFF", Some("")));
        assert!(!body.contains("language"));
    }

    #[test]
    fn json_requests_match_the_other_apps() {
        assert_eq!(image_generation_body("alias-flux2", "a potato"), json!({"model": "alias-flux2", "prompt": "a potato", "n": 1, "size": "1024x1024"}));
        assert_eq!(image_model(), "alias-flux2");
        assert_eq!(speech_body("Hallo", "mp3"), json!({"model": "alias-voice-drama3", "input": "Hallo", "response_format": "mp3"}));
    }

    #[test]
    fn answers_are_read() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"\x89PNGdata");
        let answer = format!("{{\"data\":[{{\"b64_json\":\"{encoded}\"}}]}}");
        assert_eq!(image_from_answer(answer.as_bytes()).unwrap(), b"\x89PNGdata");
        assert!(image_from_answer(b"{\"data\":[]}").is_err());
        assert!(image_from_answer(b"<html>bad gateway</html>").unwrap_err().to_string().contains("bad gateway"));
        assert_eq!(transcription_text(b"{\"text\":\"  hello there \"}").unwrap(), "hello there");
        assert!(is_mp4(b"\0\0\0\x18ftypmp42\0\0\0\0"));
        assert!(!is_mp4(b"{\"error\":\"busy\"}"));
    }

    #[test]
    fn modes_and_tasks_go_both_ways() {
        assert_eq!(Mode::Image.task(false), Some(TASK_IMAGE));
        assert_eq!(Mode::Image.task(true), Some(TASK_EDIT_IMAGE));
        assert_eq!(Mode::Text.task(true), None);
        for mode in [Mode::Image, Mode::Video, Mode::Speech] {
            assert_eq!(Mode::of_task(mode.task(true).unwrap()), Some(mode));
        }
        assert_eq!(Mode::of_task("web_search"), None);
    }

    #[test]
    fn only_saved_names_are_touched() {
        assert!(valid("0123abcd.png"));
        assert!(!valid("../chats.json"));
        assert!(!valid(".storageKey"));
        assert!(!valid(""));
        assert_eq!(picture_extension(b"\x89PNGxx"), "png");
        assert_eq!(sound_extension(b"RIFF...."), "wav");
        assert_eq!(sound_extension(b"ID3..."), "mp3");
    }
}

#[cfg(test)]
mod live_video_probe {
    /// Not a real test: `BLABLADOR_LIVE=1 cargo test live_video -- --ignored --nocapture` makes one real video.
    #[tokio::test]
    #[ignore]
    async fn live_video() {
        let key = std::env::var("BLABLADOR_API_KEY").unwrap();
        let api = crate::api::Api::new("", &key, 0);
        let start = std::time::Instant::now();
        let result = super::generate_video(&api, "a paper boat on a pond", 4, "16:9", None).await;
        eprintln!("after {:?}: {:?}", start.elapsed(), result.map(|v| v.len()).map_err(|e| format!("{e:#}")));
    }
}
