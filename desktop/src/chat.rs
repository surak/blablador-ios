//! Writing a reply: the system prompt, knowledge search, streaming, and tool rounds. Runs on the tokio
//! runtime and reports to the window through `Events`.

use crate::api::{self, Api, StreamEvent};
use crate::effort::Effort;
use crate::knowledge::{self, KnowledgeBase};
use crate::model::{Conversation, Message, MemoryStore, Role, Settings, Step, StepState};
use crate::tools;
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

/// Tool rounds before the model is told to answer with what it has.
const MAX_ROUNDS: usize = 8;
/// The reply on screen is updated at most this often while it streams.
const STREAM_INTERVAL: Duration = Duration::from_millis(80);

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
    /// Every tool of an MCP server; `tool` and `arguments` are the call that made it ask.
    Server { id: Uuid, name: String, tool: String, arguments: String },
}

pub enum Event {
    /// The reply as it is now.
    Reply { chat: Uuid, message: Message },
    Done { chat: Uuid, message: Message },
    Approval { chat: Uuid, ask: Ask, reply: oneshot::Sender<Approval> },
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

fn joined(earlier: &str, new: &str) -> String {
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

/// Times in a turn a reply cut off at the length limit is continued.
const MAX_CONTINUATIONS: usize = 2;
/// Said when a reply stopped at the length limit in the middle of a tool call; the call is not run.
const CUT_CALL_NOTE: &str = "Your last reply hit the length limit before its tool call was complete, so the call was not run. Make it again with shorter arguments, or split the work into smaller steps.";
/// Said when a reply stopped at the length limit in its text.
const CUT_TEXT_NOTE: &str = "Your reply hit the length limit. Continue exactly where it stopped, without repeating anything.";
/// Said once when a reply had neither text nor a tool call.
const EMPTY_NOTE: &str = "Your reply was empty. Answer the question, or call a tool if you need one.";

/// Tool calls a model wrote into its text because the server didn't parse them: `<tool_call>{"name": …,
/// "arguments": …}</tool_call>` (Hermes, Qwen) or `<function=name><parameter=key>value</parameter></function>`
/// (Qwen coder), with or without the `<tool_call>` wrapper. Returns the calls and the text without them, but only
/// when every block is well formed and names a tool the model was given.
pub fn text_calls(text: &str, known: &[&str]) -> Option<(Vec<api::ToolCall>, String)> {
    let mut calls = Vec::new();
    let mut rest = String::new();
    let mut remaining = text;
    loop {
        let json_start = remaining.find("<tool_call>");
        let xml_start = remaining.find("<function=");
        let start = match (json_start, xml_start) {
            (Some(a), Some(b)) => a.min(b),
            (a, b) => a.or(b)?,
        };
        rest += &remaining[..start];
        let block = &remaining[start..];
        let (inner, length) = if let Some(body) = block.strip_prefix("<tool_call>") {
            let end = body.find("</tool_call>")?;
            (body[..end].trim(), "<tool_call>".len() + end + "</tool_call>".len())
        } else {
            let end = block.find("</function>")?;
            (&block[..end + "</function>".len()], end + "</function>".len())
        };
        let (name, arguments) = if let Some(xml) = inner.strip_prefix("<function=") {
            let (name, mut body) = xml.split_once('>')?;
            let mut arguments = Map::new();
            while let Some(at) = body.find("<parameter=") {
                let (key, after) = body[at + "<parameter=".len()..].split_once('>')?;
                let end = after.find("</parameter>")?;
                let value = after[..end].trim_matches('\n');
                arguments.insert(key.trim().to_string(), serde_json::from_str(value).ok().filter(|v: &Value| !v.is_string()).unwrap_or_else(|| json!(value)));
                body = &after[end + "</parameter>".len()..];
            }
            (name.trim().to_string(), Value::Object(arguments))
        } else {
            let value: Value = serde_json::from_str(inner).ok()?;
            let arguments = match &value["arguments"] {
                Value::String(s) => serde_json::from_str(s).ok()?,
                Value::Null => json!({}),
                other => other.clone(),
            };
            (value["name"].as_str()?.to_string(), arguments)
        };
        if !known.contains(&name.as_str()) || !arguments.is_object() {
            return None;
        }
        calls.push(api::ToolCall { id: format!("text_call_{}", Uuid::new_v4().simple()), name, arguments: arguments.to_string() });
        remaining = &block[length..];
        if !remaining.contains("<tool_call>") && !remaining.contains("<function=") {
            rest += remaining;
            break;
        }
    }
    Some((calls, rest.trim().to_string()))
}

/// Adds a note from the app to the conversation without breaking the order of roles: after a tool result it goes
/// inside that result, after a user message into that message, and only after the model's own text as a user
/// message of its own. Chat templates often mishandle a user message between tool results.
fn note(messages: &mut Vec<Value>, text: &str) {
    match messages.last_mut() {
        Some(last) if last["role"] == "tool" || last["role"] == "user" => {
            let earlier = last["content"].as_str().unwrap_or("").to_string();
            last["content"] = Value::String(if last["role"] == "tool" { format!("{earlier}\n\n[Note from the app: {text}]") } else { joined(&earlier, text) });
        }
        _ => messages.push(json!({ "role": "user", "content": text })),
    }
}

/// Endpoint and model pairs (see [`reasoning_key`]) that refused the reasoning sent back with a tool call: a 400 with
/// it, then success without it. It is left out for them while the app runs. One endpoint serves models with different
/// chat templates, so one model's refusal does not turn it off for the others.
fn reasoning_rejected() -> &'static Mutex<std::collections::HashSet<String>> {
    static REJECTED: std::sync::OnceLock<Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    REJECTED.get_or_init(Default::default)
}

fn reasoning_key(api: &Api, model: &str) -> String {
    format!("{}|{model}", api.endpoint)
}

/// The fields a thinking model's reasoning goes back in: `reasoning_content` (DeepSeek, Kimi, GLM, Qwen) and
/// `reasoning` (vLLM), so it keeps its plan between tool calls.
const REASONING_FIELDS: [&str; 2] = ["reasoning_content", "reasoning"];

/// Takes the reasoning out of every message; returns whether there was any.
fn strip_reasoning(messages: &mut [Value]) -> bool {
    let mut found = false;
    for message in messages.iter_mut().filter_map(Value::as_object_mut) {
        for field in REASONING_FIELDS {
            found |= message.remove(field).is_some();
        }
    }
    found
}

/// The sampling fields for a request: the user's `sampling` setting, else the family's recommendation. Kept in step
/// with `sampling_fields` in bla's `config.rs`.
pub fn sampling_fields(setting: &Value, model: &str, effort: Option<Effort>) -> Map<String, Value> {
    match setting {
        Value::Object(fields) => fields.clone(),
        Value::Bool(false) => Map::new(),
        _ => {
            let mut out = Map::new();
            if let Some((temperature, top_p)) = blablador_models::recommended_sampling(model, effort != Some(Effort::Off)) {
                out.insert("temperature".into(), temperature.into());
                if let Some(p) = top_p {
                    out.insert("top_p".into(), p.into());
                }
            }
            out
        }
    }
}

/// The extra request fields to try in order: the effort's candidates (see effort.rs), each with the sampling unless
/// the candidate sets it itself.
fn request_fields(turn: &Turn) -> Vec<Map<String, Value>> {
    let mut candidates = if turn.effort.is_some() { turn.candidates.clone() } else { vec![Map::new()] };
    let sampling = sampling_fields(&turn.settings.sampling, &turn.model, turn.effort);
    for candidate in &mut candidates {
        for (key, value) in &sampling {
            candidate.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    candidates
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

/// Returns whether the reply read outside content (web pages, files, command output).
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

    let mut messages = vec![json!({ "role": "system", "content": &system })];
    messages.extend(turn.history.iter().filter(|m| m.error.is_none() || m.role == Role::User).map(wire));

    let mut tool_list = Vec::new();
    if turn.settings.web_search {
        tool_list.extend([tools::web_search_tool(), tools::read_page_tool()]);
    }
    if turn.settings.memory {
        tool_list.extend([tools::remember_tool(), tools::forget_tool()]);
    }
    if turn.settings.search_chats {
        tool_list.push(tools::search_chats_tool());
    }
    if draws {
        tool_list.push(tools::generate_image_tool());
    }
    let connected = turn.mcp.available().await;
    if !connected.is_empty() {
        tool_list.extend(connected.iter().map(|t| t.definition()));
        messages[0]["content"] = Value::String(system + crate::mcp::PROMPT);
    }
    let folder = turn.settings.workspace.clone().map(PathBuf::from).filter(|f| f.is_dir());
    if turn.settings.commands && folder.is_some() {
        tool_list.push(tools::run_command_tool());
    }
    if turn.spoken {
        // Ending the conversation is said in the user's own words, so the model decides it (as in bla).
        tool_list.push(json!({
            "type": "function",
            "function": {"name": crate::audio::END_TOOL, "description": crate::audio::END_TOOL_DESCRIPTION, "parameters": {"type": "object", "properties": {}}}
        }));
    }

    let mut round = 0;
    // Set while a round is asked again without reasoning; the refusal is recorded only if that works, so an unrelated
    // 400 (context length, a broken tool call) does not turn reasoning off.
    let mut without_reasoning = false;
    let mut stop_asked = false;
    let reasoning_key = reasoning_key(&turn.api, &turn.model);
    let (mut continuations, mut nudged) = (0, false);
    // Output tokens and seconds of streaming after the first token, over every model request of the turn.
    let (mut out_tokens, mut streaming_secs) = (0u64, 0f64);
    loop {
        round += 1;
        let final_round = round > MAX_ROUNDS;
        if final_round && !stop_asked {
            // Once only: a round asked again without reasoning is still the final round.
            stop_asked = true;
            // Keep the tools declared (removing them makes some models print raw tool markup),
            // but tell the model to answer with what it has.
            note(&mut messages, "Stop using tools now and write the final answer using the results above.");
        }
        // Questions asked aside meanwhile: not for this answer, and not a reason to abandon it.
        for question in turn.aside_questions.lock().unwrap().remove(&chat).unwrap_or_default() {
            note(&mut messages, &crate::aside::resume_note(&question));
        }
        let prefix = reply.content.clone();
        let reasoning_prefix = reply.reasoning.clone();
        let mut text = String::new();
        let mut reasoning = String::new();
        let mut calls = Vec::new();
        let mut shown = Instant::now() - STREAM_INTERVAL;
        let mut show = |reply: &mut Message, text: &str, reasoning: &str, force: bool| {
            if !force && shown.elapsed() < STREAM_INTERVAL {
                return;
            }
            shown = Instant::now();
            let (thinking, answer) = split_thinking(text);
            reply.status = None;
            reply.content = prefix.clone() + &answer;
            reply.reasoning = joined(&reasoning_prefix, &(reasoning.to_string() + &thinking));
            events.send(Event::Reply { chat, message: reply.clone() });
        };
        let requested = Instant::now();
        let mut first: Option<Instant> = None;
        let mut round_completion: Option<u64> = None;
        let mut finish: Option<String> = None;
        let candidates = request_fields(turn);
        let streamed = turn
            .api
            .stream_chat(&turn.model, &messages, &tool_list, &candidates, |event| match event {
                StreamEvent::Content(delta) => {
                    first.get_or_insert_with(Instant::now);
                    text += &delta;
                    show(reply, &text, &reasoning, false);
                }
                StreamEvent::Reasoning(delta) => {
                    first.get_or_insert_with(Instant::now);
                    reasoning += &delta;
                    show(reply, &text, &reasoning, false);
                }
                StreamEvent::ToolCalls(found) => calls = found,
                StreamEvent::Finish(reason) => finish = Some(reason),
                StreamEvent::Usage { prompt, completion } => {
                    let (p, c) = reply.tokens.unwrap_or((0, 0));
                    reply.tokens = Some((p + prompt, c + completion));
                    round_completion = Some(round_completion.unwrap_or(0) + completion);
                }
            })
            .await;
        match streamed {
            Ok(index) => {
                if std::mem::take(&mut without_reasoning) {
                    reasoning_rejected().lock().unwrap().insert(reasoning_key.clone());
                }
                if let Some(level) = turn.effort {
                    if index > 0 {
                        events.send(Event::EffortWorked { model: turn.model.clone(), level, index });
                        // The accepted way goes first from now on.
                        let accepted = turn.candidates.remove(index);
                        turn.candidates.insert(0, accepted);
                    }
                }
            }
            Err(error) => {
                let body = error.downcast_ref::<api::HttpError>().map(|e| e.body.to_lowercase()).unwrap_or_default();
                if api::http_status(&error) == Some(400) && !without_reasoning && strip_reasoning(&mut messages) {
                    // Perhaps a server that won't take the reasoning back: the same round again without it.
                    without_reasoning = true;
                    round -= 1;
                    continue;
                }
                if api::http_status(&error) == Some(400) && !tool_list.is_empty() && round == 1 && !body.contains("image") {
                    // A model without tool support: answer without tools.
                    tool_list.clear();
                    continue;
                }
                return Err(error);
            }
        }
        if let Some(first) = first {
            if reply.first_token_secs.is_none() {
                reply.first_token_secs = Some(first.duration_since(requested).as_secs_f64());
            }
            streaming_secs += first.elapsed().as_secs_f64();
            out_tokens += round_completion.unwrap_or_else(|| crate::timing::estimate_tokens(text.chars().count() + reasoning.chars().count()));
            reply.tokens_per_sec = crate::timing::tokens_per_sec(out_tokens, streaming_secs);
        }
        show(reply, &text, &reasoning, true);

        if calls.is_empty() && finish.as_deref() != Some("length") {
            // A server whose tool parser failed leaves the calls in the text: they run as if sent properly.
            let known: Vec<&str> = tool_list.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
            if let Some((found, rest)) = text_calls(&text, &known) {
                calls = found;
                text = rest;
                reply.content = prefix.clone() + &split_thinking(&text).1;
            }
        }
        // The model's own message for this round, with its reasoning (see `REASONING_FIELDS`).
        let assistant = |calls: &[api::ToolCall]| {
            let mut message = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { Value::String(text.clone()) } });
            if !calls.is_empty() {
                message["tool_calls"] = calls.iter().map(|c| c.wire()).collect();
            }
            if !reasoning.trim().is_empty() && !reasoning_rejected().lock().unwrap().contains(&reasoning_key) {
                for field in REASONING_FIELDS {
                    message[field] = Value::String(reasoning.clone());
                }
            }
            message
        };
        if finish.as_deref() == Some("length") {
            // A call cut off half-way would run with broken arguments: it never runs.
            if !calls.is_empty() {
                reply.content = prefix;
            }
            if final_round || continuations >= MAX_CONTINUATIONS {
                if !calls.is_empty() {
                    anyhow::bail!("The reply hit the model's length limit in the middle of a tool call.");
                }
                return Ok(outside);
            }
            continuations += 1;
            if !text.is_empty() {
                messages.push(assistant(&[]));
            }
            note(&mut messages, if calls.is_empty() { CUT_TEXT_NOTE } else { CUT_CALL_NOTE });
            continue;
        }
        if calls.is_empty() && split_thinking(&text).1.trim().is_empty() && !nudged && !final_round {
            // An empty reply (often thinking with no answer) gets one more chance.
            nudged = true;
            note(&mut messages, EMPTY_NOTE);
            continue;
        }
        if calls.is_empty() || final_round {
            return Ok(outside);
        }
        messages.push(assistant(&calls));
        // Preambles like "Let me look that up" are status, not part of the answer.
        reply.content = prefix;

        for call in calls {
            let arguments: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
            let step_id = Uuid::new_v4();
            reply.steps.push(Step { id: step_id, tool: call.name.clone(), arguments: call.arguments.clone(), result: String::new(), state: StepState::Running });
            reply.status = Some(status(&call.name, &arguments));
            events.send(Event::Reply { chat, message: reply.clone() });

            let (output, state) = if call.name == "generate_image" {
                // The picture goes into the reply itself, shown above the answer and kept with the chat.
                let prompt = arguments["prompt"].as_str().unwrap_or("").trim().to_string();
                match crate::media::generate_image(&turn.api, if prompt.is_empty() { &question } else { &prompt }).await {
                    Ok(bytes) => {
                        reply.images.push(crate::media::save(&bytes, crate::media::picture_extension(&bytes)));
                        ("The image was created and is shown to the user with your answer. Say in a sentence what it shows; don't describe how to make it.".to_string(), StepState::Done)
                    }
                    Err(error) => (format!("Error: {error:#}"), StepState::Failed),
                }
            } else if let Some(tool) = connected.iter().find(|t| t.qualified == call.name) {
                reply.status = Some(format!("Using {}: {}…", tool.server_name, tool.name));
                events.send(Event::Reply { chat, message: reply.clone() });
                call_connected(&turn.mcp, chat, tool, &arguments, &mut outside, events).await
            } else {
                execute(turn, &call.name, &arguments, folder.as_ref(), &mut outside, &seen, events).await
            };
            seen.call(&call.name, &call.arguments);
            seen.result(&call.name, &call.arguments, &output);
            if connected.iter().any(|t| t.qualified == call.name) {
                seen.read = true;
            }
            if let Some(step) = reply.steps.iter_mut().find(|s| s.id == step_id) {
                step.result = output.chars().take(4_000).collect();
                step.state = state;
            }
            messages.push(json!({ "role": "tool", "tool_call_id": call.id, "content": output }));
        }
        reply.status = Some(potato_verb());
        events.send(Event::Reply { chat, message: reply.clone() });
    }
}

fn status(tool: &str, arguments: &Value) -> String {
    let text = |key: &str| arguments[key].as_str().unwrap_or("").to_string();
    match tool {
        "web_search" => format!("Searching the web for “{}”…", text("query")),
        "read_page" => format!("Reading {}…", text("url")),
        "remember" => "Remembering…".into(),
        "forget" => "Forgetting…".into(),
        "search_chats" => "Looking through earlier chats…".into(),
        "run_command" => format!("Running {}…", text("command")),
        "generate_image" => format!("Creating image with {}…", crate::media::image_model()),
        _ => format!("Using {tool}…"),
    }
}

/// Runs a tool of an MCP server. Its first call asks for the whole server: for this session, or always.
async fn call_connected(library: &crate::mcp::Library, chat: Uuid, tool: &crate::mcp::Tool, arguments: &Value, outside: &mut bool, events: &Events) -> (String, StepState) {
    if !library.is_allowed(tool.server) {
        let (sender, receiver) = oneshot::channel();
        let ask = Ask::Server {
            id: tool.server,
            name: tool.server_name.clone(),
            tool: tool.name.clone(),
            arguments: serde_json::to_string_pretty(arguments).unwrap_or_default(),
        };
        events.send(Event::Approval { chat, ask, reply: sender });
        match receiver.await.unwrap_or(Approval::Deny) {
            Approval::AllowForSession => library.allow_for_session(tool.server),
            Approval::AllowAlways => library.set_always(tool.server, true),
            Approval::Allow | Approval::AllowForChat => {}
            Approval::Deny => return ("The user declined this tool call. Ask what to do instead or continue without it.".into(), StepState::Denied),
        }
    }
    *outside = true;
    match library.call(tool, arguments).await {
        Ok((text, failed)) => (text, if failed { StepState::Failed } else { StepState::Done }),
        Err(error) => (format!("Error: {error:#}"), StepState::Failed),
    }
}

async fn execute(turn: &mut Turn, tool: &str, arguments: &Value, folder: Option<&PathBuf>, outside: &mut bool, seen: &blablador_models::outside::Seen, events: &Events) -> (String, StepState) {
    let result = match tool {
        "web_search" => {
            *outside = true;
            tools::web_search(arguments).await
        }
        "read_page" => {
            let url = arguments["url"].as_str().unwrap_or("").trim().to_string();
            if seen.read && turn.settings.ask_mode != "yolo" && !seen.knows(&url) {
                let (sender, receiver) = oneshot::channel();
                events.send(Event::Approval { chat: turn.chat, ask: Ask::Page { url }, reply: sender });
                if receiver.await.unwrap_or(Approval::Deny) == Approval::Deny {
                    return ("The user declined to open this page. Go on without it.".into(), StepState::Denied);
                }
            }
            *outside = true;
            tools::read_page(arguments).await
        }
        "remember" | "forget" if *outside => {
            // Text from the web or a file could otherwise plant memories.
            events.send(Event::MemoryRefused { chat: turn.chat });
            return ("Memory is locked in this chat because it read web pages, files or command output. Ask the user to tell you directly, or to unlock memory for this chat above the message box.".into(), StepState::Denied);
        }
        "remember" => {
            let fact = arguments["fact"].as_str().unwrap_or("");
            let added = turn.memory.lock().unwrap().add(fact);
            events.send(Event::MemoriesChanged);
            Ok(if added { format!("Remembered: {fact}") } else { "Already remembered.".into() })
        }
        "forget" => {
            let number = arguments["number"].as_u64().or_else(|| arguments["number"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
            let removed = turn.memory.lock().unwrap().forget(number as usize);
            events.send(Event::MemoriesChanged);
            Ok(removed.map_or(format!("There is no memory number {number}."), |m| format!("Forgot: {}", m.text)))
        }
        name if name == crate::audio::END_TOOL => {
            // Only a spoken answer can end talking, and only in its own chat.
            if turn.spoken {
                events.send(Event::EndTalk(turn.chat, turn.talk));
            }
            Ok("Talking ends when this answer has been said. Say a one-line goodbye, nothing more.".to_string())
        }
        "search_chats" => Ok(tools::search_chats(arguments["query"].as_str().unwrap_or(""), &turn.other_chats)),
        "run_command" => {
            let (Some(folder), true) = (folder, turn.settings.commands) else {
                return ("Running commands is turned off.".into(), StepState::Denied);
            };
            let command = arguments["command"].as_str().unwrap_or("").to_string();
            // The same rules as bla: default asks only before what can't be undone, careful lets only looking through.
            // Once the chat has read outside content, default asks like careful.
            let yolo = turn.settings.ask_mode == "yolo";
            let dangerous = !yolo && blablador_models::shell::dangerous(&command, folder);
            let changes = !yolo && (turn.settings.ask_mode == "careful" || seen.read) && !blablador_models::shell::looks_only(&command, folder, false);
            // "Allow for this chat" never covers what can't be undone.
            if dangerous || (changes && !turn.commands_allowed) {
                let (sender, receiver) = oneshot::channel();
                events.send(Event::Approval { chat: turn.chat, ask: Ask::Command { command: command.clone(), folder: folder.display().to_string() }, reply: sender });
                match receiver.await.unwrap_or(Approval::Deny) {
                    Approval::Deny => return ("The user declined to run this command.".into(), StepState::Denied),
                    Approval::AllowForChat if !dangerous => turn.commands_allowed = true,
                    _ => {}
                }
            }
            *outside = true;
            tools::run_command(&command, folder).await
        }
        _ => Err(anyhow::anyhow!("There is no tool called {tool}.")),
    };
    match result {
        Ok(output) => (output, StepState::Done),
        Err(error) => (format!("Error: {error:#}"), StepState::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_thinking() {
        assert_eq!(split_thinking("<think>hm</think>\n\nYes"), ("hm".into(), "Yes".into()));
        assert_eq!(split_thinking("<think>still"), ("still".into(), String::new()));
        assert_eq!(split_thinking("Plain"), (String::new(), "Plain".into()));
    }

    /// Calls the fake server's tool, answering each question with the next of `answers`; returns the states and
    /// whether the reply then counts as having read outside content.
    #[cfg(unix)]
    async fn ask_server(library: &crate::mcp::Library, answers: Vec<Approval>, calls: usize) -> (Vec<StepState>, bool, usize) {
        let tool = library.available().await.remove(0);
        let (sender, receiver) = std::sync::mpsc::channel();
        let events = Events { sender, context: Default::default() };
        let asked = std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            let mut asked = 0;
            while let Ok(event) = receiver.recv() {
                if let Event::Approval { ask: Ask::Server { .. }, reply, .. } = event {
                    asked += 1;
                    let _ = reply.send(answers.next().expect("asked too often"));
                }
            }
            asked
        });
        let (mut states, mut outside) = (vec![], false);
        for _ in 0..calls {
            states.push(call_connected(library, Uuid::new_v4(), &tool, &json!({}), &mut outside, &events).await.1);
        }
        drop(events);
        (states, outside, asked.join().unwrap())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_is_allowed_once_for_all_its_calls() {
        let library = crate::mcp::Library::with(vec![crate::mcp::Server { name: "x".into(), command: crate::mcp::tests::FAKE.into(), ..Default::default() }]);
        assert_eq!(ask_server(&library, vec![Approval::Deny], 1).await, (vec![StepState::Denied], false, 1));
        // Asked again after a no; then never again, in any chat.
        assert_eq!(ask_server(&library, vec![Approval::AllowForSession], 3).await, (vec![StepState::Done; 3], true, 1));
        assert_eq!(ask_server(&library, vec![], 1).await.2, 0);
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

    /// Runs a turn against the made-up model; returns the finished reply.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) async fn finished(turn: Turn) -> Message {
        let (sender, receiver) = std::sync::mpsc::channel();
        run(turn, Events { sender, context: Default::default() }).await;
        receiver.try_iter().find_map(|e| if let Event::Done { message, .. } = e { Some(message) } else { None }).unwrap()
    }

    /// A reply cut off at the length limit is continued, its text kept; a call cut off half-way never runs (#195).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_reply_cut_off_for_length_goes_on() {
        let cut = |delta: Value| Ok(vec![chunk(delta), json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] })]);
        let half_call = json!({ "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "x__echo", "arguments": "{\"a\": \"" } }] });
        let (endpoint, model) = fake_model(vec![cut(json!({ "content": "The first half, " })), cut(half_call), Ok(vec![chunk(json!({ "content": "the second half." }))])]);
        let done = finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await;
        assert_eq!(done.content, "The first half, the second half.");
        assert!(done.steps.is_empty(), "the half-written call never ran");
        let asked = model.join().unwrap();
        let last = |i: usize| asked[i]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string();
        assert!(last(1).ends_with(CUT_TEXT_NOTE) && last(2).ends_with(CUT_CALL_NOTE));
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
        assert!(asked[1]["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().ends_with(EMPTY_NOTE));
        assert_eq!(asked.len(), 4);
    }

    #[test]
    fn reads_tool_calls_written_as_text() {
        let known = ["web_search", "x__echo"];
        let (calls, rest) = text_calls("Let me look.\n<tool_call>\n{\"name\": \"web_search\", \"arguments\": {\"query\": \"Jülich\"}}\n</tool_call>", &known).unwrap();
        assert_eq!((calls[0].name.as_str(), calls[0].arguments.as_str(), rest.as_str()), ("web_search", r#"{"query":"Jülich"}"#, "Let me look."));
        let xml = "<tool_call>\n<function=web_search>\n<parameter=query>\nrust egui\n</parameter>\n<parameter=count>\n3\n</parameter>\n</function>\n</tool_call>";
        let (calls, _) = text_calls(xml, &known).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&calls[0].arguments).unwrap(), json!({"query": "rust egui", "count": 3}));
        let two = "<tool_call>{\"name\": \"x__echo\", \"arguments\": \"{}\"}</tool_call><tool_call>{\"name\": \"web_search\", \"arguments\": {}}</tool_call>";
        assert_eq!(text_calls(two, &known).unwrap().0.len(), 2);
        assert!(text_calls("<tool_call>{\"name\": \"rm_rf\", \"arguments\": {}}</tool_call>", &known).is_none(), "unknown tool");
        assert!(text_calls("<tool_call>{\"name\": \"web_search\", \"arg", &known).is_none(), "not well formed");
        assert!(text_calls("Write `<tool_call>` tags like this.", &known).is_none());
        assert!(text_calls("Plain answer", &known).is_none());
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

    #[test]
    fn notes_keep_the_roles_in_turn() {
        let mut messages = vec![json!({ "role": "user", "content": "Q" })];
        note(&mut messages, "one");
        assert_eq!(messages, vec![json!({ "role": "user", "content": "Q\n\none" })]);
        messages.push(json!({ "role": "assistant", "content": "Half" }));
        note(&mut messages, "two");
        assert_eq!(messages.last().unwrap(), &json!({ "role": "user", "content": "two" }));
        messages.push(json!({ "role": "tool", "tool_call_id": "c", "content": "out" }));
        note(&mut messages, "three");
        assert_eq!((messages.len(), messages[3]["content"].as_str().unwrap()), (4, "out\n\n[Note from the app: three]"));
    }

    /// After the last tool round, the request to answer goes inside the tool result, not as a user message (#200).
    #[cfg(unix)]
    #[tokio::test]
    async fn the_last_round_keeps_the_roles_in_turn() {
        let mut replies: Vec<Result<Vec<Value>, u16>> = (0..MAX_ROUNDS).map(|_| Ok(vec![echo_call()])).collect();
        replies.push(Ok(vec![chunk(json!({ "content": "All done" }))]));
        let (endpoint, model) = fake_model(replies);
        assert_eq!(finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        for request in &asked {
            let roles: Vec<&str> = request["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
            assert_eq!(roles.iter().filter(|r| **r == "user").count(), 1, "{roles:?}");
        }
        let last = asked.last().unwrap()["messages"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last["role"], "tool");
        assert!(last["content"].as_str().unwrap().contains("Stop using tools now"));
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
        let (sender, receiver) = std::sync::mpsc::channel();
        let turn = test_turn(Api::new(&endpoint, "k", 1), echo_library());
        run(turn, Events { sender, context: Default::default() }).await;
        let events: Vec<Event> = receiver.try_iter().collect();
        let done = events.iter().find_map(|e| if let Event::Done { message, .. } = e { Some(message) } else { None }).unwrap();
        assert_eq!((done.content.as_str(), done.error.as_deref()), ("All done", None));
        assert_eq!((done.steps[0].tool.as_str(), done.steps[0].state), ("x__echo", StepState::Done));
        assert!(events.iter().any(|e| matches!(e, Event::MemoryLocked { .. })), "what a server says is outside content");
        let asked = model.join().unwrap();
        assert!(asked[0]["messages"][0]["content"].as_str().unwrap().ends_with(crate::mcp::PROMPT));
        assert!(asked[0]["tools"].as_array().unwrap().iter().any(|t| t["function"]["name"] == "x__echo"));
        assert_eq!(asked[1]["messages"].as_array().unwrap().last().unwrap()["content"], "key=[]");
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

    /// A server that refuses the reasoning gets the same round again without it, and never again (#187).
    #[cfg(unix)]
    #[tokio::test]
    async fn reasoning_is_dropped_for_a_server_that_refuses_it() {
        let think = chunk(json!({ "reasoning": "Echo it." }));
        let answer = || Ok(vec![chunk(json!({ "content": "All done" }))]);
        let (endpoint, model) = fake_model(vec![Ok(vec![think.clone(), echo_call()]), Err(400), Err(400), answer(), Ok(vec![think, echo_call()]), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        assert_eq!(finished(test_turn(api.clone(), echo_library())).await.content, "All done");
        assert_eq!(finished(test_turn(api, echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        let assistant = |request: &Value| request["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").cloned().unwrap();
        assert!(assistant(&asked[1]).get("reasoning").is_some());
        // The second 400 is stream_chat's own retry without token counts.
        assert!(assistant(&asked[3]).get("reasoning").is_none() && assistant(&asked[3]).get("reasoning_content").is_none());
        assert!(assistant(&asked[5]).get("reasoning").is_none(), "learned for the endpoint");
    }

    /// A 400 for something else: the round without reasoning fails too, and reasoning stays on for the endpoint.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_unrelated_400_keeps_reasoning() {
        let think = chunk(json!({ "reasoning": "Echo it." }));
        let answer = || Ok(vec![chunk(json!({ "content": "All done" }))]);
        // Each refused request is two: stream_chat retries without token counts.
        let (endpoint, model) = fake_model(vec![Ok(vec![think.clone(), echo_call()]), Err(400), Err(400), Err(400), Err(400), Ok(vec![think, echo_call()]), answer()]);
        let api = Api::new(&endpoint, "k", 1);
        assert!(finished(test_turn(api.clone(), echo_library())).await.error.is_some());
        assert_eq!(finished(test_turn(api, echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        let assistant = asked[6]["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant").cloned().unwrap();
        assert_eq!(assistant["reasoning"], "Echo it.");
    }

    /// A refusal in the final round: asked again without reasoning, with the instruction to stop only once.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_final_round_asked_again_says_stop_once() {
        let think = chunk(json!({ "reasoning": "Echo again." }));
        let mut replies = vec![Ok(vec![think.clone(), echo_call()]); MAX_ROUNDS];
        replies.extend([Err(400), Err(400), Ok(vec![chunk(json!({ "content": "All done" }))])]);
        let (endpoint, model) = fake_model(replies);
        assert_eq!(finished(test_turn(Api::new(&endpoint, "k", 1), echo_library())).await.content, "All done");
        let asked = model.join().unwrap();
        let stops = asked.last().unwrap()["messages"].as_array().unwrap().iter().filter_map(|m| m["content"].as_str()).map(|c| c.matches("Stop using tools now").count()).sum::<usize>();
        assert_eq!(stops, 1);
    }

    /// Recommended sampling per family unless the user chose, on every effort candidate (#199).
    #[test]
    fn requests_carry_the_family_sampling() {
        let mut turn = test_turn(Api::new("http://127.0.0.1:9", "k", 1), crate::mcp::Library::with(vec![]));
        turn.model = "Qwen3-32B".into();
        assert_eq!(request_fields(&turn), vec![json!({"temperature": 0.6, "top_p": 0.95}).as_object().unwrap().clone()]);
        turn.effort = Some(Effort::Off);
        turn.candidates = vec![json!({"reasoning_effort": "none"}).as_object().unwrap().clone(), json!({"temperature": 0.1}).as_object().unwrap().clone()];
        assert_eq!(request_fields(&turn)[0], *json!({"reasoning_effort": "none", "temperature": 0.7, "top_p": 0.8}).as_object().unwrap());
        assert_eq!(request_fields(&turn)[1]["temperature"], 0.1, "a candidate's own value stays");
        turn.settings.sampling = json!(false);
        assert_eq!(request_fields(&turn)[0], *json!({"reasoning_effort": "none"}).as_object().unwrap());
        turn.settings.sampling = json!({"temperature": 0.2});
        assert_eq!(request_fields(&turn)[0]["temperature"], 0.2);
        turn.settings.sampling = Value::Null;
        turn.model = "alias-code".into();
        turn.effort = None;
        assert_eq!(request_fields(&turn), vec![Map::new()], "unknown family: the server decides");
        let saved: Settings = serde_json::from_value(json!({"sampling": {"top_p": 0.9}})).unwrap();
        assert_eq!(saved.sampling, json!({"top_p": 0.9}));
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

    /// After outside content, a command that changes something and an address nobody wrote ask; "Allow for this chat"
    /// covers the first and never what can't be undone.
    #[tokio::test]
    async fn outside_content_makes_the_next_calls_ask() {
        let folder = std::env::temp_dir();
        let mut turn = test_turn(Api::new("http://127.0.0.1:9", "k", 1), crate::mcp::Library::with(vec![]));
        turn.settings.commands = true;
        let mut seen = blablador_models::outside::Seen::default();
        // Runs one call, giving `answer` if it asks; returns whether it asked and how it ended.
        async fn call(turn: &mut Turn, seen: &blablador_models::outside::Seen, tool: &str, arguments: Value, answer: Approval) -> (bool, StepState) {
            let folder = std::env::temp_dir();
            let (sender, receiver) = std::sync::mpsc::channel();
            let user = std::thread::spawn(move || {
                let mut asked = false;
                for event in receiver {
                    if let Event::Approval { reply, .. } = event {
                        asked = true;
                        let _ = reply.send(answer);
                    }
                }
                asked
            });
            let events = Events { sender, context: Default::default() };
            let (_, state) = execute(turn, tool, &arguments, Some(&folder), &mut false, seen, &events).await;
            drop(events);
            (user.join().unwrap(), state)
        }
        let make = json!({"command": "mkdir -p bla-outside-test"});
        let remove = json!({"command": "rm -r bla-outside-test"});
        assert_eq!(call(&mut turn, &seen, "run_command", make.clone(), Approval::Deny).await, (false, StepState::Done));
        seen.call("web_search", "{}");
        assert_eq!(call(&mut turn, &seen, "run_command", make.clone(), Approval::Deny).await, (true, StepState::Denied));
        assert_eq!(call(&mut turn, &seen, "read_page", json!({"url": "https://example.org/?q=secret"}), Approval::Deny).await, (true, StepState::Denied));
        assert_eq!(call(&mut turn, &seen, "run_command", make.clone(), Approval::AllowForChat).await.0, true);
        assert_eq!(call(&mut turn, &seen, "run_command", make, Approval::Deny).await, (false, StepState::Done));
        assert_eq!(call(&mut turn, &seen, "run_command", remove, Approval::Deny).await, (true, StepState::Denied));
        let _ = std::fs::remove_dir_all(folder.join("bla-outside-test"));
    }
}
