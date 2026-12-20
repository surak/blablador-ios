//! The desktop app on bla's agent engine (`blablador_engine`): how its requests travel, its tools, its permission
//! questions and its reply on screen. The loop itself, compaction and the wire are the engine's, so every harness fix
//! in bla reaches the app too.
//!
//! The engine is blocking, so a turn runs on a blocking thread of the tokio runtime; async work (HTTP, MCP, commands)
//! is driven from there with `Handle::block_on`, and questions to the user wait on their oneshot channel.

use crate::api::Api;
use crate::chat::{self, Approval, Ask, Event, Events};
use crate::model::{Conversation, MemoryStore, Message, Role, Step, StepState};
use blablador_engine::llm::{self, ToolCall, Usage};
use blablador_engine::openai::Transport;
use blablador_engine::tool::{Decision, Kind, Tool, ToolCtx, ToolOutput};
use blablador_engine::turn::{Events as EngineEvents, Harness, RequestDone};
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use uuid::Uuid;

/// How long a reply may send nothing at all before its connection counts as dead, as in bla.
const SILENCE: Duration = Duration::from_secs(180);
/// The reply on screen is updated at most this often while it streams.
const STREAM_INTERVAL: Duration = Duration::from_millis(80);
/// What the conversation may fill of the model's window before it is compacted, as bla's default.
const COMPACT_AT: f64 = 0.75;
/// Bytes a token, until a model's own count says otherwise (bla's default too).
const BYTES_PER_TOKEN: f64 = 4.0;

/// The desktop's way to the endpoint: its own HTTP client (HTTP/2 pings, keep-alives), with the effort's request
/// fields tried in turn (see effort.rs).
pub struct DesktopTransport {
    pub api: Api,
    pub handle: Handle,
    /// Extra fields to try in order; the first the server takes is noted in `accepted`.
    pub candidates: Vec<Map<String, Value>>,
    pub accepted: Arc<Mutex<Option<usize>>>,
    pub cancel: Arc<AtomicBool>,
}

fn http_error(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().or(v["detail"].as_str()).map(String::from))
        .unwrap_or_else(|| body.chars().take(300).collect());
    format!("HTTP {status}: {message}")
}

impl Transport for DesktopTransport {
    fn post(&self, path: &str, body: &Value) -> Result<Box<dyn std::io::Read + Send>, String> {
        let fallback = [Map::new()];
        let candidates = if self.candidates.is_empty() { &fallback[..] } else { &self.candidates[..] };
        for (index, candidate) in candidates.iter().enumerate() {
            let mut body = body.clone();
            for (key, value) in candidate {
                body[key] = value.clone();
            }
            let response = self.handle.block_on(self.api.send_streaming(path, &body)).map_err(|e| format!("{e:#}"))?;
            let status = response.status().as_u16();
            if response.status().is_success() {
                if !self.candidates.is_empty() {
                    *self.accepted.lock().unwrap() = Some(index);
                }
                return Ok(Box::new(Stream { stream: Box::pin(response.bytes_stream()), buffer: Vec::new(), at: 0, handle: self.handle.clone(), cancel: self.cancel.clone() }));
            }
            let text = self.handle.block_on(response.text()).unwrap_or_default();
            if (status == 400 || status == 422) && index + 1 < candidates.len() {
                continue;
            }
            return Err(http_error(status, &text));
        }
        Err("The server refused the request.".into())
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.handle.block_on(self.api.get_json(path)).map_err(|e| format!("{e:#}"))
    }
}

/// A streamed answer read as blocking bytes, which gives up after [SILENCE] without a byte and stops when the turn is
/// stopped.
struct Stream<S> {
    stream: std::pin::Pin<Box<S>>,
    buffer: Vec<u8>,
    at: usize,
    handle: Handle,
    cancel: Arc<AtomicBool>,
}

impl<S, B> std::io::Read for Stream<S>
where
    S: futures_util::Stream<Item = reqwest::Result<B>>,
    B: AsRef<[u8]>,
{
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut quiet = Duration::ZERO;
        while self.at >= self.buffer.len() {
            if self.cancel.load(Ordering::Relaxed) {
                return Ok(0);
            }
            let step = Duration::from_millis(250);
            match self.handle.block_on(tokio::time::timeout(step, self.stream.next())) {
                Err(_) => {
                    quiet += step;
                    if quiet >= SILENCE {
                        return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "timed out: the reply went silent"));
                    }
                }
                Ok(None) => return Ok(0),
                Ok(Some(Err(error))) => return Err(std::io::Error::other(error.to_string())),
                Ok(Some(Ok(bytes))) => {
                    self.buffer = bytes.as_ref().to_vec();
                    self.at = 0;
                }
            }
        }
        let n = out.len().min(self.buffer.len() - self.at);
        out[..n].copy_from_slice(&self.buffer[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// What the engine learned about each endpoint's models while the app runs: which refuse reasoning sent back, pictures
/// or an effort. One endpoint serves models with different chat templates, so it is kept per model.
pub fn learned(endpoint: &str) -> Arc<blablador_engine::openai::Learned> {
    static ALL: std::sync::OnceLock<Mutex<HashMap<String, Arc<blablador_engine::openai::Learned>>>> = std::sync::OnceLock::new();
    ALL.get_or_init(Default::default).lock().unwrap().entry(endpoint.to_string()).or_default().clone()
}

/// A tool of the app's own: its schema, what kind of call it is, and how it runs.
pub struct AppTool {
    pub definition: Value,
    pub kind: Kind,
    pub subject: Option<&'static str>,
    #[allow(clippy::type_complexity)]
    pub run: Box<dyn Fn(&Value) -> ToolOutput + Send + Sync>,
}

impl Tool for AppTool {
    fn name(&self) -> &str {
        self.definition["function"]["name"].as_str().unwrap_or_default()
    }
    fn description(&self) -> &str {
        self.definition["function"]["description"].as_str().unwrap_or_default()
    }
    fn parameters(&self) -> Value {
        self.definition["function"]["parameters"].clone()
    }
    fn kind(&self, _args: &Value) -> Kind {
        self.kind
    }
    fn subject(&self, args: &Value) -> Option<String> {
        self.subject.and_then(|key| args[key].as_str()).map(String::from)
    }
    fn run(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        (self.run)(args)
    }
}

fn output(result: anyhow::Result<String>) -> ToolOutput {
    match result {
        Ok(text) => ToolOutput::ok(text),
        Err(error) => ToolOutput::err(format!("{error:#}")),
    }
}

/// The shell tool of the app's agent mode: a command in the workspace, two minutes at most, its output's start and end.
pub fn bash_tool(handle: Handle, folder: PathBuf) -> AppTool {
    AppTool {
        definition: json!({"type": "function", "function": {
            "name": "bash",
            "description": "Run a shell command in the workspace folder and get its output and exit status. Long output keeps its start and end, and the whole of it is saved to a file whose path the result gives. At most two minutes. Not for interactive programs. To find files or text use glob and grep, to see a file use read.",
            "parameters": {"type": "object", "properties": {"command": {"type": "string"}}, "required": ["command"]}
        }}),
        kind: Kind::Exec,
        subject: Some("command"),
        run: Box::new(move |args| {
            let command = args["command"].as_str().unwrap_or("").to_string();
            if command.trim().is_empty() {
                return ToolOutput::err("Give a command.");
            }
            output(handle.block_on(crate::tools::run_command(&command, &folder)))
        }),
    }
}

/// The way into agent mode from a normal chat: the model asks, the user picks a folder or says not now. The chat
/// never switches without that answer.
pub const WORK_TOOL: &str = "work_on_folder";
/// What a chat outside agent mode is told, so a model asks for a folder instead of promising to copy a file it can't
/// touch. The same words as the Mac app's `WorkOnFolder.systemPrompt`.
pub const NO_FOLDER_PROMPT: &str = "In this chat you can't read, write, copy or move the user's files or run commands. When a request needs that (saving or copying a file somewhere, opening a folder, running something), call work_on_folder right away instead of saying you will do it; if the user says not now, say plainly what they can do themselves. Never write that you are copying, saving or running something without a tool doing it.";

pub fn work_tool_schema() -> Value {
    json!({"type": "function", "function": {
        "name": WORK_TOOL,
        "description": "Ask the user to switch this chat to agent mode, to work with files or run commands in a folder. Use only when the request needs them.",
        "parameters": {"type": "object", "properties": {
            "path": {"type": "string", "description": "A folder the user named, if any."},
            "reason": {"type": "string", "description": "One short sentence on what you would do there."}
        }, "required": ["reason"]}
    }})
}

pub const WORK_DECLINED: &str = "The user said not now: this chat has no folder. Answer as well as you can without files or commands, and don't ask for a folder again for this request.";

pub fn work_accepted(folder: &Path) -> String {
    format!("The user chose {}. This chat is now in agent mode with tools for files and commands there. Carry on with the request.", folder.display())
}

/// The folder to suggest: one the model passed if it exists, else the last folder an agent worked in.
pub fn folder_suggestion(path: Option<&str>, last: Option<&Path>) -> Option<PathBuf> {
    let given = path.map(str::trim).filter(|p| !p.is_empty()).map(|p| match p.strip_prefix("~/") {
        Some(rest) => std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(rest)).unwrap_or_else(|| PathBuf::from(p)),
        None => PathBuf::from(p),
    });
    [given, last.map(Path::to_path_buf)].into_iter().flatten().find(|p| p.is_absolute() && p.is_dir())
}

/// The tools agent mode adds: bla's file tools and a shell, in the folder.
pub fn workspace_tools(handle: &Handle, folder: &Path) -> Vec<Arc<dyn Tool>> {
    let mut tools: Vec<Arc<dyn Tool>> = blablador_engine::files::file_tools(Arc::new(blablador_engine::files::Seen::default()));
    tools.push(Arc::new(blablador_engine::search::Glob));
    tools.push(Arc::new(blablador_engine::search::Grep));
    tools.push(Arc::new(bash_tool(handle.clone(), folder.to_path_buf())));
    tools
}

/// The schemas sent for these tools, with `end_voice` while talking.
pub fn schemas(tools: &[Arc<dyn Tool>], spoken: bool) -> Vec<Value> {
    let mut schemas: Vec<Value> = tools.iter().map(|t| json!({"type": "function", "function": {"name": t.name(), "description": t.description(), "parameters": t.parameters()}})).collect();
    if spoken {
        // Ending the conversation is said in the user's own words, so the model decides it (as in bla).
        schemas.push(json!({
            "type": "function",
            "function": {"name": crate::audio::END_TOOL, "description": crate::audio::END_TOOL_DESCRIPTION, "parameters": {"type": "object", "properties": {}}}
        }));
    }
    schemas
}

/// What the agent mode's system prompt adds: where the work happens and how.
pub fn workspace_prompt(folder: &Path) -> String {
    let shell = if cfg!(windows) { "bash runs through cmd.exe on this Windows machine, so give it cmd commands." } else { "bash runs through the system shell." };
    format!(
        "\n\nYou can work in the folder {} with tools: find files with glob, search text with grep, read files with read, \
         change them with edit (old_text must match the file exactly, once) or write (new files and complete rewrites), \
         and run programs, builds and tests with bash ({shell}). Paths are relative to that folder; files outside it are \
         not reachable. Explore before you change, make the smallest change that does the job, and verify it by running \
         something. Change files only when asked to.",
        folder.display()
    )
}

/// The reply on screen, as the engine streams it.
pub struct Screen {
    pub chat: Uuid,
    pub events: Events,
    pub reply: Arc<Mutex<Message>>,
    pub cancel: Arc<AtomicBool>,
    /// The answer as it stood before this model request, and this request's text so far.
    before: String,
    round: String,
    reasoning_before: String,
    round_reasoning: String,
    round_done: bool,
    shown: Instant,
}

impl Screen {
    pub fn new(chat: Uuid, events: Events, reply: Arc<Mutex<Message>>, cancel: Arc<AtomicBool>) -> Screen {
        let (before, reasoning_before) = {
            let r = reply.lock().unwrap();
            (r.content.clone(), r.reasoning.clone())
        };
        Screen { chat, events, reply, cancel, before, round: String::new(), reasoning_before, round_reasoning: String::new(), round_done: false, shown: Instant::now() - STREAM_INTERVAL }
    }

    fn show(&mut self, force: bool) {
        if self.cancel.load(Ordering::Relaxed) || (!force && self.shown.elapsed() < STREAM_INTERVAL) {
            return;
        }
        self.shown = Instant::now();
        let message = self.reply.lock().unwrap().clone();
        self.events.send(Event::Reply { chat: self.chat, message });
    }

    /// A new model request's first words: what the last one wrote stays.
    fn start_round(&mut self) {
        if self.round_done {
            let r = self.reply.lock().unwrap();
            self.before = r.content.clone();
            self.reasoning_before = r.reasoning.clone();
            drop(r);
            self.round.clear();
            self.round_reasoning.clear();
            self.round_done = false;
        }
    }

    fn redraw(&mut self) {
        let (thinking, answer) = chat::split_thinking(&self.round);
        let mut r = self.reply.lock().unwrap();
        r.status = None;
        r.content = self.before.clone() + &answer;
        r.reasoning = chat::joined(&self.reasoning_before, &(self.round_reasoning.clone() + &thinking));
    }
}

impl EngineEvents for Screen {
    fn text(&mut self, text: &str) {
        self.start_round();
        self.round.push_str(text);
        self.redraw();
        self.show(false);
    }

    fn thinking(&mut self, text: &str) {
        self.start_round();
        self.round_reasoning.push_str(text);
        self.redraw();
        self.show(false);
    }

    fn end_reply(&mut self) {
        self.round_done = true;
        self.show(true);
    }

    fn tool_start(&mut self, _name: &str, _summary: &str) {
        // Preambles like "Let me look that up" are status, not part of the answer.
        if !self.round.is_empty() {
            self.round.clear();
            self.reply.lock().unwrap().content = self.before.clone();
        }
    }

    fn tool_end(&mut self, name: &str, output: &ToolOutput) {
        {
            let mut r = self.reply.lock().unwrap();
            if let Some(step) = r.steps.iter_mut().find(|s| s.tool == name && s.state == StepState::Running) {
                step.result = output.content.chars().take(4_000).collect();
                step.state = if output.is_error { StepState::Failed } else { StepState::Done };
            }
            r.status = Some(chat::potato_verb());
        }
        self.show(true);
    }

    fn approve(&mut self, _name: &str, _summary: &str, _reason: &str) -> blablador_engine::turn::Approval {
        // The app asks in its own words, in `Seat::ask`.
        blablador_engine::turn::Approval::No
    }

    fn notice(&mut self, text: &str) {
        // "↻ …" is progress, shown while it lasts; any other notice says how the reply ended, and stays with it.
        if !text.starts_with('↻') {
            self.reply.lock().unwrap().notice = Some(text.to_string());
        }
        self.reply.lock().unwrap().status = Some(text.to_string());
        self.show(true);
    }

    fn usage(&mut self, usage: &Usage) {
        let mut r = self.reply.lock().unwrap();
        let (p, c) = r.tokens.unwrap_or((0, 0));
        r.tokens = Some((p + usage.input, c + usage.output));
    }
}

/// The desktop's side of a turn: the conversation, its tools and its permission rules.
pub struct Seat {
    pub chat: Uuid,
    pub events: Events,
    pub reply: Arc<Mutex<Message>>,
    pub messages: Vec<llm::Message>,
    pub tools: Vec<Arc<dyn Tool>>,
    /// Where file tools and commands run: the workspace in agent mode, else nowhere useful.
    pub cwd: PathBuf,
    pub workspace: Option<PathBuf>,
    pub ask_mode: String,
    pub commands_allowed: bool,
    pub seen: blablador_models::outside::Seen,
    /// The reply read outside content: web pages, files, command output, a server's answer.
    pub outside: bool,
    pub mcp: crate::mcp::Library,
    pub connected: Vec<crate::mcp::Tool>,
    pub spoken: bool,
    pub talk: u64,
    pub aside_questions: Arc<Mutex<HashMap<Uuid, Vec<String>>>>,
    pub provider: Arc<dyn llm::Provider>,
    pub model: String,
    /// The endpoint's own token count, and for how many messages it was taken.
    pub measured: Option<(u64, usize)>,
    /// Output tokens and seconds of streaming after the first token, over the turn's requests.
    pub out_tokens: u64,
    pub streaming_secs: f64,
    /// The size at which compaction last didn't help: no new try until the conversation grows past it.
    pub gave_up_at: u64,
    /// The last folder an agent worked in, suggested when the model asks for one (`work_on_folder`).
    pub last_folder: Option<PathBuf>,
    /// The schemas from the next request on, once the turn switched to agent mode; None: the turn's own.
    pub switched: Option<Vec<Value>>,
}

const FILE_TOOLS: [&str; 5] = ["read", "write", "edit", "glob", "grep"];

impl Seat {
    /// `work_on_folder`: asks the user, and only on their yes turns this reply into an agent turn in that folder.
    fn work_on_folder(&mut self, arguments: &str) -> ToolOutput {
        let args: Value = serde_json::from_str(arguments).unwrap_or_default();
        if let Some(folder) = &self.workspace {
            return ToolOutput::ok(format!("This chat already works in {}.", folder.display()));
        }
        let suggested = folder_suggestion(args["path"].as_str(), self.last_folder.as_deref());
        let reason = args["reason"].as_str().unwrap_or("").trim().to_string();
        self.reply.lock().unwrap().status = Some("Waiting for your answer…".into());
        let (sender, receiver) = oneshot::channel();
        self.events.send(Event::FolderOffer { chat: self.chat, reason, suggested, reply: sender });
        // Stopping the reply drops the question: a no.
        let Some(folder) = receiver.blocking_recv().ok().flatten().filter(|f| f.is_dir()) else {
            self.step(WORK_TOOL, &args, StepState::Denied, WORK_DECLINED);
            return ToolOutput::ok(WORK_DECLINED);
        };
        let handle = Handle::current();
        self.tools.extend(workspace_tools(&handle, &folder));
        self.switched = Some(schemas(&self.tools, self.spoken));
        self.cwd = folder.clone();
        self.workspace = Some(folder.clone());
        self.outside = true;
        let text = work_accepted(&folder);
        self.step(WORK_TOOL, &args, StepState::Done, &text);
        ToolOutput::ok(text + &workspace_prompt(&folder))
    }

    /// Waits for the user's answer to a question in the window. Stopping the reply drops the question: a no.
    fn asked(&self, ask: Ask) -> Approval {
        let (sender, receiver) = oneshot::channel();
        self.events.send(Event::Approval { chat: self.chat, ask, reply: sender });
        receiver.blocking_recv().unwrap_or(Approval::Deny)
    }

    fn step(&self, tool: &str, args: &Value, state: StepState, result: &str) {
        let mut r = self.reply.lock().unwrap();
        r.steps.push(Step { id: Uuid::new_v4(), tool: tool.into(), arguments: args.to_string(), result: result.into(), state });
    }

    /// The path a file tool names, inside the workspace once links are followed; None when it leads out of it.
    fn inside(&self, args: &Value) -> Option<PathBuf> {
        let folder = self.workspace.as_ref()?;
        let given = args["path"].as_str().or(args["file_path"].as_str()).filter(|p| !p.trim().is_empty()).unwrap_or(".");
        let path = blablador_engine::util::resolve(folder, given);
        blablador_engine::util::inside(folder, &path).then_some(path)
    }

    fn compact_if_needed(&mut self) {
        let ratio = BYTES_PER_TOKEN;
        let reasoning = self.provider.takes_reasoning(&self.model);
        let (measured, at) = self.measured.map_or((None, 0), |(m, at)| (Some(m), at));
        let used = blablador_engine::compaction::used_tokens(measured, at, ratio, &self.messages, 0, reasoning);
        // No model has a window this small, so the model list need not be asked.
        if used < 6_000 {
            return;
        }
        let window = blablador_engine::context::resolve(&self.model, self.provider.context_length(&self.model));
        let limit = (window as f64 * COMPACT_AT) as u64;
        if used <= limit || used <= self.gave_up_at + self.gave_up_at / 5 {
            return;
        }
        self.reply.lock().unwrap().status = Some("Compacting the conversation…".into());
        let fitted = blablador_engine::compaction::fit(self.provider.as_ref(), &self.model, &mut self.messages, measured, at, ratio, limit);
        // The endpoint's count was for the messages as they were.
        self.measured = None;
        if let blablador_engine::compaction::Fitted::Compacted { ok, after, trimmed } = fitted {
            if !ok || (after > limit && trimmed == 0) {
                self.gave_up_at = used.max(after);
            }
        }
    }
}

impl Harness for Seat {
    fn messages(&self) -> &[llm::Message] {
        &self.messages
    }

    fn push(&mut self, message: llm::Message) {
        self.messages.push(message);
    }

    fn tools(&self) -> &[Arc<dyn Tool>] {
        &self.tools
    }

    fn cwd(&self) -> &Path {
        &self.cwd
    }

    fn before_request(&mut self) {
        // Questions asked aside meanwhile: not for this answer, and not a reason to abandon it.
        for question in self.aside_questions.lock().unwrap().remove(&self.chat).unwrap_or_default() {
            self.messages.push(llm::Message::note(crate::aside::resume_note(&question)));
        }
        self.compact_if_needed();
    }

    fn request_done(&mut self, done: &RequestDone) {
        if let Some(usage) = done.usage {
            // The last request's messages, less the reply just added to them.
            self.measured = Some((usage.input, self.messages.len()));
        }
        let Some(first) = done.first else { return };
        let mut r = self.reply.lock().unwrap();
        if r.first_token_secs.is_none() {
            r.first_token_secs = Some(first.as_secs_f64());
        }
        self.streaming_secs += done.streaming.as_secs_f64();
        self.out_tokens += done.usage.map(|u| u.output).filter(|t| *t > 0).unwrap_or_else(|| crate::timing::estimate_tokens(done.chars));
        r.tokens_per_sec = crate::timing::tokens_per_sec(self.out_tokens, self.streaming_secs);
    }

    fn schemas(&self) -> Option<Vec<Value>> {
        self.switched.clone()
    }

    fn intercept(&mut self, call: &ToolCall) -> Option<ToolOutput> {
        if blablador_engine::calls::bare_name(&call.name) == WORK_TOOL {
            return Some(self.work_on_folder(&call.arguments));
        }
        if blablador_engine::calls::bare_name(&call.name) != crate::audio::END_TOOL {
            return None;
        }
        // Only a spoken answer can end talking, and only in its own chat.
        if self.spoken {
            self.events.send(Event::EndTalk(self.chat, self.talk));
        }
        Some(ToolOutput::ok("Talking ends when this answer has been said. Say a one-line goodbye, nothing more."))
    }

    fn pre_tool(&mut self, tool: &dyn Tool, args: &mut Value) -> Decision {
        let name = tool.name();
        let yolo = self.ask_mode == "yolo";
        match name {
            "remember" | "forget" if self.outside => {
                // Text from the web or a file could otherwise plant memories.
                self.events.send(Event::MemoryRefused { chat: self.chat });
                let why = "memory is locked in this chat because it read web pages, files or command output. Ask the user to tell you directly, or to unlock memory for this chat above the message box.";
                self.step(name, args, StepState::Denied, why);
                Decision::Deny(why.into())
            }
            "read_page" => {
                let url = args["url"].as_str().unwrap_or("").trim().to_string();
                if self.seen.read && !yolo && !self.seen.knows(&url) {
                    Decision::Ask(String::new())
                } else {
                    Decision::Allow
                }
            }
            "bash" => {
                let Some(folder) = &self.workspace else { return Decision::Deny("running commands is turned off.".into()) };
                let command = args["command"].as_str().unwrap_or("");
                // The same rules as bla: default asks only before what can't be undone, careful lets only looking
                // through. Once the chat has read outside content, default asks like careful.
                let dangerous = !yolo && blablador_models::shell::dangerous(command, folder);
                let changes = !yolo && (self.ask_mode == "careful" || self.seen.read) && !blablador_models::shell::looks_only(command, folder, false);
                // "Allow for this chat" never covers what can't be undone.
                if dangerous || (changes && !self.commands_allowed) {
                    Decision::Ask(String::new())
                } else {
                    Decision::Allow
                }
            }
            n if FILE_TOOLS.contains(&n) => {
                // The file tools reach the workspace only, symlinks followed.
                if self.inside(args).is_none() {
                    let why = "that path is outside the workspace folder; the file tools reach only the workspace.";
                    self.step(name, args, StepState::Denied, why);
                    return Decision::Deny(why.into());
                }
                let writes = matches!(n, "write" | "edit");
                // A change asks as a command that changes something does: in careful mode, and once the chat has read
                // outside content, unless the user allowed changes for this chat.
                if writes && !yolo && (self.ask_mode == "careful" || self.seen.read) && !self.commands_allowed {
                    Decision::Ask(String::new())
                } else {
                    Decision::Allow
                }
            }
            n => match self.connected.iter().find(|t| t.qualified == n) {
                // Its first call asks for the whole server: for this session, or always.
                Some(tool) if !self.mcp.is_allowed(tool.server) => Decision::Ask(String::new()),
                _ => Decision::Allow,
            },
        }
    }

    fn ask(&mut self, tool: &dyn Tool, args: &Value, _reason: &str, _events: &mut dyn EngineEvents) -> bool {
        let name = tool.name();
        let allowed = match name {
            "read_page" => self.asked(Ask::Page { url: args["url"].as_str().unwrap_or("").trim().to_string() }) != Approval::Deny,
            "bash" => {
                let folder = self.workspace.clone().unwrap_or_default();
                let command = args["command"].as_str().unwrap_or("").to_string();
                let dangerous = blablador_models::shell::dangerous(&command, &folder);
                match self.asked(Ask::Command { command, folder: folder.display().to_string() }) {
                    Approval::Deny => false,
                    Approval::AllowForChat if !dangerous => {
                        self.commands_allowed = true;
                        true
                    }
                    _ => true,
                }
            }
            "write" | "edit" => {
                let folder = self.workspace.clone().unwrap_or_default();
                let path = args["path"].as_str().or(args["file_path"].as_str()).unwrap_or("").to_string();
                match self.asked(Ask::File { action: name.to_string(), path, folder: folder.display().to_string() }) {
                    Approval::Deny => false,
                    Approval::AllowForChat => {
                        self.commands_allowed = true;
                        true
                    }
                    _ => true,
                }
            }
            n => match self.connected.iter().find(|t| t.qualified == n).cloned() {
                Some(tool) => {
                    let ask = Ask::Server { id: tool.server, name: tool.server_name.clone(), tool: tool.name.clone(), arguments: serde_json::to_string_pretty(args).unwrap_or_default() };
                    match self.asked(ask) {
                        Approval::AllowForSession => {
                            self.mcp.allow_for_session(tool.server);
                            true
                        }
                        Approval::AllowAlways => {
                            self.mcp.set_always(tool.server, true);
                            true
                        }
                        Approval::Allow | Approval::AllowForChat => true,
                        Approval::Deny => false,
                    }
                }
                None => false,
            },
        };
        if !allowed {
            self.step(name, args, StepState::Denied, "");
        }
        allowed
    }

    fn tool_started(&mut self, tool: &dyn Tool, args: &Value) {
        let status = status(tool.name(), args, &self.connected);
        let message = {
            let mut r = self.reply.lock().unwrap();
            r.steps.push(Step { id: Uuid::new_v4(), tool: tool.name().into(), arguments: args.to_string(), result: String::new(), state: StepState::Running });
            r.status = Some(status);
            r.clone()
        };
        self.events.send(Event::Reply { chat: self.chat, message });
    }

    fn post_tool(&mut self, tool: &dyn Tool, args: &Value, output: &mut ToolOutput) {
        let name = tool.name();
        let arguments = args.to_string();
        self.seen.call(name, &arguments);
        self.seen.result(name, &arguments, &output.content);
        let connected = self.connected.iter().any(|t| t.qualified == name);
        if connected {
            self.seen.read = true;
        }
        // What came from outside the chat: the web, a server, the workspace's files and commands.
        if connected || matches!(name, "web_search" | "read_page" | "bash" | "read" | "grep" | "glob") {
            self.outside = true;
        }
    }
}

/// What the reply says it is doing.
pub fn status(tool: &str, arguments: &Value, connected: &[crate::mcp::Tool]) -> String {
    let text = |key: &str| arguments[key].as_str().unwrap_or("").to_string();
    if let Some(t) = connected.iter().find(|t| t.qualified == tool) {
        return format!("Using {}: {}…", t.server_name, t.name);
    }
    match tool {
        "web_search" => format!("Searching the web for “{}”…", text("query")),
        "read_page" => format!("Reading {}…", text("url")),
        "remember" => "Remembering…".into(),
        "forget" => "Forgetting…".into(),
        "search_chats" => "Looking through earlier chats…".into(),
        "bash" => format!("Running {}…", text("command")),
        "read" => format!("Reading {}…", text("path")),
        "write" | "edit" => format!("Changing {}…", text("path")),
        "glob" | "grep" => format!("Searching for {}…", text("pattern")),
        "generate_image" => format!("Creating image with {}…", crate::media::image_model()),
        _ => format!("Using {tool}…"),
    }
}

/// The chat so far as the engine's messages: each earlier answer with the tool steps it took, so a follow-up knows
/// what was looked at and run.
pub fn history(messages: &[Message]) -> Vec<llm::Message> {
    let mut out = Vec::new();
    for m in messages.iter().filter(|m| m.error.is_none() || m.role == Role::User) {
        let content = chat::wire(m)["content"].as_str().unwrap_or_default().to_string();
        if m.role == Role::User {
            out.push(llm::Message::user(content));
            continue;
        }
        let steps: Vec<&Step> = m.steps.iter().filter(|s| s.state != StepState::Running).collect();
        if !steps.is_empty() {
            let mut called = llm::Message::assistant_text("");
            called.tool_calls = steps.iter().map(|s| ToolCall { id: format!("step_{}", s.id.simple()), name: s.tool.clone(), arguments: s.arguments.clone() }).collect();
            out.push(called);
            for s in &steps {
                let result = match s.state {
                    StepState::Denied if s.result.is_empty() => "The user declined this tool call.".to_string(),
                    _ => s.result.clone(),
                };
                out.push(llm::Message::tool(&format!("step_{}", s.id.simple()), result));
            }
        }
        if !content.trim().is_empty() {
            out.push(llm::Message::assistant_text(content));
        }
    }
    out
}

/// The app's own tools for this turn, as the settings and the endpoint allow.
#[allow(clippy::too_many_arguments)]
pub fn app_tools(
    handle: &Handle,
    api: &Api,
    settings: &crate::model::Settings,
    draws: bool,
    memory: &Arc<Mutex<MemoryStore>>,
    other_chats: Vec<Conversation>,
    connected: &[crate::mcp::Tool],
    mcp: &crate::mcp::Library,
    workspace: Option<&PathBuf>,
    reply: &Arc<Mutex<Message>>,
    question: &str,
    events: &Events,
) -> Vec<Arc<dyn Tool>> {
    let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
    if settings.web_search {
        let h = handle.clone();
        tools.push(Arc::new(AppTool { definition: crate::tools::web_search_tool(), kind: Kind::Read, subject: Some("query"), run: Box::new(move |a| output(h.block_on(crate::tools::web_search(a)))) }));
        let h = handle.clone();
        tools.push(Arc::new(AppTool { definition: crate::tools::read_page_tool(), kind: Kind::Read, subject: Some("url"), run: Box::new(move |a| output(h.block_on(crate::tools::read_page(a)))) }));
    }
    if settings.memory {
        let (store, ev) = (memory.clone(), events.clone());
        tools.push(Arc::new(AppTool {
            definition: crate::tools::remember_tool(),
            kind: Kind::Internal,
            subject: None,
            run: Box::new(move |a| {
                let fact = a["fact"].as_str().unwrap_or("");
                let added = store.lock().unwrap().add(fact);
                ev.send(Event::MemoriesChanged);
                ToolOutput::ok(if added { format!("Remembered: {fact}") } else { "Already remembered.".into() })
            }),
        }));
        let (store, ev) = (memory.clone(), events.clone());
        tools.push(Arc::new(AppTool {
            definition: crate::tools::forget_tool(),
            kind: Kind::Internal,
            subject: None,
            run: Box::new(move |a| {
                let number = a["number"].as_u64().or_else(|| a["number"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0);
                let removed = store.lock().unwrap().forget(number as usize);
                ev.send(Event::MemoriesChanged);
                ToolOutput::ok(removed.map_or(format!("There is no memory number {number}."), |m| format!("Forgot: {}", m.text)))
            }),
        }));
    }
    if settings.search_chats {
        tools.push(Arc::new(AppTool {
            definition: crate::tools::search_chats_tool(),
            kind: Kind::Read,
            subject: Some("query"),
            run: Box::new(move |a| ToolOutput::ok(crate::tools::search_chats(a["query"].as_str().unwrap_or(""), &other_chats))),
        }));
    }
    if draws {
        let (h, api, reply, question) = (handle.clone(), api.clone(), reply.clone(), question.to_string());
        tools.push(Arc::new(AppTool {
            definition: crate::tools::generate_image_tool(),
            kind: Kind::Write,
            subject: None,
            run: Box::new(move |a| {
                // The picture goes into the reply itself, shown above the answer and kept with the chat.
                let prompt = a["prompt"].as_str().unwrap_or("").trim().to_string();
                match h.block_on(crate::media::generate_image(&api, if prompt.is_empty() { &question } else { &prompt })) {
                    Ok(bytes) => {
                        reply.lock().unwrap().images.push(crate::media::save(&bytes, crate::media::picture_extension(&bytes)));
                        ToolOutput::ok("The image was created and is shown to the user with your answer. Say in a sentence what it shows; don't describe how to make it.")
                    }
                    Err(error) => ToolOutput::err(format!("{error:#}")),
                }
            }),
        }));
    }
    for tool in connected {
        let (h, library, t) = (handle.clone(), mcp.clone(), tool.clone());
        tools.push(Arc::new(AppTool {
            definition: tool.definition(),
            kind: Kind::Exec,
            subject: None,
            run: Box::new(move |a| match h.block_on(library.call(&t, a)) {
                Ok((text, failed)) => ToolOutput { content: text, is_error: failed, images: Vec::new(), shown: None },
                Err(error) => ToolOutput::err(format!("{error:#}")),
            }),
        }));
    }
    if let Some(folder) = workspace {
        // Agent mode: bla's file tools and a shell, in the workspace.
        tools.extend(workspace_tools(handle, folder));
    }
    tools
}
