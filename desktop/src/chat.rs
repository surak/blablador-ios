//! Writing a reply: the system prompt, knowledge search, then bla's agent engine for the model and tool rounds (see
//! agent.rs). Runs on the tokio runtime and reports to the window through `Events`.

use crate::api::Api;
use crate::effort::Effort;
use crate::knowledge::{self, KnowledgeBase};
use crate::model::{Conversation, Message, MemoryStore, Role, Settings, Step};
use crate::tools;
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What a reply says while the model works, picked at random like a potato would.
pub fn potato_verb() -> String {
    use rand::seq::SliceRandom;
    const VERBS: &[&str] = &["Potatoing", "Spudding", "Mashing", "Tuberising", "Peeling", "Sprouting", "Roasting", "Baking",
        "Frying", "Boiling", "Chipping", "Hash-browning", "Rösti-ing", "Gratinating", "Scalloping",
        "Wedging", "Tater-totting", "Jacketing", "Eye-sprouting", "Earthing up", "Harvesting", "Digging",
        "Gnocchi-ing", "Croquetting", "Latke-ing", "Dauphinoising", "Smashing", "Crisping", "Fermenting",
        "Couch-potatoing", "Hot-potatoing", "Sofa-spudding", "Deep-frying", "Air-frying",
        "Blanching", "Parboiling", "Hasselbacking", "Fondant-ing", "Boulangère-ing", "Duchess-ing",
        "Ricing", "Pommes-friting", "Curly-frying", "Tornado-potatoing", "Knödel-ing",
        "Kartoffelsalat-ing", "Stamppotting", "Colcannoning", "Bubble-and-squeaking", "Aloo-ing",
        "Papas-ing", "Peruna-ing", "Kartoffeling", "Aardappeling", "Maris-Pipering",
        "King-Edwarding", "Yukon-Golding", "Bintje-ing", "Russet-ing", "Chitting", "Hilling up",
        "Trenching", "Lifting", "Curing", "Sacking", "Grating", "Chive-snipping", "Sour-creaming",
        "Spud-gunning", "Mr-Potato-Head-ing"];
    format!("{}…", VERBS.choose(&mut rand::thread_rng()).unwrap_or(&"Potatoing"))
}
use tokio::sync::oneshot;
use uuid::Uuid;


#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Approval {
    Allow,
    AllowForChat,
    /// An MCP server, until the app quits.
    AllowForSession,
    /// An MCP server, from now on.
    AllowAlways,
    Deny,
}

/// What the user is asked to allow.
pub enum Ask {
    Command { command: String, folder: String },
    /// A web address that appears nowhere in a chat that has read outside content.
    Page { url: String },
    /// A change to a file in the workspace (`write` or `edit`).
    File { action: String, path: String, folder: String },
    /// Every tool of an MCP server; `tool` and `arguments` are the call that made it ask.
    Server { id: Uuid, name: String, tool: String, arguments: String },
}

pub enum Event {
    /// The reply as it is now.
    Reply { chat: Uuid, message: Message },
    Done { chat: Uuid, message: Message },
    Approval { chat: Uuid, ask: Ask, reply: oneshot::Sender<Approval> },
    /// The model asks to work in a folder (`work_on_folder`): the folder the user chose, or None for not now.
    FolderOffer { chat: Uuid, reason: String, suggested: Option<PathBuf>, reply: oneshot::Sender<Option<PathBuf>> },
    Title { chat: Uuid, title: String },
    Models(Result<Vec<String>, String>),
    /// The token generator's name for the key (None when it gave none or couldn't be reached).
    UserName(Option<String>),
    EffortWorked { model: String, level: Effort, index: usize },
    MemoriesChanged,
    /// The reply read outside content: its chat locks memory until the user lifts it.
    MemoryLocked { chat: Uuid },
    /// A memory change was refused there because of the lock: the banner to lift it shows from now on.
    MemoryRefused { chat: Uuid },
    KnowledgeProgress { base: Uuid, text: Option<String> },
    KnowledgeAdded { base: Uuid, document: knowledge::Document, model: String },
    /// A picture attached to the next question has been looked at.
    PictureRead { name: String, result: Result<String, String> },
    /// An answer asked aside (/btw) as it is now.
    Aside(crate::aside::Aside),
    /// The aside is answered: its answer, the chat it read, and what it looked up.
    AsideDone { aside: crate::aside::Aside, context: Vec<Value>, steps: Vec<Step> },
    /// Whisper's text of what was dictated.
    Dictated(Result<String, String>),
    /// Whisper's text of a turn while talking (/talk).
    /// What Whisper wrote down; whether the turn overlapped our own voice; whether a request ran when it was heard
    /// (then only a stop counts, even if that request is over by now).
    /// What was heard, whether it overlapped our voice, whether a request ran meanwhile, and the chat it was heard in.
    Heard(Result<String, String>, bool, bool, Option<Uuid>),
    /// The model understood the user is done talking (`end_voice`): talking ends once the answer has been said.
    /// The model ended the spoken conversation in this chat: once its goodbye has been said.
    EndTalk(Uuid, u64),
    /// A Speech reply is ready: play it.
    PlayFile(String),
    Error(String),
}

/// Sends events to the window and wakes it up.
#[derive(Clone)]
pub struct Events {
    pub sender: std::sync::mpsc::Sender<Event>,
    pub context: eframe::egui::Context,
}

impl Events {
    pub fn send(&self, event: Event) {
        let _ = self.sender.send(event);
        self.context.request_repaint();
    }
}

pub struct Turn {
    pub api: Api,
    pub model: String,
    pub effort: Option<Effort>,
    pub candidates: Vec<Map<String, Value>>,
    pub settings: Settings,
    pub chat: Uuid,
    /// The chat's messages up to and including the question.
    pub history: Vec<Message>,
    /// Earlier chats, for search_chats.
    pub other_chats: Vec<Conversation>,
    pub knowledge: Vec<KnowledgeBase>,
    pub memory: Arc<Mutex<MemoryStore>>,
    pub commands_allowed: bool,
    pub mcp: crate::mcp::Library,
    pub needs_title: bool,
    /// A disappearing chat: no title is asked for and nothing is learned from it.
    pub ephemeral: bool,
    /// The chat read outside content before: memory changes stay refused in it until the user unlocks them.
    pub memory_locked: bool,
    /// Questions asked aside (/btw) while a reply is being written, by chat: the reply is told each round, so
    /// it doesn't answer them itself or wander off.
    pub aside_questions: Arc<Mutex<HashMap<Uuid, Vec<String>>>>,
    /// The user is talking (/talk): the answer is written to be heard.
    pub spoken: bool,
    /// Which Talk session asked it: a goodbye ends that one, never one started after it.
    pub talk: u64,
    pub reply: Message,
}

/// `<think>…</think>` at the start of a reply, as some models send their thinking.
pub fn split_thinking(text: &str) -> (String, String) {
    let trimmed = text.trim_start();
    let Some(body) = trimmed.strip_prefix("<think>") else { return (String::new(), text.to_string()) };
    match body.find("</think>") {
        Some(end) => (body[..end].to_string(), body[end + 8..].trim().to_string()),
        None => (body.to_string(), String::new()),
    }
}

pub fn joined(earlier: &str, new: &str) -> String {
    if earlier.is_empty() { new.to_string() } else if new.is_empty() { earlier.to_string() } else { format!("{earlier}\n\n{new}") }
}

pub fn wire(message: &Message) -> Value {
    let role = if message.role == Role::User { "user" } else { "assistant" };
    let mut content = message.content.clone();
    for file in &message.attachments {
        content += &format!("\n\n[Attached file: {}]\n```\n{}\n```", file.name, file.text);
    }
    // What a reply made is not text; the model is told it is there, so a follow-up ("make it bluer") makes sense.
    let made = [(message.images.len(), "picture"), (message.videos.len(), "video"), (message.audio.len(), "spoken audio")];
    for (count, what) in made {
        if count > 0 && message.role == Role::Assistant {
            let line = if count == 1 { format!("[Made a {what}, shown to the user.]") } else { format!("[Made {count} {what}s, shown to the user.]") };
            content = if content.is_empty() { line } else { format!("{content}\n\n{line}") };
        }
    }
    json!({ "role": role, "content": content })
}

pub async fn run(mut turn: Turn, events: Events) {
    let mut reply = turn.reply.clone();
    let started = Instant::now();
    let outcome = write_reply(&mut turn, &mut reply, &events).await;
    if reply.first_token_secs.is_some() {
        reply.total_secs = Some(started.elapsed().as_secs_f64());
    }
    reply.status = None;
    match &outcome {
        Err(error) => reply.error = Some(format!("{error:#}")),
        Ok(_) if reply.content.trim().is_empty() && reply.steps.is_empty() => reply.error = Some("The model sent an empty answer.".into()),
        _ => {}
    }
    events.send(Event::Done { chat: turn.chat, message: reply.clone() });

    let question = turn.history.last().map(|m| m.content.clone()).unwrap_or_default();
    let helper = turn.api.helper_model(&turn.model);
    let read_outside = turn.memory_locked || outcome.as_ref().map_or(true, |outside| *outside);
    if read_outside && !turn.ephemeral {
        events.send(Event::MemoryLocked { chat: turn.chat });
    }
    if turn.needs_title && !turn.ephemeral && !question.trim().is_empty() {
        // A refusal or an answer instead of a title leaves the chat with its first words.
        if let Ok(answer) = turn.api.complete(&helper, blablador_models::title::SYSTEM, &blablador_models::title::prompt(&question)).await {
            if let Some(title) = blablador_models::title::clean(&split_thinking(&answer).1) {
                events.send(Event::Title { chat: turn.chat, title });
            }
        }
    }
    // Facts from a reply that read outside content are learned from the user's own words only.
    if turn.settings.learn && turn.settings.memory && !turn.ephemeral && reply.error.is_none() {
        let exchange = if read_outside { format!("User: {question}") } else { format!("User: {question}\n\nAssistant: {}", reply.content) };
        learn(&turn.api, &helper, &exchange, &turn.memory, &events).await;
    }
}

/// Asks the helper model which lasting facts about the user the exchange holds, and saves them.
async fn learn(api: &Api, model: &str, exchange: &str, memory: &Arc<Mutex<MemoryStore>>, events: &Events) {
    let known: Vec<String> = { let mut m = memory.lock().unwrap(); m.refresh(); m }.memories.iter().map(|m| format!("- {}", m.text)).collect();
    let system = format!(
        "You pick out lasting facts about the user (name, job, preferences, ongoing projects) from a chat exchange. Answer with a JSON array of short third-person sentences, or [] when there is nothing new. Never include passwords, keys or other secrets, and skip what is already known:\n{}",
        known.join("\n")
    );
    let Ok(answer) = api.complete(model, &system, exchange).await else { return };
    let answer = split_thinking(&answer).1;
    let (Some(start), Some(end)) = (answer.find('['), answer.rfind(']')) else { return };
    let Ok(facts) = serde_json::from_str::<Vec<String>>(&answer[start..=end.max(start)]) else { return };
    let mut store = memory.lock().unwrap();
    if facts.iter().take(5).fold(false, |added, fact| store.add(fact) || added) {
        events.send(Event::MemoriesChanged);
    }
}

/// Writes the reply on bla's agent engine (see agent.rs); returns whether it read outside content (web pages, files,
/// command output, a server's answer).
async fn write_reply(turn: &mut Turn, reply: &mut Message, events: &Events) -> Result<bool> {
    let chat = turn.chat;
    let question = turn.history.last().map(|m| m.content.clone()).unwrap_or_default();
    let mut outside = turn.memory_locked || turn.history.last().is_some_and(|m| !m.attachments.is_empty());

    let mut system = format!(
        "You are Blablador, a helpful assistant from Forschungszentrum Jülich. Today is {}. Answer in the user's language and use Markdown.",
        chrono::Local::now().format("%A, %-d %B %Y")
    );
    if !turn.settings.instructions.trim().is_empty() {
        system += &format!("\n\nThe user's instructions:\n{}", turn.settings.instructions.trim());
    }
    if turn.settings.web_search {
        system += tools::WEB_PROMPT;
    }
    // Drawing is Blablador's own image model, so only there.
    let draws = turn.api.is_blablador();
    if draws {
        system += tools::IMAGE_PROMPT;
    }
    if turn.spoken {
        system += &format!("\n\n{}", crate::audio::SPOKEN_PROMPT);
    }
    if turn.settings.memory {
        system += &format!("\n\n{}", {
            let mut memory = turn.memory.lock().unwrap();
            memory.refresh();
            memory.system_prompt(&question)
        });
    }
    // Agent mode: a workspace and commands turned on.
    let workspace = turn.settings.workspace.clone().map(PathBuf::from).filter(|f| f.is_dir() && turn.settings.commands);
    if let Some(folder) = &workspace {
        system += &crate::agent::workspace_prompt(folder);
    } else {
        system += &format!("\n\n{}", crate::agent::NO_FOLDER_PROMPT);
    }
    if let Some(rules) = blablador_engine::prompt::family_guidance(&turn.model) {
        system += &format!("\n\n{rules}");
    }
    if !turn.knowledge.is_empty() {
        reply.status = Some("Searching knowledge…".into());
        events.send(Event::Reply { chat, message: reply.clone() });
        match knowledge::search(&turn.api, &question, &turn.knowledge).await {
            Ok(citations) if !citations.is_empty() => {
                system += &format!("\n\n{}", knowledge::context(&citations));
                reply.citations = citations;
                outside = true;
            }
            Ok(_) => {}
            Err(error) => events.send(Event::Error(format!("Knowledge search failed: {error:#}"))),
        }
    }

    // What earlier replies read, as bla judges it: see blablador_models::outside.
    let mut seen = blablador_models::outside::Seen::default();
    for m in &turn.history {
        seen.read |= !m.attachments.is_empty() || !m.citations.is_empty();
        if m.role == Role::User {
            seen.user(&m.content);
        }
        for step in &m.steps {
            seen.call(&step.tool, &step.arguments);
            seen.result(&step.tool, &step.arguments, &step.result);
        }
    }
    seen.read |= !reply.citations.is_empty();

    let connected = turn.mcp.available().await;
    if !connected.is_empty() {
        system += crate::mcp::PROMPT;
    }
    let handle = tokio::runtime::Handle::current();
    let shared = Arc::new(Mutex::new(reply.clone()));
    let tool_list = crate::agent::app_tools(
        &handle,
        &turn.api,
        &turn.settings,
        draws,
        &turn.memory,
        std::mem::take(&mut turn.other_chats),
        &connected,
        &turn.mcp,
        workspace.as_ref(),
        &shared,
        &question,
        events,
    );
    let mut schemas = crate::agent::schemas(&tool_list, turn.spoken);
    if workspace.is_none() {
        // Outside agent mode the model may ask for a folder; only the user's answer switches the chat.
        schemas.push(crate::agent::work_tool_schema());
    }

    let cancel = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(Mutex::new(None));
    let candidates = if turn.effort.is_some() { turn.candidates.clone() } else { Vec::new() };
    let transport = crate::agent::DesktopTransport { api: turn.api.clone(), handle: handle.clone(), candidates, accepted: accepted.clone(), cancel: cancel.clone() };
    // The effort's own fields are the transport's (see effort.rs); the engine still hears the level, for the sampling.
    let provider: Arc<dyn blablador_engine::llm::Provider> =
        Arc::new(blablador_engine::openai::OpenAi::new(Box::new(transport)).with_sampling(turn.settings.sampling.clone()).with_learned(crate::agent::learned(&turn.api.endpoint)).without_effort_fields());
    let mut messages = crate::agent::history(&turn.history);
    if messages.is_empty() {
        messages.push(blablador_engine::llm::Message::user(question.clone()));
    }
    let mut seat = crate::agent::Seat {
        chat,
        events: events.clone(),
        reply: shared.clone(),
        messages,
        tools: tool_list,
        cwd: workspace.clone().unwrap_or_else(std::env::temp_dir),
        workspace,
        ask_mode: turn.settings.ask_mode.clone(),
        commands_allowed: turn.commands_allowed,
        seen,
        outside,
        mcp: turn.mcp.clone(),
        connected,
        spoken: turn.spoken,
        talk: turn.talk,
        aside_questions: turn.aside_questions.clone(),
        provider: provider.clone(),
        model: turn.model.clone(),
        measured: None,
        out_tokens: 0,
        streaming_secs: 0.0,
        gave_up_at: 0,
        last_folder: turn.settings.workspace.clone().or_else(|| turn.settings.last_workspace.clone()).map(PathBuf::from),
        switched: None,
    };
    let mut screen = crate::agent::Screen::new(chat, events.clone(), shared.clone(), cancel.clone());
    let model = turn.model.clone();
    let effort = turn.effort.map(|e| e.raw());
    // Stopping the reply drops this future: the engine on its thread is told to stop too.
    struct StopOnDrop(Arc<AtomicBool>);
    impl Drop for StopOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let _stop = StopOnDrop(cancel.clone());
    let (result, seat) = tokio::task::spawn_blocking(move || {
        let settings = blablador_engine::turn::Turn {
            provider: provider.as_ref(),
            model: &model,
            system: &system,
            effort,
            schemas: &schemas,
            budget: blablador_engine::turn::MAX_STEPS,
            max_continuations: blablador_engine::turn::MAX_CONTINUATIONS,
            cancel: &cancel,
        };
        let result = blablador_engine::turn::run(&settings, &mut seat, &mut screen);
        (result, seat)
    })
    .await?;
    let mut done = shared.lock().unwrap().clone();
    done.status = None;
    *reply = done;
    turn.commands_allowed = seat.commands_allowed;
    if let (Some(level), Some(index)) = (turn.effort, *accepted.lock().unwrap()) {
        if index > 0 {
            events.send(Event::EffortWorked { model: turn.model.clone(), level, index });
            // The accepted way goes first from now on.
            let accepted = turn.candidates.remove(index);
            turn.candidates.insert(0, accepted);
        }
    }
    result.map_err(|e| anyhow::anyhow!(e))?;
    Ok(seat.outside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StepState;

    #[test]
    fn splits_thinking() {
        assert_eq!(split_thinking("<think>hm</think>\n\nYes"), ("hm".into(), "Yes".into()));
        assert_eq!(split_thinking("<think>still"), ("still".into(), String::new()));
        assert_eq!(split_thinking("Plain"), (String::new(), "Plain".into()));
    }

    /// A made-up model: answers each request with the next of `replies`, either the stream's chunks or an HTTP
    /// status. Returns its address and, once every reply is sent, the requests it got.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn fake_model(replies: Vec<Result<Vec<Value>, u16>>) -> (String, std::thread::JoinHandle<Vec<Value>>) {
        use std::io::{BufRead, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let model = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() <= 2 {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                asked.push(serde_json::from_slice::<Value>(&body).unwrap());
                match reply {
                    Ok(chunks) => {
                        let text: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect::<String>() + "data: [DONE]\n\n";
                        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).unwrap();
                    }
                    Err(status) => {
                        write!(stream, "HTTP/1.1 {status} Bad Request\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
                    }
                }
            }
            asked
        });
        (endpoint, model)
    }

    /// One stream chunk with this delta.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn chunk(delta: Value) -> Value {
        json!({ "choices": [{ "delta": delta }] })
    }

    fn finish(reason: &str) -> Value {
        json!({ "choices": [{ "delta": {}, "finish_reason": reason }] })
    }

    /// Runs a turn against the made-up model, giving the next of `answers` to each question; returns the finished
    /// reply, every event, and how many questions were asked.
    async fn answered(turn: Turn, answers: Vec<Approval>) -> (Message, Vec<Event>, usize) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let user = std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            let (mut asked, mut seen) = (0, Vec::new());
            while let Ok(event) = receiver.recv() {
                match event {
                    Event::Approval { reply, .. } => {
                        asked += 1;
                        let _ = reply.send(answers.next().expect("asked too often"));
                    }
                    other => seen.push(other),
                }
            }
            (seen, asked)
        });
        run(turn, Events { sender, context: Default::default() }).await;
        let (events, asked) = user.join().unwrap();
        let done = events.iter().find_map(|e| if let Event::Done { message, .. } = e { Some(message.clone()) } else { None }).unwrap();
        (done, events, asked)
    }

    async fn finished(turn: Turn) -> Message {
        answered(turn, vec![]).await.0
    }

    fn last_content(request: &Value) -> String {
        request["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap_or_default().to_string()
    }

    /// A reply cut off at the length limit is continued, its text kept; a call cut off half-way never runs (#195).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_reply_cut_off_for_length_goes_on() {
        let cut = |delta: Value| Ok(vec![chunk(delta), finish("length")]);
        let half_call = json!({ "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "x__echo", "arguments": "{\"a\": \"" } }] });
        let (endpoint, model) = fake_model(vec![cut(json!({ "content": "The first half, " })), cut(half_call), Ok(vec![chunk(json!({ "content": "the second half." }))])]);
        let done = finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await;
        assert_eq!(done.content, "The first half, the second half.");
        assert!(done.steps.is_empty(), "the half-written call never ran");
        let asked = model.join().unwrap();
        assert_eq!(last_content(&asked[1]), blablador_engine::turn::CUT_TEXT);
        assert!(last_content(&asked[2]).starts_with(blablador_engine::turn::CUT_CALLS));
    }

    /// A reply still cut off after every continuation says so once it is done: the engine's last notice was a status
    /// line that disappeared with the reply's spinner, so the user saw a text ending mid-sentence and nothing else.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_reply_cut_off_for_good_says_so() {
        let cut = || Ok(vec![chunk(json!({ "content": "More, " })), finish("length")]);
        let (endpoint, model) = fake_model(vec![cut(); blablador_engine::turn::MAX_CONTINUATIONS + 1]);
        let done = finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await;
        model.join().unwrap();
        assert!(done.content.starts_with("More, "));
        assert_eq!(done.notice.as_deref(), Some("The reply was cut off at the model's output limit."));
        assert!(done.error.is_none(), "the text is kept for the next question");
    }

    /// An empty reply is nudged once, then the turn ends with the usual error (#195).
    #[cfg(unix)]
    #[tokio::test]
    async fn an_empty_reply_is_nudged_once() {
        let thinking_only = || Ok(vec![chunk(json!({ "reasoning_content": "Hm." }))]);
        let (endpoint, model) = fake_model(vec![thinking_only(), Ok(vec![chunk(json!({ "content": "Here." }))]), thinking_only(), thinking_only()]);
        let api = Api::new(&endpoint, "k", 1);
        assert_eq!(finished(test_turn(api.clone(), echo_library())).await.content, "Here.");
        assert!(finished(test_turn(api, echo_library())).await.error.is_some());
        let asked = model.join().unwrap();
        assert!(last_content(&asked[1]).ends_with(blablador_engine::turn::EMPTY_REPLY));
        assert_eq!(asked.len(), 4);
    }

    /// A call the server left in the text runs like a real one (#197).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_call_written_as_text_runs() {
        let written = chunk(json!({ "content": "<tool_call>{\"name\": \"x__echo\", \"arguments\": {}}</tool_call>" }));
        let (endpoint, model) = fake_model(vec![Ok(vec![written]), Ok(vec![chunk(json!({ "content": "All done" }))])]);
        let done = finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await;
        assert_eq!((done.content.as_str(), done.steps.len()), ("All done", 1));
        let asked = model.join().unwrap();
        let messages = asked[1]["messages"].as_array().unwrap();
        assert_eq!(messages.last().unwrap()["role"], "tool");
        assert_eq!(messages[messages.len() - 2]["tool_calls"][0]["function"]["name"], "x__echo");
    }

    #[cfg(unix)]
    fn echo_call() -> Value {
        chunk(json!({ "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "x__echo", "arguments": "{}" } }] }))
    }

    #[cfg(unix)]
    fn echo_library() -> crate::mcp::Library {
        crate::mcp::Library::with(vec![crate::mcp::Server { name: "x".into(), command: crate::mcp::tests::FAKE.into(), always_allow: true, ..Default::default() }])
    }

    /// A whole reply against a made-up model that calls the server's tool, then answers.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_reply_uses_a_connected_tool() {
        let (endpoint, model) = fake_model(vec![Ok(vec![echo_call()]), Ok(vec![chunk(json!({ "content": "All done" }))])]);
        let (done, events, _) = answered(test_turn(Api::new(&endpoint, "k", 1), echo_library()), vec![]).await;
        assert_eq!((done.content.as_str(), done.error.as_deref()), ("All done", None));
        assert_eq!((done.steps[0].tool.as_str(), done.steps[0].state), ("x__echo", StepState::Done));
        assert!(events.iter().any(|e| matches!(e, Event::MemoryLocked { .. })), "what a server says is outside content");
        let asked = model.join().unwrap();
        assert!(asked[0]["messages"][0]["content"].as_str().unwrap().ends_with(crate::mcp::PROMPT));
        // Outside agent mode the model is told to ask for a folder rather than promise to copy a file.
        assert!(asked[0]["messages"][0]["content"].as_str().unwrap().contains(crate::agent::NO_FOLDER_PROMPT));
        assert!(asked[0]["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "x__echo"));
        assert_eq!(last_content(&asked[1]), "key=[]");
    }

    /// A server's first call asks for the whole server; a no is asked again next time, then never again (#mcp).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_is_allowed_once_for_all_its_calls() {
        let library = crate::mcp::Library::with(vec![crate::mcp::Server { name: "x".into(), command: crate::mcp::tests::FAKE.into(), ..Default::default() }]);
        let answer = || Ok(vec![chunk(json!({ "content": "All done" }))]);
        let (endpoint, _model) = fake_model(vec![Ok(vec![echo_call()]), answer(), Ok(vec![echo_call()]), Ok(vec![echo_call()]), answer(), Ok(vec![echo_call()]), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        let (done, _, asked) = answered(test_turn(api.clone(), library.clone()), vec![Approval::Deny]).await;
        assert_eq!((done.steps[0].state, asked), (StepState::Denied, 1));
        let (done, _, asked) = answered(test_turn(api.clone(), library.clone()), vec![Approval::AllowForSession]).await;
        assert_eq!((done.steps.iter().map(|s| s.state).collect::<Vec<_>>(), asked), (vec![StepState::Done; 2], 1));
        assert_eq!(answered(test_turn(api, library), vec![]).await.2, 0);
    }

    /// A thinking model gets its reasoning back with its tool call (#187).
    #[cfg(unix)]
    #[tokio::test]
    async fn reasoning_goes_back_with_the_tool_call() {
        let think = chunk(json!({ "reasoning_content": "Echo first, then answer." }));
        let (endpoint, model) = fake_model(vec![Ok(vec![think, echo_call()]), Ok(vec![chunk(json!({ "content": "All done" }))])]);
        let done = finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await;
        assert_eq!(done.content, "All done");
        let asked = model.join().unwrap();
        let call = &asked[1]["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").unwrap();
        assert_eq!(call["reasoning_content"], "Echo first, then answer.");
        assert_eq!(call["reasoning"], "Echo first, then answer.");
    }

    /// A server that refuses the reasoning gets the same request again without it, and never again (#187).
    #[cfg(unix)]
    #[tokio::test]
    async fn reasoning_is_dropped_for_a_server_that_refuses_it() {
        let think = chunk(json!({ "reasoning": "Echo it." }));
        let answer = || Ok(vec![chunk(json!({ "content": "All done" }))]);
        let (endpoint, model) = fake_model(vec![Ok(vec![think.clone(), echo_call()]), Err(400), answer(), Ok(vec![think, echo_call()]), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        assert_eq!(finished(test_turn(api.clone(), echo_library())).await.content, "All done");
        assert_eq!(finished(test_turn(api, echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        let assistant = |request: &Value| request["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").cloned().unwrap();
        assert!(assistant(&asked[1]).get("reasoning").is_some());
        assert!(assistant(&asked[2]).get("reasoning").is_none() && assistant(&asked[2]).get("reasoning_content").is_none());
        assert!(assistant(&asked[4]).get("reasoning").is_none(), "learned for the endpoint's model");
    }

    /// A 400 for something else: the request without reasoning fails too, and reasoning stays on.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_unrelated_400_keeps_reasoning() {
        let think = chunk(json!({ "reasoning": "Echo it." }));
        let answer = || Ok(vec![chunk(json!({ "content": "All done" }))]);
        // With reasoning, without, without the optional fields, then without stream_options with and without it.
        let mut replies = vec![Ok(vec![think.clone(), echo_call()])];
        replies.extend((0..5).map(|_| Err(400)));
        replies.extend([Ok(vec![think, echo_call()]), answer()]);
        let (endpoint, model) = fake_model(replies);
        let api = Api::new(&endpoint, "k", 1);
        assert!(finished(test_turn(api.clone(), echo_library())).await.error.is_some());
        assert_eq!(finished(test_turn(api, echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        let assistant = asked[7]["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").cloned().unwrap();
        assert_eq!(assistant["reasoning"], "Echo it.");
    }

    /// Recommended sampling per family unless the user chose; the effort's own fields are tried in turn (#199).
    #[cfg(unix)]
    #[tokio::test]
    async fn requests_carry_the_family_sampling_and_the_effort_fields() {
        let answer = || Ok(vec![chunk(json!({ "content": "Hi" }))]);
        let (endpoint, model) = fake_model(vec![answer(), Err(400), answer(), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        let mut turn = test_turn(api.clone(), crate::mcp::Library::with(vec![]));
        turn.model = "Qwen3-32B".into();
        finished(turn).await;
        let mut turn = test_turn(api.clone(), crate::mcp::Library::with(vec![]));
        turn.model = "Qwen3-32B".into();
        turn.effort = Some(Effort::Off);
        turn.candidates = vec![json!({"reasoning_effort": "none"}).as_object().unwrap().clone(), json!({"temperature": 0.1}).as_object().unwrap().clone()];
        let (sender, receiver) = std::sync::mpsc::channel();
        run(turn, Events { sender, context: Default::default() }).await;
        assert!(receiver.try_iter().any(|e| matches!(e, Event::EffortWorked { index: 1, .. })), "the second way was the one taken");
        let mut turn = test_turn(api, crate::mcp::Library::with(vec![]));
        turn.settings.sampling = json!({"temperature": 0.2});
        finished(turn).await;
        let asked = model.join().unwrap();
        assert_eq!((asked[0]["temperature"].as_f64(), asked[0]["top_p"].as_f64()), (Some(0.6), Some(0.95)));
        assert_eq!((asked[1]["reasoning_effort"].as_str(), asked[1]["temperature"].as_f64()), (Some("none"), Some(0.7)));
        assert!(asked[1].get("chat_template_kwargs").is_none(), "the engine leaves the effort to the app");
        assert_eq!(asked[2]["temperature"], 0.1, "a candidate's own value wins");
        assert_eq!(asked[3]["temperature"], 0.2, "the user's choice");
    }

    /// Agent mode: the model reads a file in the workspace, edits it and answers; a path out of the workspace is refused.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_agent_turn_reads_and_edits_in_the_workspace() {
        let folder = std::env::temp_dir().join(format!("blablador-agent-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notes.txt"), "colour: red\n").unwrap();
        let call = |id: &str, name: &str, args: Value| chunk(json!({ "tool_calls": [{ "index": 0, "id": id, "function": { "name": name, "arguments": args.to_string() } }] }));
        let (endpoint, model) = fake_model(vec![
            Ok(vec![call("1", "read", json!({"path": "notes.txt"}))]),
            Ok(vec![call("2", "read", json!({"path": "/etc/hosts"}))]),
            Ok(vec![call("3", "edit", json!({"path": "notes.txt", "old_text": "red", "new_text": "blue"}))]),
            Ok(vec![call("4", "bash", json!({"command": "cat notes.txt"}))]),
            Ok(vec![chunk(json!({ "content": "Changed it to blue." }))]),
        ]);
        let mut turn = test_turn(Api::new(&endpoint, "k", 1), crate::mcp::Library::with(vec![]));
        turn.settings.workspace = Some(folder.display().to_string());
        turn.settings.commands = true;
        let (done, events, asked) = answered(turn, vec![]).await;
        assert_eq!(done.content, "Changed it to blue.");
        assert_eq!(asked, 0, "default mode: reading, editing in the workspace and looking need no question");
        let states: Vec<(&str, StepState)> = done.steps.iter().map(|s| (s.tool.as_str(), s.state)).collect();
        assert_eq!(states, [("read", StepState::Done), ("read", StepState::Denied), ("edit", StepState::Done), ("bash", StepState::Done)]);
        assert_eq!(std::fs::read_to_string(folder.join("notes.txt")).unwrap(), "colour: blue\n");
        assert!(events.iter().any(|e| matches!(e, Event::MemoryLocked { .. })), "the workspace's files are outside content");
        let requests = model.join().unwrap();
        assert!(requests[0]["messages"][0]["content"].as_str().unwrap().contains(&folder.display().to_string()));
        assert!(last_content(&requests[2]).contains("outside the workspace"));
        assert!(last_content(&requests[4]).contains("colour: blue"));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A reply whose folder question (`work_on_folder`) gets `answer`; returns the reply and the offers made.
    async fn offered(turn: Turn, answer: Option<PathBuf>) -> (Message, Vec<(String, Option<PathBuf>)>) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let user = std::thread::spawn(move || {
            let (mut offers, mut done) = (Vec::new(), None);
            while let Ok(event) = receiver.recv() {
                match event {
                    Event::FolderOffer { reason, suggested, reply, .. } => {
                        offers.push((reason, suggested));
                        let _ = reply.send(answer.clone());
                    }
                    Event::Done { message, .. } => done = Some(message),
                    _ => {}
                }
            }
            (done.unwrap(), offers)
        });
        run(turn, Events { sender, context: Default::default() }).await;
        user.join().unwrap()
    }

    fn tool_names(request: &Value) -> Vec<String> {
        request["tools"].as_array().map(|t| t.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect()).unwrap_or_default()
    }

    fn ask_for_folder() -> Value {
        chunk(json!({ "tool_calls": [{ "index": 0, "id": "w1", "function": { "name": "work_on_folder", "arguments": json!({"reason": "Read your notes"}).to_string() } }] }))
    }

    /// work_on_folder is offered in a normal chat only, never in agent mode (#277).
    #[cfg(unix)]
    #[tokio::test]
    async fn the_folder_tool_is_offered_only_outside_agent_mode() {
        let folder = std::env::temp_dir().join(format!("blablador-offer-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let answer = || Ok(vec![chunk(json!({ "content": "Hi" }))]);
        let (endpoint, model) = fake_model(vec![answer(), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        finished(test_turn(api.clone(), crate::mcp::Library::with(vec![]))).await;
        let mut agent = test_turn(api, crate::mcp::Library::with(vec![]));
        agent.settings.workspace = Some(folder.display().to_string());
        agent.settings.commands = true;
        finished(agent).await;
        let asked = model.join().unwrap();
        assert!(tool_names(&asked[0]).contains(&"work_on_folder".into()));
        assert!(!tool_names(&asked[0]).contains(&"bash".into()));
        assert!(!tool_names(&asked[1]).contains(&"work_on_folder".into()));
        assert!(tool_names(&asked[1]).contains(&"bash".into()));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Without the user's yes nothing changes, and the model is told to answer without files (#277).
    #[cfg(unix)]
    #[tokio::test]
    async fn not_now_leaves_the_chat_as_it_was() {
        let (endpoint, model) = fake_model(vec![Ok(vec![ask_for_folder()]), Ok(vec![chunk(json!({ "content": "Without files, then." }))])]);
        let (done, offers) = offered(test_turn(Api::new(&endpoint, "k", 1), crate::mcp::Library::with(vec![])), None).await;
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].0, "Read your notes");
        assert_eq!(done.content, "Without files, then.");
        assert_eq!((done.steps[0].tool.as_str(), done.steps[0].state), ("work_on_folder", StepState::Denied));
        let asked = model.join().unwrap();
        assert_eq!(last_content(&asked[1]), crate::agent::WORK_DECLINED);
        assert!(!tool_names(&asked[1]).iter().any(|t| t == "bash" || t == "read"), "no agent tools without a yes");
    }

    /// After a yes the same turn goes on in agent mode, in the chosen folder (#277).
    #[cfg(unix)]
    #[tokio::test]
    async fn yes_carries_the_turn_on_in_agent_mode() {
        let folder = std::env::temp_dir().join(format!("blablador-yes-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notes.txt"), "colour: red\n").unwrap();
        let read = chunk(json!({ "tool_calls": [{ "index": 0, "id": "r1", "function": { "name": "read", "arguments": json!({"path": "notes.txt"}).to_string() } }] }));
        let (endpoint, model) = fake_model(vec![Ok(vec![ask_for_folder()]), Ok(vec![read]), Ok(vec![chunk(json!({ "content": "Red." }))])]);
        let mut turn = test_turn(Api::new(&endpoint, "k", 1), crate::mcp::Library::with(vec![]));
        turn.settings.last_workspace = Some(folder.display().to_string());
        let (done, offers) = offered(turn, Some(folder.clone())).await;
        assert_eq!(offers[0].1.as_deref(), Some(folder.as_path()), "the last agent folder is suggested");
        assert_eq!(done.content, "Red.");
        let states: Vec<(&str, StepState)> = done.steps.iter().map(|s| (s.tool.as_str(), s.state)).collect();
        assert_eq!(states, [("work_on_folder", StepState::Done), ("read", StepState::Done)]);
        let asked = model.join().unwrap();
        assert_eq!(asked.len(), 3, "one turn, no new question");
        assert!(last_content(&asked[1]).starts_with(&crate::agent::work_accepted(&folder)));
        assert!(tool_names(&asked[1]).contains(&"bash".into()));
        assert!(!tool_names(&asked[1]).contains(&"work_on_folder".into()));
        assert!(last_content(&asked[2]).contains("colour: red"));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_suggested_folder_must_exist() {
        let folder = std::env::temp_dir();
        assert_eq!(crate::agent::folder_suggestion(Some(folder.to_str().unwrap()), None), Some(folder.clone()));
        assert_eq!(crate::agent::folder_suggestion(Some("/no/such/folder"), None), None);
        assert_eq!(crate::agent::folder_suggestion(Some("/no/such/folder"), Some(&folder)), Some(folder.clone()));
        assert_eq!(crate::agent::folder_suggestion(Some("relative"), None), None);
    }

    /// Earlier answers go back with the tool steps they took.
    #[test]
    fn history_keeps_the_tool_steps() {
        let mut answer = Message::new(Role::Assistant, "It says hi.");
        answer.steps.push(Step { id: Uuid::new_v4(), tool: "read".into(), arguments: "{\"path\":\"a\"}".into(), result: "hi".into(), state: StepState::Done });
        let history = crate::agent::history(&[Message::new(Role::User, "Read a"), answer, Message::new(Role::User, "And?")]);
        let roles: Vec<&str> = history.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "assistant", "user"]);
        assert_eq!((history[1].tool_calls[0].name.as_str(), history[2].content.as_str()), ("read", "hi"));
    }

    fn test_turn(api: Api, mcp: crate::mcp::Library) -> Turn {
        Turn {
            api,
            model: "m".into(),
            effort: None,
            candidates: vec![],
            settings: Settings { memory: false, ..Default::default() },
            chat: Uuid::new_v4(),
            history: vec![Message::new(Role::User, "Echo, please")],
            other_chats: vec![],
            knowledge: vec![],
            memory: Default::default(),
            commands_allowed: false,
            mcp,
            needs_title: false,
            ephemeral: false,
            memory_locked: false,
            aside_questions: Default::default(),
            spoken: false,
            talk: 0,
            reply: Message::new(Role::Assistant, ""),
        }
    }

    /// The permission rules, call by call: after outside content a command that changes something, an address nobody
    /// wrote and a file change ask; "Allow for this chat" covers changes and never what can't be undone; the file tools
    /// never leave the workspace, not even through a link.
    #[cfg(unix)]
    #[test]
    fn outside_content_makes_the_next_calls_ask() {
        use blablador_engine::tool::Decision;
        use blablador_engine::turn::Harness;
        let folder = std::env::temp_dir().join(format!("blablador-rules-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink("/etc", folder.join("out")).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let events = Events { sender, context: Default::default() };
        let reply = Arc::new(Mutex::new(Message::new(Role::Assistant, "")));
        let settings = Settings { memory: false, web_search: true, ..Default::default() };
        let tools = crate::agent::app_tools(runtime.handle(), &Api::new("http://127.0.0.1:9", "k", 1), &settings, false, &Default::default(), vec![], &[], &crate::mcp::Library::with(vec![]), Some(&folder), &reply, "", &events);
        let provider: Arc<dyn blablador_engine::llm::Provider> = Arc::new(blablador_engine::openai::OpenAi::new(Box::new(crate::agent::DesktopTransport {
            api: Api::new("http://127.0.0.1:9", "k", 1),
            handle: runtime.handle().clone(),
            candidates: vec![],
            accepted: Default::default(),
            cancel: Default::default(),
        })));
        let mut seat = crate::agent::Seat {
            chat: Uuid::new_v4(),
            events,
            reply,
            messages: vec![],
            tools,
            cwd: folder.clone(),
            workspace: Some(folder.clone()),
            ask_mode: "default".into(),
            commands_allowed: false,
            seen: Default::default(),
            outside: false,
            mcp: crate::mcp::Library::with(vec![]),
            connected: vec![],
            spoken: false,
            talk: 0,
            aside_questions: Default::default(),
            provider,
            model: "m".into(),
            measured: None,
            out_tokens: 0,
            streaming_secs: 0.0,
            gave_up_at: 0,
            last_folder: None,
            switched: None,
        };
        let answers = std::thread::spawn(move || {
            let mut asked = Vec::new();
            let mut answers = [Approval::Deny, Approval::Allow, Approval::AllowForChat, Approval::Deny].into_iter();
            for event in receiver {
                if let Event::Approval { reply, ask, .. } = event {
                    asked.push(match ask {
                        Ask::Command { command, .. } => command,
                        Ask::Page { url } => url,
                        Ask::File { path, .. } => path,
                        Ask::Server { name, .. } => name,
                    });
                    let _ = reply.send(answers.next().unwrap());
                }
            }
            asked
        });
        let tool = |name: &str| seat.tools.iter().find(|t| t.name() == name).unwrap().clone();
        let (bash, page, read, write) = (tool("bash"), tool("read_page"), tool("read"), tool("write"));
        let decide = |seat: &mut crate::agent::Seat, t: &Arc<dyn blablador_engine::tool::Tool>, args: Value| seat.pre_tool(t.as_ref(), &mut args.clone());
        let make = json!({"command": "mkdir -p made"});
        let remove = json!({"command": "rm -r made"});
        assert_eq!(decide(&mut seat, &bash, make.clone()), Decision::Allow);
        assert_eq!(decide(&mut seat, &write, json!({"path": "a.txt"})), Decision::Allow, "default mode: changes in the workspace");
        assert!(matches!(decide(&mut seat, &read, json!({"path": "out/hosts"})), Decision::Deny(_)), "a link out of the workspace");
        assert!(matches!(decide(&mut seat, &read, json!({"path": "../x"})), Decision::Deny(_)));
        seat.seen.call("web_search", "{}");
        let mut screen = Vec::<String>::new();
        struct Nobody<'a>(&'a mut Vec<String>);
        impl blablador_engine::turn::Events for Nobody<'_> {
            fn text(&mut self, _: &str) {}
            fn thinking(&mut self, _: &str) {}
            fn end_reply(&mut self) {}
            fn tool_start(&mut self, _: &str, _: &str) {}
            fn tool_end(&mut self, _: &str, _: &blablador_engine::tool::ToolOutput) {}
            fn approve(&mut self, _: &str, _: &str, _: &str) -> blablador_engine::turn::Approval {
                blablador_engine::turn::Approval::No
            }
            fn notice(&mut self, text: &str) {
                self.0.push(text.into());
            }
        }
        let mut ui = Nobody(&mut screen);
        assert!(matches!(decide(&mut seat, &bash, make.clone()), Decision::Ask(_)));
        assert!(!seat.ask(bash.as_ref(), &make, "", &mut ui), "declined");
        let url = json!({"url": "https://example.org/?q=secret"});
        assert!(matches!(decide(&mut seat, &page, url.clone()), Decision::Ask(_)));
        assert!(seat.ask(page.as_ref(), &url, "", &mut ui));
        let change = json!({"path": "a.txt"});
        assert!(matches!(decide(&mut seat, &write, change.clone()), Decision::Ask(_)), "after outside content a change asks");
        assert!(seat.ask(write.as_ref(), &change, "", &mut ui));
        assert!(seat.commands_allowed, "allowed for this chat");
        assert_eq!(decide(&mut seat, &bash, make), Decision::Allow);
        assert_eq!(decide(&mut seat, &write, json!({"path": "a.txt"})), Decision::Allow);
        assert!(matches!(decide(&mut seat, &bash, remove.clone()), Decision::Ask(_)), "never what can't be undone");
        assert!(!seat.ask(bash.as_ref(), &remove, "", &mut ui));
        drop(seat);
        let asked = answers.join().unwrap();
        assert_eq!(asked, ["mkdir -p made", "https://example.org/?q=secret", "a.txt", "rm -r made"]);
        let _ = std::fs::remove_dir_all(folder);
    }
}
