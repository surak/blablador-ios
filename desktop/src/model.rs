//! Chats, messages, settings and long-term memory, with their encrypted storage.

use crate::{api, storage};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// A file attached to a question, as the text the model reads.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub text: String,
    /// A picture's own bytes, kept encrypted in media/ (media.rs): an Image reply edits it, a Video reply opens on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    Running,
    Done,
    Failed,
    Denied,
}

/// A tool call made while answering.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub id: Uuid,
    pub tool: String,
    pub arguments: String,
    pub result: String,
    pub state: StepState,
}

/// A knowledge base passage used to answer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Citation {
    pub document: String,
    pub page: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub role: Role,
    pub content: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub citations: Vec<Citation>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub tokens: Option<(u64, u64)>,
    /// Seconds the whole reply took, from sending to the last word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_secs: Option<f64>,
    /// Seconds from sending the first model request to its first streamed word or thought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_token_secs: Option<f64>,
    /// Output tokens per second of streaming after the first token, over the turn's model requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_sec: Option<f64>,
    pub created: DateTime<Utc>,
    /// The chat a question was asked aside (/btw) in, so the kept chat says where it came from.
    #[serde(default)]
    pub aside_of: Option<String>,
    /// Pictures, sound and videos this reply made, as files in media/ (media.rs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<String>,
    /// What made the reply (generate_image, edit_image, generate_speech, generate_video), so Regenerate draws, speaks
    /// or films it again instead of answering it as a question; `request` is the text it was asked with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    /// "Searching the web…" and the like while the reply is being written; not saved.
    #[serde(skip)]
    pub status: Option<String>,
    /// How the reply ended when that is worth knowing: cut off at the model's output limit, or out of steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Message {
        Message {
            id: Uuid::new_v4(),
            role,
            content: content.into(),
            reasoning: String::new(),
            attachments: vec![],
            steps: vec![],
            citations: vec![],
            error: None,
            model: None,
            tokens: None,
            total_secs: None,
            first_token_secs: None,
            tokens_per_sec: None,
            created: Utc::now(),
            aside_of: None,
            images: vec![],
            audio: vec![],
            videos: vec![],
            task: None,
            request: None,
            status: None,
            notice: None,
        }
    }

    /// Every file of media/ this message names.
    pub fn media(&self) -> impl Iterator<Item = &String> {
        self.images.iter().chain(&self.audio).chain(&self.videos).chain(self.attachments.iter().filter_map(|a| a.picture.as_ref()))
    }

    /// The picture attached to this message, if any (the last one).
    pub fn picture(&self) -> Option<&String> {
        self.attachments.iter().rev().find_map(|a| a.picture.as_ref())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Conversation {
    pub id: Uuid,
    pub title: String,
    pub messages: Vec<Message>,
    /// Knowledge bases searched for every question in this chat.
    #[serde(default)]
    pub knowledge: Vec<Uuid>,
    /// What was said in the chat a question was asked aside in, before the long reply started: the aside's
    /// chat reads on its own, and a follow-up has the context.
    #[serde(default)]
    pub context: Vec<Message>,
    pub created: DateTime<Utc>,
    pub updated: DateTime<Utc>,
    /// A disappearing chat: never written to chats.json, not in the list, not searched, nothing learned from it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ephemeral: bool,
    /// The bla session answering this chat (`/proof`): its later messages go to `bla -r` instead of a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bla_session: Option<String>,
    /// This chat read outside content (web pages, files, command output, knowledge): memory changes are
    /// refused in it until the user unlocks them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_locked: bool,
}

impl Conversation {
    /// Every file of media/ the chat names, to delete with it.
    pub fn media(&self) -> Vec<String> {
        self.messages.iter().chain(&self.context).flat_map(|m| m.media().cloned()).collect()
    }

    pub fn new() -> Conversation {
        let now = Utc::now();
        Conversation { id: Uuid::new_v4(), title: "New chat".into(), messages: vec![], knowledge: vec![], context: vec![], created: now, updated: now, ephemeral: false, bla_session: None, memory_locked: false }
    }
}

pub fn load_chats() -> Vec<Conversation> {
    let mut chats: Vec<Conversation> = storage::read_json(&storage::path("chats.json")).unwrap_or_default();
    chats.sort_by(|a, b| b.updated.cmp(&a.updated));
    for chat in &mut chats {
        repair_title(chat);
    }
    chats
}

/// A title that is the title helper's refusal ("I'm sorry, I can't help with that") becomes the chat's first words.
pub fn repair_title(chat: &mut Conversation) {
    if !blablador_models::title::is_refusal(&chat.title) {
        return;
    }
    if let Some(first) = chat.messages.iter().find(|m| m.role == Role::User).and_then(|m| m.content.lines().find(|l| !l.trim().is_empty())) {
        let line = first.trim();
        chat.title = if line.chars().count() > 40 { format!("{}…", line.chars().take(40).collect::<String>()) } else { line.to_string() };
    }
}

pub fn save_chats(chats: &[Conversation]) {
    storage::write_json(&storage::path("chats.json"), &saved(chats));
}

/// The chats that go into the file: everything but the disappearing ones, which are never written down.
pub fn saved(chats: &[Conversation]) -> Vec<Conversation> {
    chats.iter().filter(|c| !c.ephemeral).cloned().collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub endpoint: String,
    pub model: String,
    /// Thinking effort per model.
    pub efforts: HashMap<String, String>,
    /// Which way of asking for an effort each model accepted (see effort.rs).
    pub effort_worked: HashMap<String, usize>,
    pub instructions: String,
    pub timeout_minutes: u64,
    pub web_search: bool,
    pub memory: bool,
    pub learn: bool,
    pub search_chats: bool,
    pub commands: bool,
    /// When a command asks first, as in bla: "default" asks only before what can't be undone, "careful" lets only
    /// commands that look through, "yolo" never asks.
    pub ask_mode: String,
    /// Folder commands run in.
    pub workspace: Option<String>,
    /// The last folder agent mode worked in, suggested when the model asks for a folder.
    pub last_workspace: Option<String>,
    pub dark: bool,
    /// Cmd/Ctrl+Enter sends and Enter makes a new line, for those who prefer it; off: Enter sends.
    pub command_enter_sends: bool,
    /// Video mode's length in seconds and shape (16:9, 9:16, 1:1).
    pub video_seconds: u32,
    pub video_aspect: String,
    /// The language spoken to the microphone (ISO 639-1, such as "de"); empty lets Whisper guess.
    pub speech_language: String,
    /// The name the Blablador Token Generator gives the key, for the greeting and as the author of proof papers;
    /// kept when a lookup fails, so being offline never loses it.
    pub user_name: String,
    /// Temperature and top_p, as `sampling` in bla's settings. Null (the default): what the model's makers recommend
    /// for its family (`blablador_models::recommended_sampling`), else the server's defaults. `false`: none sent. An
    /// object such as `{"temperature": 0.2, "top_p": 0.9}`: exactly that, for every model.
    pub sampling: serde_json::Value,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            endpoint: api::DEFAULT_ENDPOINT.into(),
            model: api::DEFAULT_MODEL.into(),
            efforts: HashMap::new(),
            effort_worked: HashMap::new(),
            instructions: String::new(),
            timeout_minutes: 10,
            web_search: true,
            memory: true,
            learn: false,
            search_chats: true,
            commands: false,
            ask_mode: "default".into(),
            workspace: None,
            last_workspace: None,
            dark: true,
            command_enter_sends: false,
            video_seconds: 4,
            video_aspect: "16:9".into(),
            speech_language: String::new(),
            user_name: String::new(),
            sampling: serde_json::Value::Null,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        storage::read_json(&storage::path("settings.json")).unwrap_or_default()
    }

    pub fn save(&self) {
        storage::write_json(&storage::path("settings.json"), self);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Memory {
    pub id: Uuid,
    pub text: String,
    pub created: DateTime<Utc>,
}

/// Long-term memory: facts about the user that every chat sees, numbered so the model can forget one.
#[derive(Default)]
pub struct MemoryStore {
    pub memories: Vec<Memory>,
    /// When the file was last read or written here; bla, the command line, changes it too.
    loaded: Option<std::time::SystemTime>,
}

impl MemoryStore {
    pub const MAX: usize = 500;
    /// Up to this many memories are always sent; beyond it only those sharing words with the question.
    const ALWAYS_SENT: usize = 30;

    fn modified() -> Option<std::time::SystemTime> {
        std::fs::metadata(storage::path("memories.json")).and_then(|m| m.modified()).ok()
    }

    pub fn load() -> MemoryStore {
        MemoryStore { memories: storage::read_json(&storage::path("memories.json")).unwrap_or_default(), loaded: Self::modified() }
    }

    /// Reads the file again when another program changed it since.
    pub fn refresh(&mut self) {
        let modified = Self::modified();
        if modified.is_some() && modified != self.loaded {
            if let Some(memories) = storage::read_json(&storage::path("memories.json")) {
                self.memories = memories;
            }
            self.loaded = modified;
        }
    }

    fn save(&mut self) {
        storage::write_json(&storage::path("memories.json"), &self.memories);
        self.loaded = Self::modified();
    }

    pub fn add(&mut self, text: &str) -> bool {
        self.refresh();
        let text = text.trim();
        if text.is_empty() || self.memories.iter().any(|m| m.text.eq_ignore_ascii_case(text)) {
            return false;
        }
        self.memories.push(Memory { id: Uuid::new_v4(), text: text.into(), created: Utc::now() });
        if self.memories.len() > Self::MAX {
            self.memories.remove(0);
        }
        self.save();
        true
    }

    pub fn forget(&mut self, number: usize) -> Option<Memory> {
        self.refresh();
        if number == 0 || number > self.memories.len() {
            return None;
        }
        let removed = self.memories.remove(number - 1);
        self.save();
        Some(removed)
    }

    pub fn delete(&mut self, id: Uuid) {
        self.refresh();
        self.memories.retain(|m| m.id != id);
        self.save();
    }

    /// Forgets every fact, for "Forget everything".
    pub fn delete_all(&mut self) {
        self.refresh();
        self.memories.clear();
        self.save();
    }

    pub fn system_prompt(&self, question: &str) -> String {
        let mut prompt = String::from("You have a long-term memory of the user that lasts across chats. Call remember when the user shares something lasting about themselves (name, job, preferences, ongoing projects) or asks you to remember something; save one short fact per call, written in the third person. Call forget with a number when the user says a memory is wrong or asks you to forget it. Never save passwords, keys or other secrets.");
        if self.memories.is_empty() {
            return prompt + " You don't remember anything yet.";
        }
        let mut shown: Vec<usize> = (0..self.memories.len()).collect();
        if self.memories.len() > Self::ALWAYS_SENT {
            let asked = words(question);
            let mut scored: Vec<(usize, usize)> =
                shown.iter().map(|&i| (i, words(&self.memories[i].text).intersection(&asked).count())).filter(|(_, s)| *s > 0).collect();
            scored.sort_by(|a, b| b.1.cmp(&a.1));
            let mut keep: HashSet<usize> = scored.into_iter().take(20).map(|(i, _)| i).collect();
            keep.extend(self.memories.len().saturating_sub(10)..self.memories.len());
            shown.retain(|i| keep.contains(i));
        }
        prompt += "\n\nWhat you remember about the user:\n";
        for i in shown {
            prompt += &format!("{}. {}\n", i + 1, self.memories[i].text);
        }
        prompt
    }
}

/// Lowercased words of four letters or more, for keyword matching.
pub fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(|w| w.to_lowercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disappearing_chat_is_never_written_down() {
        let mut kept = Conversation::new();
        kept.title = "Kept".into();
        let mut gone = Conversation::new();
        gone.title = "Gone".into();
        gone.ephemeral = true;
        let saved = saved(&[gone, kept]);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].title, "Kept");
        // Nothing of the flag reaches the file: a chat read back is an ordinary one.
        let json = serde_json::to_string(&saved).unwrap();
        assert!(!json.contains("ephemeral"));
        let back: Vec<Conversation> = serde_json::from_str(&json).unwrap();
        assert!(!back[0].ephemeral);
    }

    #[test]
    fn the_memory_lock_survives_a_round_trip() {
        let chat = Conversation::new();
        assert!(!chat.memory_locked);
        let mut locked = chat.clone();
        locked.memory_locked = true;
        let json = serde_json::to_string(&vec![locked.clone()]).unwrap();
        let back: Vec<Conversation> = serde_json::from_str(&json).unwrap();
        assert!(back[0].memory_locked);
        // Chats written before the field existed read as unlocked.
        let old: Conversation = serde_json::from_str("{\"id\":\"00000000-0000-0000-0000-000000000000\",\"title\":\"x\",\"messages\":[],\"created\":\"2025-01-01T00:00:00Z\",\"updated\":\"2025-01-01T00:00:00Z\"}").unwrap();
        assert!(!old.memory_locked);
        // An unlocked chat doesn't write the field at all.
        assert!(!serde_json::to_string(&vec![chat]).unwrap().contains("memory_locked"));
    }
    #[test]
    fn a_refused_title_becomes_the_first_words() {
        let mut chat = Conversation::new();
        chat.title = "I'm sorry, I can't help with that".into();
        chat.messages.push(Message::new(Role::User, "how do I prune a pear tree\nin winter"));
        repair_title(&mut chat);
        assert_eq!(chat.title, "how do I prune a pear tree");
        chat.title = "Pruning pear trees".into();
        repair_title(&mut chat);
        assert_eq!(chat.title, "Pruning pear trees");
    }
}
