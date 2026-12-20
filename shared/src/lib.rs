//! What each Blablador model is for.
//!
//! `/v1/models` lists everything the router serves — chat models next to embedders, image and video models and
//! the molecular job APIs — and tells you nothing about which is which. Both the desktop app and `bla` need the
//! same answer to "can I chat with this?" and "which model draws a picture?", so the answer lives here once.
//!
//! The same table is `RemoteModel.isChatCapable` and `BlabladorAPI`'s constants in the Swift apps, and
//! `BlabladorApi` on Android. Keep the four in step.

#![forbid(unsafe_code)]

/// The five molecular job APIs: their protocol, forms and the check on what they hand back.
pub mod molecular;
/// A security audit by several models that check each other.
pub mod audit;
pub mod shell;
pub mod outside;
pub mod public_net;
/// The key hand-off: an app asks the token generator for a key and collects it once the user approves.
pub mod handoff;
pub mod platform;
pub mod text;
/// Naming a chat from its first message.
pub mod title;
pub mod voice;

/// The default chat model.
pub const DEFAULT_MODEL: &str = "deepseek-v4.1-flash-at-hzdr";
/// Blablador's quick model for small jobs: chat titles, picking out memories.
pub const FAST_MODEL: &str = "alias-fast";
/// Text to image. Only the second can edit a picture it is given.
pub const IMAGE_MODELS: &[&str] = &["alias-flux2", "alias-image"];
pub const IMAGE_EDIT_MODEL: &str = "alias-image";
/// Text to video with sound (MiniMax-H3).
pub const VIDEO_MODEL: &str = "alias-video";
/// Drama 3 speech, including cloned voices.
pub const SPEECH_MODEL: &str = "alias-voice-drama3";
pub const TRANSCRIPTION_MODEL: &str = "faster-whisper-large-v3";
pub const EMBEDDING_MODEL: &str = "alias-qwen3-4b-embeddings";
pub const RERANK_MODEL: &str = "alias-qwen3-4b-reranker";
/// LightOnOCR, for pictures of text.
pub const OCR_MODEL: &str = "alias-ocr";
/// Clef: a situation and typed questions in (`POST /v1/systemone`), probabilities out. Not a conversation.
pub const DECISION_MODEL: &str = "alias-clef";
/// VGGT-Ω: photos of a place in, a map and a point cloud out.
pub const VISUAL_GEOMETRY_MODEL: &str = "alias-visual-geometry";

/// The molecular models: asynchronous job APIs over `POST /responses`, not completions. A request queues work
/// that runs for minutes to hours, so they must never be offered as chat models.
pub const MOLECULAR_MODELS: &[&str] = &[
    "alias-esmfold2",
    "alias-bioemu2",
    "alias-rfdiffusion3",
    "alias-bindcraft",
    "alias-proteina-complexa",
];

/// What a model is good for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chat,
    Image,
    Video,
    Speech,
    Transcription,
    Embedding,
    Rerank,
    Ocr,
    VisualGeometry,
    /// Clef, the decision model: answers typed questions about a situation.
    Decision,
    /// Folding, designing and sampling proteins. A job API, not a conversation.
    Molecular,
    /// Serves some other purpose; whatever it is, it isn't a conversation.
    Other,
}

impl Kind {
    /// What to call it in a list.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Chat => "chat",
            Kind::Image => "image",
            Kind::Video => "video",
            Kind::Speech => "speech",
            Kind::Transcription => "transcription",
            Kind::Embedding => "embeddings",
            Kind::Rerank => "reranking",
            Kind::Ocr => "OCR",
            Kind::VisualGeometry => "3D from photos",
            Kind::Decision => "decisions",
            Kind::Molecular => "molecular (a job, not a chat)",
            Kind::Other => "not for chatting",
        }
    }
}

/// What this model id is for. Named models are matched first, because the loose rules below would misread some
/// of them — `alias-fast` and `alias-visual-geometry` are both ordinary chat completions underneath.
pub fn kind(id: &str) -> Kind {
    let lower = id.to_ascii_lowercase();
    if MOLECULAR_MODELS.contains(&lower.as_str()) {
        return Kind::Molecular;
    }
    if lower == DECISION_MODEL || lower.contains("clef") {
        return Kind::Decision;
    }
    if lower == VISUAL_GEOMETRY_MODEL {
        return Kind::VisualGeometry;
    }
    if lower == OCR_MODEL {
        return Kind::Ocr;
    }
    if lower == VIDEO_MODEL || lower.contains("video") {
        return Kind::Video;
    }
    if lower.contains("rerank") {
        return Kind::Rerank;
    }
    if lower.contains("embedding") {
        return Kind::Embedding;
    }
    if lower.contains("whisper") {
        return Kind::Transcription;
    }
    if lower.contains("voice") {
        return Kind::Speech;
    }
    if lower.contains("flux") || lower.contains("image") {
        return Kind::Image;
    }
    if lower.contains("davinci") || lower.contains("anonymizer") {
        return Kind::Other;
    }
    Kind::Chat
}

/// Whether a model can hold a conversation. Everything else in `/v1/models` is a tool of some other kind.
pub fn is_chat_capable(id: &str) -> bool {
    kind(id) == Kind::Chat
}

/// Sampling a model's makers recommend, for when the user set none: `(temperature, top_p)`, `top_p` None where they
/// publish only a temperature. `thinking` is false when thinking was turned off (effort `off`), which some families
/// sample differently. None for a family whose makers publish no recommendation (or only benchmark settings): the
/// server's defaults decide. Aliases that don't name the family get None too. Sources, from each model card:
/// - Qwen3: huggingface.co/Qwen/Qwen3-32B "Best Practices": thinking 0.6/0.95, non-thinking 0.7/0.8.
/// - Qwen4: huggingface.co/Qwen/Qwen4-35B-A3B: thinking 1.0/0.95, non-thinking 0.7/0.8.
/// - DeepSeek V4 and V4.1: huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash and DeepSeek-V4-Flash-0731: temperature 1.0,
///   top_p 0.95 for agentic use.
/// - gpt-oss: github.com/openai/gpt-oss "Recommended Sampling Parameters": 1.0/1.0.
/// - Kimi K2: huggingface.co/moonshotai/Kimi-K2-Instruct: temperature 0.6, no top_p.
pub fn recommended_sampling(id: &str, thinking: bool) -> Option<(f64, Option<f64>)> {
    let id = id.to_ascii_lowercase();
    // "qwen3" alone, not "qwen3.6" or "qwen35": a later generation the Qwen3 card does not cover.
    let family = |name: &str| {
        id.match_indices(name).any(|(at, _)| !id[at + name.len()..].starts_with(|c: char| c == '.' || c.is_ascii_digit()))
    };
    if !is_chat_capable(&id) {
        return None;
    }
    if family("qwen4") {
        return Some(if thinking { (1.0, Some(0.95)) } else { (0.7, Some(0.8)) });
    }
    if family("qwen3") {
        return Some(if thinking { (0.6, Some(0.95)) } else { (0.7, Some(0.8)) });
    }
    if id.contains("deepseek-v4") || id.contains("deepseek-v41") {
        return Some((1.0, Some(0.95)));
    }
    if id.contains("gpt-oss") {
        return Some((1.0, Some(1.0)));
    }
    if id.contains("kimi-k2") {
        return Some((0.6, None));
    }
    None
}

/// The chat models out of a `/v1/models` listing, in the order the router gave them.
pub fn chat_models<'a, I: IntoIterator<Item = &'a str>>(ids: I) -> Vec<&'a str> {
    ids.into_iter().filter(|id| is_chat_capable(id)).collect()
}

/// The image models the endpoint actually serves, in our order of preference.
pub fn image_models<'a>(ids: &'a [String]) -> Vec<&'a str> {
    IMAGE_MODELS
        .iter()
        .filter_map(|wanted| ids.iter().find(|id| id.eq_ignore_ascii_case(wanted)).map(|id| id.as_str()))
        .collect()
}

/// The model for small jobs: `alias-fast` on Blablador, the chat's own model anywhere else.
pub fn helper_model<'a>(endpoint: &str, chat_model: &'a str) -> &'a str {
    if endpoint.trim().trim_end_matches('/') == "https://api.blablador.fz-juelich.de/v1" {
        FAST_MODEL
    } else {
        chat_model
    }
}

/// Where Blablador API keys are made: the Blablador Token Generator (sign in with JSC Login).
pub const TOKEN_GENERATOR: &str = "https://token.blablador.fz-juelich.de";

/// The token generator to use: `BLABLADOR_TOKEN_GENERATOR` when set (a test copy, or someone's own), else Blablador's.
pub fn token_generator() -> String {
    std::env::var("BLABLADOR_TOKEN_GENERATOR").ok().map(|b| b.trim().trim_end_matches('/').to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| TOKEN_GENERATOR.to_string())
}

/// The token generator's form for a new key, filled in with `name`, `description` and a lifetime of `days`.
pub fn new_token_url(name: &str, description: &str, days: u32) -> String {
    format!(
        "{TOKEN_GENERATOR}/tokens/new?name={}&description={}&days={days}",
        url_encode(name),
        url_encode(description)
    )
}

/// GitHub's new-issue page, with the body ending in "Blablador <version> on <platform>" so a report says where it came from.
pub fn feedback_url(version: &str, platform: &str) -> String {
    format!("https://github.com/surak/blablador-ios/issues/new?body={}", url_encode(&format!("\n\n---\nBlablador {version} on {platform}")))
}

/// The operating system's name as people know it, for feedback reports.
pub fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        "freebsd" => "FreeBSD",
        other => other,
    }
}

/// The description a new key gets: "API key for <name>, made <date>".
pub fn token_description(name: &str, date: &str) -> String {
    format!("API key for {name}, made {date}")
}

/// Today's date (UTC) as YYYY-MM-DD, without a date library.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    date_from_unix(secs)
}

/// A Unix time as YYYY-MM-DD (UTC), by Howard Hinnant's days-to-civil.
pub fn date_from_unix(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Percent-encodes everything but RFC 3986's unreserved characters, so a space is `%20`.
fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The greeting name in the token generator's `/api/v1/user` answer (`user.name`), if there is one.
pub fn token_user_name(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let name = value.get("user")?.get("name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod token_tests {
    use super::*;

    #[test]
    fn feedback_url_carries_version_and_platform() {
        assert_eq!(
            feedback_url("1.2.3", "Linux"),
            "https://github.com/surak/blablador-ios/issues/new?body=%0A%0A---%0ABlablador%201.2.3%20on%20Linux"
        );
    }

    #[test]
    fn new_token_url_is_encoded() {
        assert_eq!(
            new_token_url("Blablador desktop (Linux)", &token_description("Blablador desktop (Linux)", "2026-12-01"), 365),
            "https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20desktop%20%28Linux%29\
             &description=API%20key%20for%20Blablador%20desktop%20%28Linux%29%2C%20made%202026-12-01&days=365"
        );
    }

    #[test]
    fn dates_from_unix_time() {
        assert_eq!(date_from_unix(0), "1970-01-01");
        assert_eq!(date_from_unix(1_796_083_200), "2026-12-01");
        assert_eq!(date_from_unix(951_782_400), "2000-02-29");
    }

    #[test]
    fn reads_the_user_name() {
        assert_eq!(token_user_name(r#"{"user":{"name":" Ada Lovelace ","email":"a@b"}}"#).as_deref(), Some("Ada Lovelace"));
        assert_eq!(token_user_name(r#"{"user":{"name":""}}"#), None);
        assert_eq!(token_user_name(r#"{"name":"x"}"#), None);
        assert_eq!(token_user_name("nope"), None);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recommended_sampling_by_family() {
        use super::recommended_sampling as r;
        assert_eq!(r("Qwen/Qwen3-32B", true), Some((0.6, Some(0.95))));
        assert_eq!(r("qwen3-coder", false), Some((0.7, Some(0.8))));
        assert_eq!(r("Qwen4-35B-A3B", true), Some((1.0, Some(0.95))));
        assert_eq!(r("qwen3.8-flash-next", true), None, "a later Qwen3.x is not the Qwen3 card");
        assert_eq!(r("deepseek-v4.1-flash-at-hzdr", true), Some((1.0, Some(0.95))));
        assert_eq!(r("alias-deepseek-v41-flash-booster", true), Some((1.0, Some(0.95))));
        assert_eq!(r("openai/gpt-oss-120b", true), Some((1.0, Some(1.0))));
        assert_eq!(r("Kimi-K2-Instruct", true), Some((0.6, None)));
        assert_eq!(r("alias-kimi-k31-pro", true), None);
        assert_eq!(r("alias-glm-5.3-flash", true), None);
        assert_eq!(r("alias-fast", true), None);
        assert_eq!(r("alias-qwen3-4b-embeddings", true), None, "not a chat model");
    }


    use super::*;

    #[test]
    fn molecular_models_are_never_chat_models() {
        for id in MOLECULAR_MODELS {
            assert_eq!(kind(id), Kind::Molecular, "{id}");
            assert!(!is_chat_capable(id), "{id}");
            assert!(!is_chat_capable(&id.to_uppercase()), "{id} in capitals");
        }
    }

    #[test]
    fn ordinary_alias_models_still_chat() {
        // The giveaway is the name, not the "alias-" prefix.
        assert!(is_chat_capable(FAST_MODEL));
        assert!(is_chat_capable(DEFAULT_MODEL));
        assert!(is_chat_capable("alias-large"));
        assert_eq!(kind(VISUAL_GEOMETRY_MODEL), Kind::VisualGeometry);
    }

    #[test]
    fn tools_are_sorted_by_what_they_do() {
        assert_eq!(kind("alias-clef"), Kind::Decision);
        assert!(!is_chat_capable("alias-clef"));
        assert_eq!(kind("alias-flux2"), Kind::Image);
        assert_eq!(kind("alias-video"), Kind::Video);
        assert_eq!(kind("alias-voice-drama3"), Kind::Speech);
        assert_eq!(kind("faster-whisper-large-v3"), Kind::Transcription);
        assert_eq!(kind("alias-qwen3-4b-embeddings"), Kind::Embedding);
        assert_eq!(kind("alias-qwen3-4b-reranker"), Kind::Rerank);
        assert_eq!(kind("alias-ocr"), Kind::Ocr);
    }

    #[test]
    fn picks_chat_and_image_models_out_of_a_listing() {
        let listing = ["alias-fast", "alias-esmfold2", "alias-flux2", "alias-qwen3-4b-embeddings"];
        assert_eq!(chat_models(listing), vec!["alias-fast"]);
        let owned: Vec<String> = listing.iter().map(|s| s.to_string()).collect();
        assert_eq!(image_models(&owned), vec!["alias-flux2"]);
    }

    #[test]
    fn helper_model_is_the_chat_model_off_blablador() {
        assert_eq!(helper_model("https://api.blablador.fz-juelich.de/v1/", "mine"), FAST_MODEL);
        assert_eq!(helper_model("http://localhost:8000/v1", "mine"), "mine");
    }
}
