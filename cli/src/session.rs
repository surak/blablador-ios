//! Sessions are append-only JSON lines in `~/.bla/sessions`, one file per session, each line sealed with the key
//! in `vault` so that only the user can read it.
//! Whatever the model saw is in the log, so a session can always be resumed exactly:
//! `{"type":"meta",…}`, then `{"type":"message","message":…}` per message, and `{"type":"replace","messages":[…]}`
//! when a plugin rewrote the history (compaction).
//!
//! The log is a tree, as in pi: each message and replace entry has an `id` (its position among them, from 0)
//! and a `parent` (`null` for a root). `{"type":"leaf","node":N}` moves the point the conversation goes on
//! from, and `{"type":"label","node":N,"label":…}` names an entry (`null` removes the name). The model is sent
//! the path from that point up to the root, or to the nearest replace entry on it. An entry with no `parent`
//! follows the one before it, so a log written before the tree reads as one straight line.

use crate::llm::Message;
use crate::util;
use crate::vault;
use serde_json::{json, Value};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Session {
    pub id: String,
    pub cwd: PathBuf,
    pub messages: Vec<Message>,
    path: PathBuf,
    file: Option<File>,
    model: String,
    /// The Blablador app chat this session carries on (`bla -r app:<id>`), until the app has linked them.
    pub app_chat: Option<String>,
    /// Display fallback for a conversation imported from the Mac app.
    pub app_title: Option<String>,
    /// The model and prompt size of the last request since the conversation was last rewritten (compaction).
    pub usage: Option<(String, u64)>,
    /// How many messages that measurement covered, so only what came after it has to be estimated.
    /// Derived on replay rather than stored, so logs written before this existed still line up.
    pub usage_at: usize,
    /// Every message and replace entry in the log, branches included.
    pub nodes: Vec<Node>,
    /// The node the conversation goes on from; `None` before the first message.
    pub leaf: Option<usize>,
    /// Names given to nodes in the tree, with when they were given.
    pub labels: std::collections::HashMap<usize, (String, String)>,
    /// The id each node has in the log, which `parent`, `leaf` and `label` lines refer to. A line that
    /// could not be read takes no place, so a position here and an id there can differ.
    keys: std::collections::HashMap<u64, usize>,
    next_key: u64,
    /// The node added last, which a line without `parent` follows.
    last: Option<usize>,
}

pub struct Node {
    /// Its id in the log.
    pub key: u64,
    pub parent: Option<usize>,
    pub kind: NodeKind,
}

pub enum NodeKind {
    Message(Message),
    /// A rewritten history (compaction): the path stops here and starts from these messages.
    Replace(Vec<Message>),
}

pub struct Summary {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub branch: Option<String>,
    pub modified: SystemTime,
}

pub fn dir() -> PathBuf {
    util::bla_home().join("sessions")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Separate names keep the append-only log and its activity timestamp intact for `bla -c`.
fn name_path(id: &str) -> PathBuf {
    dir().join(format!("{id}.name"))
}

fn custom_name(id: &str) -> Option<String> {
    let name = String::from_utf8(vault::read(&name_path(id))?).ok()?;
    (!name.trim().is_empty() && !name.contains(char::is_control)).then_some(name)
}

/// Whether this session has a name of its own: the user's (`/rename`) or the title model's.
/// A name that is the title helper's refusal doesn't count: a new title may replace it.
pub fn has_custom_name(id: &str) -> bool {
    custom_name(id).is_some_and(|n| !blablador_models::title::is_refusal(&n))
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.contains(char::is_control) || name.trim().chars().count() > 120 {
        return Err("Choose a single-line name of 1–120 characters.".into());
    }
    Ok(())
}

pub fn rename(id: &str, name: &str) -> Result<(), String> {
    if !Session::exists(id) {
        return Err("Only saved bla sessions can be renamed.".into());
    }
    let path = name_path(id);
    if name == "--reset" {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    validate_name(name)?;
    let name = name.trim();
    let tmp = dir().join(format!(".{id}-{}.tmp", util::random_hex(12)));
    crate::vault::write(&tmp, name.as_bytes()).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(tmp);
        format!("Could not save name: {e}")
    })
}

/// Removes a saved session and its name. There is no undo, so callers confirm first.
pub fn delete(id: &str) -> Result<(), String> {
    if !valid_id(id) || !Session::exists(id) {
        return Err("Only saved bla sessions can be deleted.".into());
    }
    std::fs::remove_file(dir().join(format!("{id}.jsonl"))).map_err(|e| format!("Could not delete: {e}"))?;
    match std::fs::remove_file(name_path(id)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Deleted the log, but not its name: {e}")),
    }
}

pub fn first_line(text: &str) -> Option<String> {
    let line = text.trim().lines().next()?;
    Some(line.chars().filter(|c| !c.is_control()).take(70).collect())
}

impl Session {
    pub fn title(&self) -> String {
        // A name that is the title helper's refusal ("I'm sorry, I can't help with that") gives way to the first line.
        let real = |t: &String| !blablador_models::title::is_refusal(t);
        custom_name(&self.id)
            .filter(real)
            .or_else(|| self.app_title.clone().filter(real))
            .or_else(|| self.messages.iter().find(|m| m.role == "user").and_then(|m| first_line(&m.content)))
            .unwrap_or_else(|| self.id.clone())
    }

    pub fn rename(&mut self, name: &str) -> Result<(), String> {
        if self.file.is_none() && !self.path.exists() && name != "--reset" {
            validate_name(name)?;
            self.ensure_file();
        }
        rename(&self.id, name)
    }

    pub fn new(cwd: &Path, model: &str) -> Session {
        Session::named(&crate::registry::new_id(), cwd, model)
    }

    /// A conversation with an id decided elsewhere.
    ///
    /// An agent *is* a conversation: its history is a session, and that is why any agent can be attached to and
    /// talked to. So an agent's id is its conversation's id, and whoever starts an agent decides that id before
    /// the agent runs — it has to, because the record of the agent exists before its first word. The child is
    /// handed the id and keeps the conversation under it, rather than inventing a second name for the same
    /// thing afterwards.
    pub fn named(id: &str, cwd: &Path, model: &str) -> Session {
        Session {
            path: dir().join(format!("{id}.jsonl")),
            id: id.to_string(),
            cwd: cwd.to_path_buf(),
            messages: Vec::new(),
            file: None,
            model: model.into(),
            app_chat: None,
            app_title: None,
            usage: None,
            usage_at: 0,
            nodes: Vec::new(),
            leaf: None,
            labels: Default::default(),
            keys: Default::default(),
            next_key: 0,
            last: None,
        }
    }

    pub fn open(id: &str) -> Result<Session, String> {
        if !valid_id(id) {
            return Err(format!("no session {id}"));
        }
        let path = dir().join(format!("{id}.jsonl"));
        let mut lines = vault::lines(&path).map_err(|_| format!("no session {id}"))?;
        let mut session = Session::named(id, Path::new("."), "");
        session.path = path;
        while let Some(line) = lines.next() {
            let Ok(entry) = serde_json::from_str::<Value>(&line) else { continue };
            match entry["type"].as_str() {
                Some("meta") => {
                    session.cwd = PathBuf::from(entry["cwd"].as_str().unwrap_or("."));
                    session.app_title = entry["app_title"].as_str().and_then(first_line);
                    session.model = entry["model"].as_str().unwrap_or_default().into();
                }
                Some("message") => {
                    if let Ok(m) = serde_json::from_value(entry["message"].clone()) {
                        let (key, parent) = session.placed(&entry);
                        session.add(key, parent, NodeKind::Message(m));
                    }
                }
                Some("replace") => {
                    if let Ok(list) = serde_json::from_value(entry["messages"].clone()) {
                        let (key, parent) = session.placed(&entry);
                        session.add(key, parent, NodeKind::Replace(list));
                    }
                }
                Some("leaf") => {
                    // `null` starts over; a node this log never had is left alone rather than guessed at.
                    let target = match &entry["node"] {
                        Value::Null => Some(None),
                        v => v.as_u64().and_then(|k| session.keys.get(&k).copied()).map(Some),
                    };
                    if let Some(node) = target {
                        session.leaf = node;
                        session.rebuild();
                    }
                }
                Some("label") => {
                    if let Some(&n) = entry["node"].as_u64().and_then(|k| session.keys.get(&k)) {
                        match entry["label"].as_str() {
                            Some(l) if !l.trim().is_empty() => {
                                session.labels.insert(n, (l.to_string(), entry["at"].as_str().unwrap_or_default().to_string()));
                            }
                            _ => {
                                session.labels.remove(&n);
                            }
                        }
                    }
                }
                Some("usage") => {
                    session.usage = entry["input"].as_u64().map(|n| (entry["model"].as_str().unwrap_or_default().into(), n));
                    // The line sits after the messages that request carried, so the count here is that prompt's.
                    session.usage_at = session.messages.len();
                }
                _ => {}
            }
        }
        // A log sealed with a key this computer no longer has is refused here, rather than read as an empty
        // conversation and written over.
        if let Some(problem) = lines.problem() {
            return Err(format!("session {id} is {problem}"));
        }
        // Written before bla sealed logs: sealed now, in one step, so the conversation is kept either way.
        vault::seal_log(&session.path);
        session.repair();
        Ok(session)
    }

    /// Every message a session ever held, also those compaction has since replaced.
    pub fn logged(id: &str) -> Vec<Message> {
        if !valid_id(id) {
            return Vec::new();
        }
        let Ok(lines) = vault::lines(&dir().join(format!("{id}.jsonl"))) else { return Vec::new() };
        let mut all = Vec::new();
        for line in lines {
            let Ok(mut entry) = serde_json::from_str::<Value>(&line) else { continue };
            match entry["type"].as_str() {
                Some("message") => all.extend(serde_json::from_value::<Message>(entry["message"].take()).ok()),
                Some("replace") => all.extend(serde_json::from_value::<Vec<Message>>(entry["messages"].take()).unwrap_or_default()),
                _ => {}
            }
        }
        all
    }

    /// A session that ended mid-tool (a crash, a kill) has calls without results; answer them so the history is valid.
    fn repair(&mut self) {
        let answered: std::collections::HashSet<String> = self.messages.iter().filter_map(|m| m.tool_call_id.clone()).collect();
        if self.messages.iter().all(|m| m.tool_calls.iter().all(|c| answered.contains(&c.id))) {
            return;
        }
        // Each missing result goes right after the results its message did get.
        let mut fixed = Vec::with_capacity(self.messages.len());
        let mut owed: Vec<String> = Vec::new();
        for m in std::mem::take(&mut self.messages) {
            if m.role != "tool" {
                for id in owed.drain(..) {
                    fixed.push(Message::tool(&id, "Interrupted: bla stopped before this tool finished."));
                }
            }
            owed.extend(m.tool_calls.iter().map(|c| c.id.clone()).filter(|id| !answered.contains(id)));
            fixed.push(m);
        }
        for id in owed {
            fixed.push(Message::tool(&id, "Interrupted: bla stopped before this tool finished."));
        }
        self.replace(fixed);
    }

    fn ensure_file(&mut self) {
        if self.file.is_none() {
            let _ = std::fs::create_dir_all(dir());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(dir(), std::fs::Permissions::from_mode(0o700));
            }
            let fresh = !self.path.exists();
            if !fresh {
                // A log written before bla sealed logs is sealed whole before anything is added to it.
                vault::seal_log(&self.path);
            }
            let mut options = std::fs::OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            self.file = options.open(&self.path).ok();
            if fresh {
                let branch = crate::plugins::context::git_branch(&self.cwd);
                let meta = json!({"type": "meta", "id": self.id, "cwd": self.cwd, "model": self.model,
                                  "branch": branch, "app_title": self.app_title, "created": util::timestamp(), "version": env!("CARGO_PKG_VERSION")});
                if let Some(f) = self.file.as_mut() {
                    let _ = writeln!(f, "{}", vault::seal_line(&meta.to_string()));
                }
            }
        }
    }

    fn append(&mut self, entry: Value) {
        self.ensure_file();
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(f, "{}", vault::seal_line(&entry.to_string()));
        }
    }

    pub fn push(&mut self, message: Message) {
        let key = self.next_key;
        self.append(json!({"type": "message", "id": key, "parent": self.key_of(self.leaf), "at": util::timestamp(), "message": message}));
        self.add(key, self.leaf, NodeKind::Message(message));
    }

    /// Adds a node under `parent` and goes on from it. Following the current point is the usual case and
    /// only extends the conversation; anything else is a branch, and the path is worked out again.
    fn add(&mut self, key: u64, parent: Option<usize>, kind: NodeKind) {
        let parent = parent.filter(|&p| p < self.nodes.len());
        let follows = parent == self.leaf;
        let id = self.nodes.len();
        self.nodes.push(Node { key, parent, kind });
        self.keys.insert(key, id);
        self.next_key = self.next_key.max(key + 1);
        self.last = Some(id);
        self.leaf = Some(id);
        match (&self.nodes[id].kind, follows) {
            (NodeKind::Message(m), true) => self.messages.push(m.clone()),
            (NodeKind::Replace(list), true) => {
                self.messages = list.clone();
                self.usage = None;
                self.usage_at = 0;
            }
            (_, false) => self.rebuild(),
        }
    }

    /// The log id of a node.
    fn key_of(&self, node: Option<usize>) -> Option<u64> {
        node.map(|n| self.nodes[n].key)
    }

    /// Where a message or replace line goes: its id (a fresh one if it has none or a taken one) and its
    /// parent. A line without `parent`, written before the tree or by a `bla` from before it, follows the
    /// line before it; so does one whose parent this log never had.
    fn placed(&self, entry: &Value) -> (u64, Option<usize>) {
        let key = entry["id"].as_u64().filter(|k| !self.keys.contains_key(k)).unwrap_or(self.next_key);
        let parent = match entry.get("parent") {
            Some(Value::Null) => None,
            Some(p) => p.as_u64().and_then(|k| self.keys.get(&k).copied()).or(self.last),
            None => self.last,
        };
        (key, parent)
    }

    /// The conversation from the root, or the last rewrite, down to the current point.
    fn rebuild(&mut self) {
        let mut path = Vec::new();
        let mut at = self.leaf;
        let mut base = Vec::new();
        while let Some(n) = at {
            match &self.nodes[n].kind {
                NodeKind::Message(m) => path.push(m.clone()),
                NodeKind::Replace(list) => {
                    base = list.clone();
                    break;
                }
            }
            at = self.nodes[n].parent;
        }
        path.reverse();
        base.extend(path);
        self.messages = base;
        // The last measurement was of another path.
        self.usage = None;
        self.usage_at = 0;
    }

    /// Goes on from another point of the tree: the next message is added under `node` (`None`: start over).
    pub fn go_to(&mut self, node: Option<usize>) {
        let node = node.filter(|&n| n < self.nodes.len());
        self.append(json!({"type": "leaf", "node": self.key_of(node)}));
        self.leaf = node;
        self.rebuild();
        self.repair();
    }

    /// Names a node in the tree; an empty name removes it.
    pub fn label(&mut self, node: usize, label: &str) {
        if node >= self.nodes.len() {
            return;
        }
        let label = label.trim();
        let at = util::timestamp();
        self.append(json!({"type": "label", "node": self.nodes[node].key, "label": (!label.is_empty()).then_some(label), "at": at}));
        if label.is_empty() {
            self.labels.remove(&node);
        } else {
            self.labels.insert(node, (label.to_string(), at));
        }
    }

    /// Whether the conversation has ever gone more than one way.
    #[cfg(test)]
    pub fn branched(&self) -> bool {
        let mut seen = std::collections::HashSet::new();
        self.nodes.iter().any(|n| !seen.insert(n.parent))
    }

    /// Records a rewritten history (after compaction).
    /// Remembers how large the last prompt was, so /context has a measurement after a resume.
    pub fn record_usage(&mut self, model: &str, input: u64) {
        if input > 0 {
            self.append(json!({"type": "usage", "model": model, "input": input}));
            self.usage = Some((model.into(), input));
            // Called before the reply is pushed, so these are exactly the messages that were measured.
            self.usage_at = self.messages.len();
        }
    }

    /// Bytes of the whole conversation, and of only the messages added since the last measurement.
    /// Bytes rather than characters because that is what the endpoint tokenises, and the two differ by
    /// a factor of three or more once the text stops being English.
    pub fn message_bytes(&self) -> (u64, u64) {
        let size = |m: &Message| m.size() as u64;
        let total = self.messages.iter().map(size).sum();
        let new = self.messages.iter().skip(self.usage_at).map(size).sum();
        (total, new)
    }

    /// The endpoint's own count for this conversation, when it was taken on `model`; otherwise the model it
    /// was taken on, which makes the figure an estimate.
    pub fn anchor(&self, model: &str) -> (Option<u64>, Option<String>) {
        match &self.usage {
            Some((measured_on, n)) if measured_on == model => (Some(*n), None),
            Some((measured_on, _)) => (None, Some(measured_on.clone())),
            None => (None, None),
        }
    }

    pub fn replace(&mut self, messages: Vec<Message>) {
        let key = self.next_key;
        self.append(json!({"type": "replace", "id": key, "parent": self.key_of(self.leaf), "at": util::timestamp(), "messages": messages}));
        self.add(key, self.leaf, NodeKind::Replace(messages));
    }

    /// Whether there is a session with this id.
    pub fn exists(id: &str) -> bool {
        valid_id(id) && dir().join(format!("{id}.jsonl")).is_file()
    }

    pub fn list() -> Vec<Summary> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir()) else { return out };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(String::from) else { continue };
            if !valid_id(&id) {
                continue;
            }
            let mut branch = None;
            let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            let (mut cwd, mut title) = (String::new(), String::new());
            if let Ok(lines) = vault::lines(&path) {
                for line in lines.take(50) {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    if v["type"] == "meta" {
                        branch = v["branch"].as_str().map(String::from);
                        title = v["app_title"].as_str().and_then(first_line).unwrap_or_default();
                        cwd = v["cwd"].as_str().unwrap_or_default().into();
                    } else if v["type"] == "message" && v["message"]["role"] == "user" {
                        if title.is_empty() {
                            title = v["message"]["content"].as_str().and_then(first_line).unwrap_or_default();
                        }
                        break;
                    }
                }
            }
            let title = custom_name(&id).unwrap_or_else(|| if title.is_empty() { id.clone() } else { title });
            out.push(Summary { id, cwd, title, branch, modified });
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified));
        out
    }

    /// The most recent session started in `cwd`.
    /// The one session whose title is exactly `name` (ignoring case), so `bla -r "my name"` needn't open the picker.
    /// Two with the same title are ambiguous, and then the picker decides.
    /// The one session whose id starts with `prefix`, at least 8 characters of it: an id typed short, or cut off
    /// when copied, still opens what it names.
    pub fn by_id_prefix(prefix: &str) -> Option<String> {
        let prefix = prefix.trim();
        if prefix.len() < 8 || !valid_id(prefix) {
            return None;
        }
        let mut found = std::fs::read_dir(dir()).ok()?.flatten().filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".jsonl")?;
            id.starts_with(prefix).then(|| id.to_string())
        });
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    pub fn by_name(name: &str) -> Option<String> {
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            return None;
        }
        let mut found = Session::list().into_iter().filter(|s| s.title.to_lowercase() == name);
        let first = found.next()?;
        found.next().is_none().then_some(first.id)
    }

    pub fn last_in(cwd: &Path) -> Option<String> {
        Session::list().into_iter().find(|s| Path::new(&s.cwd) == cwd).map(|s| s.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_survives_a_resume_and_the_model_gets_only_its_path() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("first question"));
        a.push(Message::assistant_text("first answer"));
        a.push(Message::user("old follow-up"));
        a.push(Message::assistant_text("old answer"));
        a.go_to(Some(1));
        assert_eq!(a.messages.len(), 2);
        a.push(Message::user("new follow-up"));
        a.label(2, "first try");
        let said = |s: &Session| s.messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>();
        assert_eq!(said(&a), ["first question", "first answer", "new follow-up"]);
        assert!(a.branched());

        let b = Session::open(&a.id).unwrap();
        assert_eq!(said(&b), said(&a));
        assert_eq!(b.nodes.len(), 5);
        assert_eq!(b.leaf, Some(4));
        assert_eq!(b.labels.get(&2).map(|l| l.0.as_str()), Some("first try"));
        // Moving without saying anything is kept too, and a label can be taken away.
        let mut b = b;
        b.go_to(Some(3));
        b.label(2, "");
        let c = Session::open(&a.id).unwrap();
        assert_eq!(said(&c), ["first question", "first answer", "old follow-up", "old answer"]);
        assert!(c.labels.is_empty());
        // Everything ever said is still in the log.
        assert_eq!(Session::logged(&a.id).len(), 5);
    }

    #[test]
    fn ids_in_the_log_survive_a_torn_line_and_a_parentless_line_follows_the_line_before() {
        let id = format!("torn-{}", util::random_hex(8));
        std::fs::create_dir_all(dir()).unwrap();
        let msg = |key: u64, parent: Value, text: &str| json!({"type": "message", "id": key, "parent": parent, "message": Message::user(text)}).to_string();
        let log = [
            json!({"type": "meta", "id": id, "cwd": "/x", "model": "m"}).to_string(),
            msg(0, Value::Null, "zero"),
            "{torn".to_string(),
            msg(2, json!(0), "two"),
            msg(3, json!(2), "three"),
            json!({"type": "leaf", "node": 2}).to_string(),
            json!({"type": "label", "node": 3, "label": "end"}).to_string(),
            // Written by a bla from before the tree: no id, no parent. It follows "three", not the leaf.
            json!({"type": "message", "message": Message::user("old bla")}).to_string(),
        ]
        .join("\n");
        std::fs::write(dir().join(format!("{id}.jsonl")), log + "\n").unwrap();
        let mut s = Session::open(&id).unwrap();
        let said = |s: &Session| s.messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>();
        assert_eq!(said(&s), ["zero", "two", "three", "old bla"]);
        assert_eq!(s.labels.get(&2).map(|l| l.0.as_str()), Some("end"));
        // New lines get ids the log has not used, and refer to nodes by them.
        s.go_to(Some(1));
        s.push(Message::user("branch"));
        let s = Session::open(&id).unwrap();
        assert_eq!(said(&s), ["zero", "two", "branch"]);
        assert_eq!(s.nodes.iter().map(|n| n.key).collect::<Vec<_>>(), [0, 2, 3, 4, 5]);
    }

    #[test]
    fn a_log_from_before_the_tree_is_one_straight_line_and_a_rewrite_starts_the_path() {
        let id = format!("old-{}", util::random_hex(8));
        std::fs::create_dir_all(dir()).unwrap();
        let line = |m: Message| json!({"type": "message", "message": m}).to_string();
        let log = [
            json!({"type": "meta", "id": id, "cwd": "/x", "model": "m"}).to_string(),
            line(Message::user("one")),
            line(Message::assistant_text("two")),
            json!({"type": "replace", "messages": [Message::user("summary")]}).to_string(),
            line(Message::assistant_text("three")),
        ]
        .join("\n");
        std::fs::write(dir().join(format!("{id}.jsonl")), log + "\n").unwrap();
        let s = Session::open(&id).unwrap();
        assert_eq!(s.nodes.len(), 4);
        assert_eq!(s.nodes.iter().map(|n| n.parent).collect::<Vec<_>>(), [None, Some(0), Some(1), Some(2)]);
        assert_eq!(s.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["summary", "three"]);
        assert!(!s.branched());
    }

    #[test]
    fn rename_keeps_the_log_id_and_last_active_session() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "model");
        a.push(Message::user("Original question\nsecond line"));
        let mut b = Session::new(&cwd, "model");
        b.push(Message::user("Second session"));
        let older = SystemTime::now() - std::time::Duration::from_secs(60);
        a.file.as_ref().unwrap().set_modified(older).unwrap();
        let log = std::fs::read(&a.path).unwrap();
        let before = a.path.metadata().unwrap().modified().unwrap();
        a.rename("  日本語 🥔  ").unwrap();
        b.rename("日本語 🥔").unwrap();
        assert_eq!(Session::last_in(&cwd).as_deref(), Some(b.id.as_str()));
        assert_eq!(Session::open(&a.id).unwrap().title(), "日本語 🥔");
        assert_eq!(Session::list().iter().filter(|s| s.cwd == cwd.to_string_lossy() && s.title == "日本語 🥔").count(), 2);
        a.rename("Changed").unwrap();
        assert_eq!(std::fs::read(&a.path).unwrap(), log);
        assert_eq!(a.path.metadata().unwrap().modified().unwrap(), before);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(name_path(&a.id).metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        a.rename("--reset").unwrap();
        assert_eq!(a.title(), "Original question");
        assert_eq!(b.title(), "日本語 🥔");
    }

    #[test]
    fn the_last_prompt_size_survives_a_resume_and_ends_at_a_rewrite() {
        let mut s = Session::new(Path::new("/test"), "m");
        s.push(Message::user("x".repeat(400).as_str()));
        assert_eq!(s.message_bytes(), (400, 400), "nothing measured yet, so every byte is new");
        s.record_usage("m", 0);
        assert!(s.usage.is_none());
        s.record_usage("m", 4321);
        assert_eq!(Session::open(&s.id).unwrap().usage, Some(("m".into(), 4321)));
        // The measurement covered the message already there, so only what follows has to be estimated.
        assert_eq!(s.message_bytes(), (400, 0));
        s.push(Message::user("later"));
        assert_eq!(s.message_bytes(), (405, 5));
        assert_eq!(s.anchor("m"), (Some(4321), None));
        assert_eq!(s.anchor("other"), (None, Some("m".into())), "a measurement on another model is not an anchor");
        // The position survives a reload, so a resumed session does not re-estimate what was measured.
        let reopened = Session::open(&s.id).unwrap();
        assert_eq!(reopened.usage_at, 1);
        s.replace(vec![Message::user("summary")]);
        assert!(Session::open(&s.id).unwrap().usage.is_none());
    }

    #[test]
    fn a_unique_exact_name_finds_its_session() {
        let cwd = util::test_home().join(util::random_hex(10));
        let (mut a, mut b) = (Session::new(&cwd, "m"), Session::new(&cwd, "m"));
        a.push(Message::user("first"));
        b.push(Message::user("second"));
        let name = format!("Unique {}", util::random_hex(6));
        a.rename(&name).unwrap();
        assert_eq!(Session::by_name(&name.to_uppercase()).as_deref(), Some(a.id.as_str()));
        b.rename(&name).unwrap();
        assert_eq!(Session::by_name(&name), None);
        assert_eq!(Session::by_name("  "), None);
    }

    #[test]
    fn an_id_typed_short_opens_the_one_it_starts() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("one"));
        let short = &a.id[..a.id.len() - 1];
        assert_eq!(Session::by_id_prefix(short).as_deref(), Some(a.id.as_str()));
        assert_eq!(Session::by_id_prefix(&a.id[..7]), None, "too short to name one");
        assert_eq!(Session::by_id_prefix("../etc"), None);
    }

    #[test]
    fn delete_removes_the_log_and_name_of_one_session_only() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("one"));
        let mut b = Session::new(&cwd, "m");
        b.push(Message::user("two"));
        a.rename("Named").unwrap();
        delete(&a.id).unwrap();
        assert!(!Session::exists(&a.id) && !name_path(&a.id).exists());
        assert!(Session::exists(&b.id));
        assert!(delete(&a.id).is_err() && delete("../x").is_err());
    }

    #[test]
    fn new_sessions_can_be_named_before_an_answer() {
        let mut s = Session::new(Path::new("/test"), "m");
        for bad in [" ", "line\nbreak", "bad\x1b[0m", &"x".repeat(121)] {
            assert!(s.rename(bad).is_err());
        }
        assert!(!s.path.exists());
        assert!(rename("../other", "name").is_err());
        s.rename("Work").unwrap();
        assert_eq!(Session::open(&s.id).unwrap().title(), "Work");
        s.push(Message::user("question"));
        s.replace(vec![Message::user("summary")]);
        assert_eq!(Session::open(&s.id).unwrap().title(), "Work");
    }

    #[test]
    fn legacy_logs_and_imported_titles_need_no_migration() {
        let mut s = Session::new(Path::new("/test"), "m");
        std::fs::create_dir_all(dir()).unwrap();
        let log = r#"{"type":"meta","cwd":"/test","model":"m"}
{"type":"message","message":{"role":"user","content":"Legacy question"}}
"#;
        crate::secret::write_private(&s.path, log.as_bytes()).unwrap();
        let old = Session::list().into_iter().find(|row| row.id == s.id).unwrap();
        assert_eq!(old.title, "Legacy question");
        assert_eq!(old.branch, None);
        s.rename("Named later").unwrap();
        assert_eq!(std::fs::read_to_string(&s.path).unwrap(), log);
        let mut imported = Session::new(Path::new("/test"), "m");
        imported.app_title = Some("From Mac".into());
        imported.push(Message::user("First message"));
        imported.rename("Local").unwrap();
        imported.rename("--reset").unwrap();
        assert_eq!(Session::open(&imported.id).unwrap().title(), "From Mac");
    }

    #[test]
    fn round_trips_and_replaces() {
        let mut s = Session::new(Path::new("/tmp/project"), "m");
        s.push(Message::user("hello"));
        s.push(Message { role: "assistant".into(), content: "hi".into(), reasoning: "thinking".into(), ..Default::default() });
        s.replace(vec![Message::user("summary")]);
        s.push(Message {
            role: "assistant".into(),
            tool_calls: vec![crate::llm::ToolCall { id: "c9".into(), name: "bash".into(), arguments: "{}".into() }],
            ..Default::default()
        });
        s.push(Message::user("again"));
        let back = Session::open(&s.id).unwrap();
        assert_eq!(back.cwd, PathBuf::from("/tmp/project"));
        // The unanswered call got its answer right after the call.
        assert_eq!(back.messages.len(), 4);
        assert_eq!(back.messages[0], Message::user("summary"));
        assert_eq!(back.messages[2].tool_call_id.as_deref(), Some("c9"));
        assert_eq!(back.messages[3], Message::user("again"));
        assert!(Session::open("../etc/passwd").is_err());
    }

    #[test]
    fn a_log_is_sealed_and_still_resumes() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("a question only the key can read"));
        let raw = std::fs::read(&a.path).unwrap();
        assert!(raw.starts_with(blablador_vault::MAGIC));
        assert!(!raw.windows(10).any(|w| w == b"only the k"));
        let b = Session::open(&a.id).unwrap();
        assert_eq!(b.messages[0].content, "a question only the key can read");
    }

    #[test]
    fn a_plain_log_from_before_is_sealed_when_it_is_opened() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("written before the seal"));
        // As bla wrote it before it sealed anything: the same lines, in the clear.
        let plain: String = vault::lines(&a.path).unwrap().map(|line| format!("{line}\n")).collect();
        std::fs::write(&a.path, &plain).unwrap();
        assert!(!std::fs::read(&a.path).unwrap().starts_with(blablador_vault::MAGIC));
        let b = Session::open(&a.id).unwrap();
        assert_eq!(b.messages[0].content, "written before the seal");
        assert!(std::fs::read(&a.path).unwrap().starts_with(blablador_vault::MAGIC));
    }

    #[test]
    fn a_log_sealed_under_another_key_is_refused_rather_than_read_empty() {
        use blablador_vault::{seal_line_with, Aes256Gcm, KeyInit};
        // The key first: a sealed log in the sessions folder before the key exists would look like a key this
        // computer has lost, and tests run in parallel.
        vault::seal_line("warm the key");
        let id = format!("foreign-{}", util::random_hex(8));
        std::fs::create_dir_all(dir()).unwrap();
        let path = dir().join(format!("{id}.jsonl"));
        let other = Aes256Gcm::new_from_slice(&[9u8; 32]).unwrap();
        let meta = serde_json::json!({"type": "meta", "cwd": "/tmp/x", "model": "m"}).to_string();
        std::fs::write(&path, format!("{}\n", seal_line_with(&other, &meta).unwrap())).unwrap();
        let error = match Session::open(&id) {
            Ok(_) => panic!("a log another key sealed was opened"),
            Err(e) => e,
        };
        assert!(error.contains("sealed with a key this computer does not have"), "{error}");
        // Still there: refused, not replaced by an empty conversation.
        let mut lines = vault::lines(&path).unwrap();
        assert_eq!(lines.by_ref().count(), 0);
        assert!(lines.problem().unwrap().contains("storageKey"));
    }

    #[test]
    fn a_saved_name_is_sealed_and_still_listed() {
        let cwd = util::test_home().join(util::random_hex(10));
        let mut a = Session::new(&cwd, "m");
        a.push(Message::user("hello"));
        a.rename("a talk about keys").unwrap();
        let name_file = dir().join(format!("{}.name", a.id));
        let raw = std::fs::read(&name_file).unwrap();
        assert!(raw.starts_with(blablador_vault::MAGIC));
        assert!(!raw.windows(4).any(|w| w == b"talk"));
        let listed = Session::list().into_iter().find(|s| s.id == a.id).unwrap();
        assert_eq!(listed.title, "a talk about keys");
    }
}
