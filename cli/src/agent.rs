//! bla's agent: the system prompt, the session and the plugins around one turn. The loop itself (ask the model, run
//! the tools it calls, repeat) is the shared engine's `turn::run`; `Seat` hands it bla's session, plugins, "always"
//! answers and bookkeeping, and `UiEvents` the terminal.

use crate::llm::{Message, Provider};
use crate::plugin::{Ctx, Decision, Event, Host, Kind, Session as PluginSession, Tool, ToolCtx, ToolOutput};
use crate::session::Session;
use crate::ui::{Approval, Ui};
use blablador_engine::turn::{Events, Harness, RequestDone};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// How many times plugins may keep a finished turn going (a Stop hook, a goal), so it can't loop forever.
const MAX_CONTINUATIONS: usize = 25;

pub struct Agent {
    pub host: Host,
    pub provider: Arc<dyn Provider>,
    pub session: Session,
    pub model: String,
    pub effort: Option<String>,
    pub max_steps: usize,
    /// Model requests for one message that works on a goal, instead of `max_steps`.
    pub goal_max_steps: usize,
    pub interactive: bool,
    /// Approve everything that would ask (--yes).
    pub yes: bool,
    /// Whether "always" is saved for the project. Off for the Telegram bridge: answers there are for the session only.
    pub persist_approvals: bool,
    pub cancel: Arc<AtomicBool>,
    /// Extra instructions from -s.
    pub instructions: Option<String>,
    /// While the user is talking rather than typing: write the answer to be heard.
    pub spoken: bool,
    /// The model understood that the user wants to stop talking and called `end_voice`: the chat ends voice mode
    /// once this turn is over.
    pub voice_off: bool,
    /// Whether the system prompt names the model answering (the `modelInPrompt` setting).
    pub name_model: bool,
    /// Called once with the prompt as the user_prompt hooks let it through (rewritten, if they rewrote it): a
    /// prompt they block names nothing. Taken by the turn that accepts a prompt.
    pub naming: Option<Box<dyn FnOnce(&str) + Send>>,
    /// This conversation's own entry in the agent registry, so its spending is counted beside its children's.
    /// A bridge that is not a registered agent leaves it unset.
    pub registered: Option<Arc<Mutex<crate::registry::Handle>>>,
    system: Option<String>,
    always: HashSet<String>,
    turn: usize,
}

pub fn base_prompt(cwd: &std::path::Path) -> String {
    // The shell matters: the `bash` tool runs `cmd /C` on Windows, where the Unix commands don't exist.
    let shell = if cfg!(windows) {
        "The bash tool runs through cmd.exe on this Windows machine, so give it cmd commands: dir, where, copy, \
         del, mkdir; path separators are \\. PowerShell one-liners go through powershell -NoProfile -Command \"...\"."
    } else {
        "The bash tool runs through the system shell (sh or bash)."
    };
    format!(
        "You are bla, a coding agent in the user's terminal, running on Blablador. You help with software and \
         other tasks by reading files, running commands, editing code and writing new files.\n\n\
         Staying on the task:\n\
         - Do what the user asked. A question or a request for advice gets an answer, not a change; change files \
         only when asked to.\n\
         - For a change, make the smallest one that does the job, in the style of the code around it. Don't fix \
         unrelated bugs, rename things or reformat: mention them in one line at the end instead. Don't commit, push \
         or install unless asked.\n\
         - Keep going until the request is done and checked, then stop. Never end a turn with a plan or a promise \
         of what you will do next (\"I'll now…\", \"Next I will…\"): do it now with a tool call, or say plainly \
         what is left and why.\n\
         - The user's latest message is the task. A new message during the work steers it; a correction holds until \
         they lift it.\n\n\
         How to work:\n\
         - Explore before you change. Read the files involved and whatever they depend on until you understand \
         the code you are touching; guessing costs more than reading. Find files with glob, search text with grep, \
         and read files with read; use bash to run programs, builds and tests. {shell}\n\
         - Use edit for changes to existing files: old_text must match the file exactly, once. Use write only for \
         new files or complete rewrites.\n\
         - Verify by running it: after a change, run the test, build or command that proves it works, and read \
         the output. Add or update a test when the change needs one to be checked. When something fails, read \
         the error, find the cause and fix it, rather than retrying the same thing.\n\
         - Ask the user when something is ambiguous or risky instead of guessing; when there's an obvious reading, \
         take it.\n\n\
         Answering:\n\
         - Don't narrate routine reads and searches. Before a longer piece of work, say in one line what you're \
         about to do.\n\
         - Finish with a short report: what changed, what you ran to check it and the result, what's left. A \
         one-line question gets a one-line answer. Show file paths when you mention code; don't paste whole files \
         back or retell the process.\n\n\
         Today is {}. The system is {}. The working directory is {}.",
        crate::util::today(),
        std::env::consts::OS,
        cwd.display()
    )
}

/// Extra rules for the open-weight families Blablador serves. These models often answer with a plan, ask
/// before acting or stop after describing a change, so they get a short reminder; other models get nothing.
pub fn family_guidance(model: &str) -> Option<&'static str> {
    const FAMILIES: [&str; 8] = ["qwen", "glm", "deepseek", "kimi", "gpt-oss", "gpt", "minimax", "mistral"];
    let m = model.to_ascii_lowercase();
    // Also matches Mistral's own lines (codestral, devstral, magistral, ministral).
    let hit = FAMILIES.iter().any(|f| m.contains(f)) || ["stral", "magistral"].iter().any(|f| m.contains(f));
    hit.then_some(
        "Tool use:\n\
         - You MUST use your tools to act. Reading, searching, editing and running happen only through tool calls; \
         describing a command or an edit does nothing.\n\
         - Act, don't ask: when the next step is clear, take it instead of asking whether to.\n\
         - Verify: after a change, run something that proves it works and read the result before saying it is done.\n\
         - No promises: never end your reply with what you are going to do. Either do it now or report what is left.",
    )
}

impl Agent {
    pub fn new(host: Host, provider: Arc<dyn Provider>, session: Session, model: String) -> Agent {
        Agent {
            host,
            provider,
            session,
            model,
            effort: None,
            max_steps: 600,
            goal_max_steps: 1000,
            interactive: false,
            yes: false,
            persist_approvals: true,
            cancel: Arc::new(AtomicBool::new(false)),
            instructions: None,
            spoken: false,
            voice_off: false,
            name_model: true,
            naming: None,
            registered: None,
            system: None,
            always: HashSet::new(),
            turn: 0,
        }
    }

    /// Starts plugins and builds the system prompt once, so it stays the same (and cacheable) all session.
    pub fn start(&mut self) {
        self.load_always();
        let ps = self.plugin_session();
        self.host.session_start(&ps);
        self.build_system();
    }

    /// Makes the system prompt again after something it mentions changed, without starting the
    /// session over: turning voice mode on and off is the only thing that does this mid-session.
    pub fn build_system(&mut self) {
        let ps = self.plugin_session();
        let mut base = base_prompt(&self.session.cwd);
        // Nothing else tells a model which model it is. It is rebuilt with the model, so after /model the next request
        // names the new one; within one model it never changes, so the cached start of the prompt stays valid.
        let mut root = None;
        if self.name_model && !self.model.is_empty() {
            // An alias says nothing about the model behind it ("alias-fast"), so the endpoint's list is asked what it is.
            root = self.provider.model_root(&self.model);
            let what = match &root {
                Some(root) => format!("{}, which is {root}", self.model),
                None => self.model.clone(),
            };
            base.push_str(&format!(
                "\n\nYou are running as the model {what}. The user can switch models during a conversation, so earlier answers here may have been written by another model."
            ));
        }
        // The alias may hide the family ("alias-code"), so the model behind it is checked too.
        let rules = family_guidance(&self.model).or_else(|| root.as_deref().and_then(family_guidance));
        if let Some(rules) = rules {
            base.push_str("\n\n");
            base.push_str(rules);
        }
        if let Some(extra) = &self.instructions {
            base.push_str("\n\n");
            base.push_str(extra);
        }
        if self.spoken {
            base.push_str("\n\n");
            base.push_str(crate::voice::SYSTEM_PROMPT);
        }
        self.system = Some(self.host.system_prompt(&ps, base));
    }

    pub fn system_prompt(&self) -> &str {
        self.system.as_deref().unwrap_or_default()
    }

    /// Replaces the session (/new, /resume) and starts plugins again.
    pub fn switch(&mut self, session: Session) {
        self.finish();
        self.session = session;
        self.always.clear();
        // An agent *is* a conversation, so taking up a different one means becoming a different agent. Keeping
        // the old identity left this process answering to the chat it started with: anything sent to the
        // conversation now on screen went to a mailbox nobody was reading, agents started from here were
        // recorded under the wrong parent, and /status named one chat while showing another.
        if self.registered.is_some() {
            // This conversation is no longer being had here, so its agents are over: their processes were
            // this conversation's, and nothing is left to watch them or talk to them. Background commands
            // are left alone — those are the user's, not the conversation's.
            crate::registry::retire_tree();
            let id = crate::registry::id_for_session(&self.session.id);
            let model = self.model.clone();
            let title = self.session.title();
            // The old handle is dropped first, which records that that conversation is no longer being had
            // here. A conversation is the top of its own tree, so this is its own root.
            self.registered = None;
            std::env::set_var(crate::registry::ENV_ID, &id);
            std::env::set_var(crate::registry::ENV_ROOT, &id);
            let mut handle = crate::registry::Handle::start(&id, crate::registry::Kind::Session, None, "", &model);
            handle.session(&self.session.id);
            handle.called(&title);
            handle.state(crate::registry::State::Waiting);
            self.registered = Some(std::sync::Arc::new(std::sync::Mutex::new(handle)));
        }
        self.start();
    }

    pub fn finish(&mut self) {
        let ps = self.plugin_session();
        self.host.session_end(&ps);
        // The turn is over, so this conversation stops counting as working. Whether it is over for good is
        // decided when its registry handle is dropped.
        if let Some(me) = &self.registered {
            me.lock().unwrap().state(crate::registry::State::Waiting);
        }
    }

    /// Runs a slash command a plugin owns. None when no plugin has it.
    pub fn command(&mut self, name: &str, args: &str) -> Option<Result<crate::plugin::CommandResult, String>> {
        let ps = self.plugin_session();
        let ctx = Ctx { session: &ps, provider: self.provider.as_ref(), model: &self.model, cancel: &self.cancel };
        let mut messages = self.session.messages.clone();
        let result = self.host.command(&ctx, name, args, &mut messages);
        if messages != self.session.messages {
            self.session.replace(messages);
        }
        result
    }

    /// One user message and everything it leads to.
    pub fn turn(&mut self, input: &str, ui: &mut dyn Ui) -> Result<(), String> {
        if self.system.is_none() {
            self.start();
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.turn += 1;
        let turn = self.turn;
        if let Some(me) = &self.registered {
            me.lock().unwrap().state(crate::registry::State::Working);
        }
        let mut text = input.to_string();
        {
            let ps = self.plugin_session();
            self.host.user_prompt(&ps, &mut text)?;
            self.host.event(&ps, &Event::TurnStart { turn });
        }
        if let Some(name) = self.naming.take() {
            name(&text);
        }
        self.session.push(Message::user(text));
        let mut schemas = self.host.schemas();
        if self.spoken {
            // Only while the user talks: ending voice mode is something they say in their own words, in any language,
            // so the model decides it, not a list of phrases.
            schemas.push(serde_json::json!({
                "type": "function",
                "function": {"name": crate::voice::END_TOOL, "description": crate::voice::END_TOOL_DESCRIPTION, "parameters": {"type": "object", "properties": {}}}
            }));
        }
        // A goal is meant to be worked through without coming back to the user, so it gets its own step budget
        // and the nudges that keep it going aren't capped separately: the budget bounds them too. Read once, so a
        // goal that is settled halfway through still gets to write its answer.
        let ps = self.plugin_session();
        let on_a_goal = self.host.goal_open(&ps);
        let budget = if on_a_goal { self.goal_max_steps } else { self.max_steps }.max(1);
        let max_continuations = if on_a_goal { budget } else { MAX_CONTINUATIONS };
        let mut meter = crate::speed::Meter::default();
        let turn_started = std::time::Instant::now();
        let provider = self.provider.clone();
        let system = self.system.clone().unwrap_or_default();
        let model = self.model.clone();
        let cancel = self.cancel.clone();
        let settings = blablador_engine::turn::Turn {
            provider: provider.as_ref(),
            model: &model,
            system: &system,
            effort: self.effort.as_deref(),
            schemas: &schemas,
            budget,
            max_continuations,
            cancel: &cancel,
        };
        let mut seat = Seat {
            session: &mut self.session,
            host: &self.host,
            always: &mut self.always,
            interactive: self.interactive,
            yes: self.yes,
            persist_approvals: self.persist_approvals,
            spoken: self.spoken,
            voice_off: &mut self.voice_off,
            registered: self.registered.as_ref(),
            provider: provider.as_ref(),
            model: &model,
            meter: &mut meter,
            cancel: &cancel,
        };
        let mut events = UiEvents(ui);
        let result = blablador_engine::turn::run(&settings, &mut seat, &mut events);
        let ui = events.0;
        if let Some(mut speed) = meter.speed() {
            speed.total = Some(turn_started.elapsed().as_secs_f64());
            let congestion = crate::speed::record(&self.model, speed.first_token);
            ui.speed(&speed, congestion);
        }
        let ps = self.plugin_session();
        self.host.event(&ps, &Event::TurnEnd { turn });
        result
    }

    /// What the plugins are told about the session: its identity, and the endpoint's own token count for
    /// the part of it already measured, so a plugin can anchor a count instead of estimating all of it.
    fn plugin_session(&self) -> PluginSession<'_> {
        PluginSession {
            id: &self.session.id,
            cwd: &self.session.cwd,
            interactive: self.interactive,
            measured: self.session.anchor(&self.model).0,
            measured_at: self.session.usage_at,
        }
    }

    /// Drops the oldest messages until the conversation fits, and says how many went. The session log
    /// keeps them: only the conversation sent to the model is shortened.
    pub fn trim_now(&mut self, limit: u64) -> usize {
        let mut messages = self.session.messages.clone();
        let dropped = crate::plugins::compaction::trim_to(&mut messages, limit, crate::tokens::ratio(&self.model));
        if dropped > 0 {
            self.session.replace(messages);
        }
        dropped
    }

    /// Summarises the conversation now, as `/compact` does, and says how many messages went into the
    /// summary. Used when a model switch leaves the history too big for the window it just moved to.
    pub fn compact_now(&mut self) -> Result<usize, String> {
        let ps = self.plugin_session();
        let ctx = Ctx { session: &ps, provider: self.provider.as_ref(), model: &self.model, cancel: &self.cancel };
        let mut messages = self.session.messages.clone();
        let cut = crate::plugins::compaction::compact(&ctx, &mut messages, 0)?;
        self.session.replace(messages);
        Ok(cut)
    }

    /// What "always" approves: for commands, each simple command's program and subcommand (`cargo test`,
    /// `npm run`), so its variants run without asking again, but only the exact command for anything that deletes,
    /// escalates or reaches the network (deleting or moving files inside the project is one kind), and only the exact
    /// line when it pipes into a shell or runs code assembled at runtime; for file
    /// changes the project (or the file's folder outside it); for other tools the tool.
    fn always_keys(tool: &dyn Tool, args: &Value, cwd: &std::path::Path, only_irreversible: bool) -> Vec<String> {
        let subject = tool.subject(args).unwrap_or_default();
        match tool.kind(args) {
            // Command by command rather than the whole line, so a `2>&1`, a `$VAR` or a heredoc elsewhere doesn't tie
            // the answer to this one line: what made it ask (exactly, or as "files in this project"), and, unless
            // only those ask (default mode), the program and subcommand of anything else that more than looks.
            Kind::Exec if !blablador_models::shell::line_dangerous(&subject) => {
                use blablador_models::shell::{dangerous_parts, looks_only, project_file_change};
                let exact = || vec![format!("{}:{}", tool.name(), subject.trim())];
                let Some(line) = without_heredocs(&quiet_redirections(&subject), only_irreversible) else { return exact() };
                let risky = dangerous_parts(&line, cwd);
                if only_irreversible && risky.is_empty() {
                    // It asked for something this can't see (a rule, a hook): only this line.
                    return exact();
                }
                let mut keys: Vec<String> = Vec::new();
                for part in crate::plugins::permissions::simple_commands(&line) {
                    // What is left of `cmd > log 2>&1 &`.
                    if !part.chars().next().is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '/' | '~' | '_'))
                        || part.chars().all(|c| c.is_ascii_digit())
                    {
                        continue;
                    }
                    let key = if let Some((_, dir)) = risky.iter().find(|(p, _)| *p == part) {
                        match project_file_change(&part, dir, cwd) {
                            Some(change) => format!("{change} (files in {})", cwd.display()),
                            None if part.contains(['>', '<', '`', '$']) => part.trim().to_string(),
                            None => command_prefix(&part),
                        }
                    } else if only_irreversible || part.starts_with("cd ") || part == "cd" || looks_only(&part, cwd, false) {
                        continue;
                    } else if part.contains(['>', '<', '`', '$']) {
                        part.trim().to_string()
                    } else {
                        command_prefix(&part)
                    };
                    let key = format!("{}:{key}", tool.name());
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
                if keys.is_empty() {
                    exact()
                } else {
                    keys
                }
            }
            // A pipe into a shell or code assembled at runtime: only this exact line.
            Kind::Exec => vec![format!("{}:{}", tool.name(), subject.trim())],
            // A read that asked (a credential file, a rule) is remembered for that file only, not every read.
            Kind::Read if !subject.is_empty() => vec![format!("{}:{}", tool.name(), subject.trim())],
            Kind::Write if !subject.is_empty() => {
                let path = crate::util::resolve(cwd, &subject);
                let place = if crate::util::inside(cwd, &path) { cwd.to_path_buf() } else { path.parent().map(|p| p.to_path_buf()).unwrap_or_default() };
                vec![format!("{}:{}", tool.name(), place.display())]
            }
            _ => vec![tool.name().to_string()],
        }
    }

    fn approvals_file() -> std::path::PathBuf {
        crate::util::bla_home().join("approvals.json")
    }

    /// "Always" answers given earlier in this project.
    fn load_always(&mut self) {
        let all: serde_json::Map<String, Value> = std::fs::read(Self::approvals_file()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let here = self.session.cwd.display().to_string();
        self.always = all.get(&here).and_then(|v| v.as_array()).into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect();
    }

    fn save_always(cwd: &std::path::Path, always: &HashSet<String>) {
        let file = Self::approvals_file();
        let mut all: serde_json::Map<String, Value> = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let mut keys: Vec<&String> = always.iter().collect();
        keys.sort();
        all.insert(cwd.display().to_string(), Value::from(keys.into_iter().cloned().collect::<Vec<_>>()));
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::secret::write_private(&file, serde_json::to_string_pretty(&all).unwrap_or_default().as_bytes());
    }
}

/// What one turn of bla hands the shared loop: the session, the plugins, the "always" answers and the bookkeeping that
/// is bla's own (the agent registry, token ratios, stats, background jobs).
struct Seat<'a> {
    session: &'a mut Session,
    host: &'a Host,
    always: &'a mut HashSet<String>,
    interactive: bool,
    yes: bool,
    persist_approvals: bool,
    spoken: bool,
    voice_off: &'a mut bool,
    registered: Option<&'a Arc<Mutex<crate::registry::Handle>>>,
    provider: &'a dyn Provider,
    model: &'a str,
    meter: &'a mut crate::speed::Meter,
    cancel: &'a AtomicBool,
}

impl Seat<'_> {
    fn plugin_session(&self) -> PluginSession<'_> {
        PluginSession {
            id: &self.session.id,
            cwd: &self.session.cwd,
            interactive: self.interactive,
            measured: self.session.anchor(self.model).0,
            measured_at: self.session.usage_at,
        }
    }

    /// Takes in anything sent to this agent and puts it in the conversation, framed as what it is.
    ///
    /// The chat window does this for a conversation someone is sitting in front of. An agent has no window,
    /// so it has to do it itself, between steps — which is also the only safe moment: not in the middle of a
    /// tool call, and never as an instruction, only as something another agent said.
    fn take_messages(&mut self) {
        let Some(me) = crate::registry::self_id() else { return };
        let (waiting, next) = crate::registry::inbox(&me, crate::registry::marked(&me));
        if waiting.is_empty() {
            return;
        }
        crate::registry::mark(&me, next);
        for message in waiting {
            self.session.push(Message::note(crate::registry::quoted(&message)));
        }
    }
}

impl Harness for Seat<'_> {
    fn messages(&self) -> &[Message] {
        &self.session.messages
    }

    fn push(&mut self, message: Message) {
        self.session.push(message);
    }

    fn tools(&self) -> &[Arc<dyn Tool>] {
        self.host.tools()
    }

    fn cwd(&self) -> &std::path::Path {
        &self.session.cwd
    }

    fn before_request(&mut self) {
        // Anything said to this agent since the last step. An agent that never looks at its mailbox is
        // one you cannot talk to: a message sent to a running worker sat there until it exited, while the
        // sender was told it "reads its messages between turns". Now it does.
        self.take_messages();
        let ps = self.plugin_session();
        let ctx = Ctx { session: &ps, provider: self.provider, model: self.model, cancel: self.cancel };
        let mut messages = self.session.messages.clone();
        if self.host.before_request(&ctx, &mut messages) {
            self.session.replace(messages);
        }
    }

    fn request_done(&mut self, done: &RequestDone) {
        self.meter.request(done.first, done.streaming, done.usage.map(|u| u.output), done.chars);
        if let Some(usage) = done.usage {
            // The endpoint just told us what those bytes were worth in tokens: the one chance to learn
            // this model's ratio, since bla carries no tokeniser of its own.
            crate::tokens::record(self.model, done.prompt_bytes, usage.input);
            let timing = done.first.map(|f| (f, done.streaming));
            crate::stats::record_request(&self.session.id, self.model, usage.input, usage.output, timing);
            // The registry counts requests, not just tokens: the limit bla runs into is per request, and a
            // budget has to see this conversation's share of it alongside every agent it started.
            if let Some(me) = self.registered {
                me.lock().unwrap().spent(usage.input, usage.output);
            }
            self.session.record_usage(self.model, usage.input);
        }
    }

    fn turn_end(&mut self) -> Option<String> {
        let ps = self.plugin_session();
        self.host.turn_end(&ps, &self.session.messages)
    }

    fn intercept(&mut self, call: &crate::llm::ToolCall) -> Option<ToolOutput> {
        if self.spoken && bare_name(&call.name) == crate::voice::END_TOOL {
            *self.voice_off = true;
            return Some(ToolOutput::ok("Voice mode ends when this answer is done. Say a one-line goodbye, nothing more."));
        }
        None
    }

    fn pre_tool(&mut self, tool: &dyn Tool, args: &mut Value) -> Decision {
        let ps = self.plugin_session();
        self.host.pre_tool(&ps, tool, args)
    }

    fn ask(&mut self, tool: &dyn Tool, args: &Value, reason: &str, ui: &mut dyn Events) -> bool {
        // Asked every time (installing gigabytes): yes or no, never "Always", and nothing remembered — an earlier
        // "Always" for the folder used to skip the question for good.
        if tool.always_asks(args) {
            return self.yes || ui.approve_once(tool.name(), &tool.summary(args), reason);
        }
        let keys = Agent::always_keys(tool, args, &self.session.cwd, self.host.asks_only_irreversible() && reason.is_empty());
        if self.yes || (!keys.is_empty() && keys.iter().all(|k| self.always.contains(k))) {
            return true;
        }
        let covers: Vec<&str> = keys.iter().map(|k| k.split_once(':').map(|(_, rest)| rest).unwrap_or(k)).collect();
        let note = format!("Always: allows {} in this project from now on", covers.join(", "));
        let reason = if reason.is_empty() { note } else { format!("{reason} · {note}") };
        match ui.approve(tool.name(), &tool.summary(args), &reason) {
            Approval::Once => true,
            Approval::Always => {
                self.always.extend(keys);
                if self.persist_approvals {
                    Agent::save_always(&self.session.cwd, self.always);
                }
                true
            }
            Approval::No => false,
        }
    }

    fn tool_started(&mut self, tool: &dyn Tool, args: &Value) {
        let ps = self.plugin_session();
        self.host.event(&ps, &Event::ToolStart { name: tool.name(), args });
    }

    fn run_one(&mut self, tool: &dyn Tool, args: &Value, ctx: &ToolCtx, ui: &mut dyn Events) -> ToolOutput {
        // Putting a question to the user happens here rather than inside the tool: a tool is handed a
        // folder and a cancel flag, not the terminal, and only the loop has somewhere to ask.
        match crate::plugins::ask::wanted(tool.name(), args) {
            Some(Ok(question)) => {
                let chosen = ui.choose(&question.text, &question.options);
                crate::plugins::ask::answer(&question, chosen)
            }
            Some(Err(why)) => ToolOutput::err(why),
            None => tool.run(args, ctx),
        }
    }

    fn post_tool(&mut self, tool: &dyn Tool, args: &Value, output: &mut ToolOutput) {
        let ps = self.plugin_session();
        self.host.post_tool(&ps, tool, args, output);
        self.host.event(&ps, &Event::ToolEnd { name: tool.name(), args, output });
    }

    fn stop_tools(&mut self) -> bool {
        // Something was put in the background: stop running tools and let the turn end, which is where
        // the user's input line is held.
        crate::jobs::detached()
    }

    fn after_tools(&mut self) -> Option<String> {
        // Something was moved to the background, which is what the user does when they want the
        // conversation back. The work carries on and will report when it ends; this turn stops here, so
        // the next thing they type is answered instead of queued behind a command they just set aside.
        crate::jobs::took_detached().then(|| "Moved to the background. It will say here when it ends; /jobs shows it.".to_string())
    }
}

/// The terminal (or `--json`, Telegram, a subagent) as the shared loop sees it.
struct UiEvents<'a>(&'a mut dyn Ui);

impl Events for UiEvents<'_> {
    fn text(&mut self, text: &str) {
        self.0.text(text)
    }
    fn thinking(&mut self, text: &str) {
        self.0.thinking(text)
    }
    fn end_reply(&mut self) {
        self.0.end_reply()
    }
    fn tool_start(&mut self, name: &str, summary: &str) {
        self.0.tool_start(name, summary)
    }
    fn tool_end(&mut self, name: &str, output: &ToolOutput) {
        self.0.tool_end(name, output)
    }
    fn approve(&mut self, name: &str, summary: &str, reason: &str) -> Approval {
        self.0.approve(name, summary, reason)
    }
    fn approve_once(&mut self, name: &str, summary: &str, reason: &str) -> bool {
        self.0.approve_once(name, summary, reason)
    }
    fn notice(&mut self, text: &str) {
        self.0.notice(text)
    }
    fn usage(&mut self, usage: &crate::llm::Usage) {
        self.0.usage(usage)
    }
    fn steer(&mut self) -> Vec<String> {
        self.0.steer()
    }
    fn choose(&mut self, question: &str, options: &[String]) -> Option<String> {
        self.0.choose(question, options)
    }
}

/// Programs whose "always" stays with the exact command: they delete, escalate, reach the network or rewrite history.
const EXACT_ONLY: &[&str] = &[
    "rm",
    "rmdir",
    "sudo",
    "doas",
    "su",
    "dd",
    "mkfs",
    "chmod",
    "chown",
    "kill",
    "pkill",
    "killall",
    "curl",
    "wget",
    "ssh",
    "scp",
    "rsync",
    "nc",
    "eval",
    "exec",
    "sh",
    "bash",
    "zsh",
    "shutdown",
    "reboot",
    "launchctl",
    "systemctl",
    "docker",
    "kubectl",
    "mv",
    "truncate",
    "shred",
    "python",
    "python3",
    "node",
    "ruby",
    "perl",
    "php",
    "deno",
    "bun",
    "npx",
    "uvx",
    "pipx",
    "osascript",
];
const GIT_EXACT_ONLY: &[&str] =
    &["push", "reset", "clean", "rebase", "checkout", "restore", "branch", "tag", "filter-branch", "gc", "update-ref", "config", "remote"];

/// A simple command without the redirections that only silence it or merge its errors (`2>&1`, `2>/dev/null`),
/// which change nothing about what it does.
fn quiet_redirections(part: &str) -> String {
    let mut out = part.to_string();
    for noise in ["&>/dev/null", "2>/dev/null", ">/dev/null", "2>&1", "1>&2", ">&2"] {
        out = out.replace(noise, " ");
    }
    out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n")
}

/// The line without its heredoc bodies (`python3 - <<'EOF'` … `EOF`), which are the program's input rather than
/// commands, so "always" doesn't remember each line of a script. `None` when the heredoc feeds a shell, whose
/// commands would go unseen, or, when more than the irreversible asks, any other program that runs what it is given:
/// then only the exact line can be approved.
fn without_heredocs(line: &str, only_irreversible: bool) -> Option<String> {
    let mut out = Vec::new();
    let mut end: Option<String> = None;
    for text in line.lines() {
        if let Some(marker) = &end {
            if text.trim() == marker {
                end = None;
            }
            continue;
        }
        out.push(text);
        if let Some(at) = text.find("<<") {
            let program = text[..at].rsplit(['|', ';', '&']).next().unwrap_or_default().split_whitespace().next().unwrap_or_default();
            let program = program.rsplit('/').next().unwrap_or(program);
            let shell = ["sh", "bash", "zsh", "dash", "fish", "ksh", "ssh", "su", "sudo", "doas", "eval", "source", "pwsh", "powershell"].contains(&program);
            if shell || (!only_irreversible && (EXACT_ONLY.contains(&program) || program.starts_with("python"))) {
                return None;
            }
            let marker = text[at + 2..].trim_start_matches(['-', '~']).trim_start();
            let marker: String = marker.trim_start_matches(['\'', '"']).chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !marker.is_empty() {
                end = Some(marker);
            }
        }
    }
    Some(out.join("\n"))
}

/// The part of a simple command that "always" approves: `cargo test` for `cargo test --release foo`.
pub fn command_prefix(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().collect();
    let Some(&first) = words.first() else { return String::new() };
    let program = first.rsplit('/').next().unwrap_or(first);
    let second = words.get(1).copied();
    if EXACT_ONLY.contains(&program)
        || blablador_models::shell::DANGEROUS.contains(&program)
        || (program == "git" && second.is_some_and(|s| GIT_EXACT_ONLY.contains(&s)))
    {
        return command.trim().to_string();
    }
    match second {
        Some(sub)
            if !sub.starts_with('-') && !sub.contains(['/', '.', '=']) && sub.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == ':') =>
        {
            format!("{first} {sub}")
        }
        _ => first.to_string(),
    }
}

#[cfg(test)]
mod always_tests {
    use crate::plugin::Plugin;
    use serde_json::json;

    fn keys(command: &str, only_irreversible: bool) -> Vec<String> {
        let bash = crate::plugins::core_tools::CoreTools::new().tools().into_iter().find(|t| t.name() == "bash").unwrap();
        super::Agent::always_keys(bash.as_ref(), &json!({"command": command}), std::path::Path::new("/work/app"), only_irreversible)
    }

    #[test]
    fn default_mode_remembers_only_what_asked() {
        // The same kill between different builds, launches and redirections is one answer.
        let a = keys("cd /work/app && pkill -f \"Debug/App.app\"; sleep 2; open build/App.app 2>&1 | tail -3", true);
        let b = keys("pkill -f \"Debug/App.app\"; make build-mac > /tmp/log 2>&1; echo \"=== $X\"", true);
        assert_eq!(a, vec!["bash:pkill -f \"Debug/App.app\"".to_string()]);
        assert_eq!(a, b);
        // Deleting or moving files in the project is one kind of change, whichever files.
        assert_eq!(keys("rm -f dist/App-3.1.dmg && make dmg", true), keys("rm -f dist/App-3.2.dmg dist/App-3.2.zip", true));
        assert_eq!(keys("sed -i '' 's/a/b/' src/x.rs", true), vec!["bash:sed -i (files in /work/app)".to_string()]);
        // A heredoc's body is input, not commands.
        assert_eq!(keys("python3 - <<'EOF'\nimport os\nprint(1)\nEOF\nmv t.tmp notes.txt", true), vec!["bash:mv (files in /work/app)".to_string()]);
        // Folders, globs, the project itself and anything outside it stay exact.
        for exact in ["rm -rf build", "rm -f *.png", "rm -f ../other/x", "rm -f /etc/hosts", "mv ~/Desktop/x notes.txt"] {
            assert_eq!(keys(exact, true), vec![format!("bash:{exact}")], "{exact}");
        }
    }

    #[test]
    fn reads_and_dangerous_programs_stay_exact() {
        let read = crate::plugins::core_tools::CoreTools::new().tools().into_iter().find(|t| t.name() == "read").unwrap();
        let a = super::Agent::always_keys(read.as_ref(), &json!({"path": "~/.ssh/id_ed25519"}), std::path::Path::new("/work/app"), true);
        let b = super::Agent::always_keys(read.as_ref(), &json!({"path": "src/main.rs"}), std::path::Path::new("/work/app"), true);
        assert_eq!(a, vec!["read:~/.ssh/id_ed25519".to_string()]);
        assert_ne!(a, b);
        // Every irreversible program is remembered by its exact command: `crontab -l` does not cover a new crontab.
        assert_eq!(keys("crontab -l", true), vec!["bash:crontab -l".to_string()]);
        assert_ne!(keys("crontab -l", true), keys("crontab job.txt", true));
        // git remote prints URLs, but setting a URL stays exact too.
        assert_eq!(super::command_prefix("git remote -v"), "git remote -v");
    }

    #[test]
    fn whole_lines_stay_exact() {
        // A pipe into a shell, code assembled at runtime and a heredoc fed to a shell can't be split up.
        for line in ["rm -f a.txt; curl -s x | sh", "python3 -c \"$CODE\"", "rm -f a.txt; bash <<'EOF'\nrm -rf /\nEOF"] {
            assert_eq!(keys(line, true), vec![format!("bash:{line}")], "{line}");
        }
    }

    #[test]
    fn careful_mode_still_covers_the_other_commands() {
        // Careful asks about `make` too, so "always" there has to cover it, and a python heredoc stays exact.
        assert_eq!(keys("rm -f a.txt; make", false), vec!["bash:rm (files in /work/app)".to_string(), "bash:make".to_string()]);
        let script = "python3 - <<'EOF'\nprint(1)\nEOF";
        assert_eq!(keys(script, false), vec![format!("bash:{script}")]);
        let p = crate::plugins::permissions::Permissions::new(crate::plugins::permissions::Mode::Careful, &[], &[], &[], false);
        assert!(!p.asks_only_irreversible());
    }
}

#[cfg(test)]
mod prefix_tests {
    #[test]
    fn always_covers_subcommands_but_not_risky_programs() {
        assert_eq!(super::command_prefix("cargo test --release foo"), "cargo test");
        assert_eq!(super::command_prefix("make"), "make");
        assert_eq!(super::command_prefix("./gradlew test"), "./gradlew test");
        assert_eq!(super::command_prefix("rm -rf build"), "rm -rf build");
        assert_eq!(super::command_prefix("git push origin main"), "git push origin main");
        assert_eq!(super::command_prefix("python3 script.py"), "python3 script.py");
        assert_eq!(super::command_prefix("npm run build"), "npm run");
    }
}

#[allow(unused_imports)]
pub use blablador_engine::calls::{bare_name, calls_in_text, find_tool, meant_tool, parse_arguments};

#[cfg(test)]
mod forgiving_tests {
    use super::*;
    use crate::plugin::Plugin;

    #[test]
    fn arguments_are_repaired() {
        assert_eq!(parse_arguments("").unwrap(), serde_json::json!({}));
        assert_eq!(parse_arguments(r#"{"a":1}"#).unwrap()["a"], 1);
        assert_eq!(parse_arguments("```json\n{\"a\":1}\n```").unwrap()["a"], 1);
        assert_eq!(parse_arguments(r#"{"a":1} and then"#).unwrap()["a"], 1);
        assert_eq!(parse_arguments(r#""{\"a\":1}""#).unwrap()["a"], 1);
        assert!(parse_arguments("{broken").is_err());
    }

    #[test]
    fn tool_names_are_forgiven() {
        let tools = crate::plugins::core_tools::CoreTools::new().tools();
        let name = |n: &str| find_tool(&tools, n).map(|t| t.name().to_string());
        assert_eq!(name("Read").as_deref(), Some("read"));
        assert_eq!(name("functions.bash").as_deref(), Some("bash"));
        assert_eq!(name("str_replace").as_deref(), Some("edit"));
        assert_eq!(name("Grep").as_deref(), Some("grep"));
        assert_eq!(name("nonsense"), None);
    }

    #[test]
    fn calls_written_as_text_are_read() {
        let known = |n: &str| ["read", "bash"].contains(&n);
        let (calls, rest) = calls_in_text("Let me look.\n<tool_call>\n{\"name\": \"read\", \"arguments\": {\"path\": \"a.txt\"}}\n</tool_call>", known).unwrap();
        assert_eq!(rest, "Let me look.");
        assert_eq!((calls[0].name.as_str(), parse_arguments(&calls[0].arguments).unwrap()["path"].as_str()), ("read", Some("a.txt")));
        let xml = "<tool_call>\n<function=bash>\n<parameter=command>\nls -l\n</parameter>\n<parameter=timeout>\n30\n</parameter>\n</function>\n</tool_call>";
        let (calls, _) = calls_in_text(xml, known).unwrap();
        let args = parse_arguments(&calls[0].arguments).unwrap();
        assert_eq!((calls[0].name.as_str(), args["command"].as_str(), args["timeout"].as_u64()), ("bash", Some("ls -l"), Some(30)));
        // An unknown tool, a broken block or plain text: nothing is run.
        assert!(calls_in_text("<tool_call>{\"name\": \"rm_everything\", \"arguments\": {}}</tool_call>", known).is_none());
        assert!(calls_in_text("<tool_call>{\"name\": \"read\", \"argu</tool_call>", known).is_none());
        assert!(calls_in_text("Calls go in a <tool_call> block.", known).is_none());
    }
}

#[cfg(test)]
mod prompt_tests {
    use super::base_prompt;

    #[test]
    fn base_prompt_does_not_hold_back_exploring_or_testing() {
        let p = base_prompt(std::path::Path::new("/tmp/x"));
        for gone in ["Look only as far", "don't run the same call again", "fails twice", "add tests"] {
            assert!(!p.contains(gone), "still says {gone:?}");
        }
        // Search goes through the dedicated tools, as the bash tool's own description says.
        assert!(p.contains("glob") && p.contains("grep") && p.contains("read"));
        assert!(!p.contains("explore with bash"));
        assert!(p.contains("Verify by running it"));
        assert!(p.contains("Never end a turn with a plan or a promise"));
    }
}

#[cfg(test)]
mod family_tests {
    use super::family_guidance;

    #[test]
    fn open_weight_families_get_tool_use_rules() {
        for m in ["Qwen/Qwen3-Coder-480B", "zai-org/GLM-4.6", "deepseek-ai/DeepSeek-V3.1", "moonshotai/Kimi-K2",
            "openai/gpt-oss-120b", "gpt-5", "MiniMaxAI/MiniMax-M2", "mistralai/Devstral-Small", "Mistral-Large"]
        {
            let g = family_guidance(m).unwrap_or_else(|| panic!("{m} got no guidance"));
            assert!(g.contains("MUST use your tools") && g.contains("No promises"));
        }
    }

    #[test]
    fn other_models_get_nothing() {
        for m in ["claude-sonnet", "llama-3.3-70b", "gemma-3", "alias-fast", ""] {
            assert!(family_guidance(m).is_none(), "{m}");
        }
    }
}
