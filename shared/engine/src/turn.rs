//! The loop: ask the model, run the tools it calls, repeat until it answers without tools. One user message and
//! everything it leads to.
//!
//! The loop knows nothing of a terminal or a window. What the user sees goes through [Events]; the conversation, the
//! tools, the permission rules and everything around a request (compaction, mail, bookkeeping) come from the host
//! through [Harness].
//!
//! It carries what makes open models work as agents: a request lost on the way is sent again; a reply cut off at the
//! output limit is continued and a tool call in it never runs; an empty reply is asked for again once; tool calls the
//! server's parser missed are read from the text; every call gets an answer; reads run in parallel; the same call made
//! again and again is pointed out; and when the step budget is used up, one last request without tools says where
//! things stand.

use crate::calls::{calls_in_text, find_tool, parse_arguments};
use crate::llm::{Delta, Message, Provider, Request, ToolCall, Usage};
use crate::tool::{Decision, Kind, Tool, ToolCtx, ToolOutput};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// An answer to "may this tool call run?".
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Approval {
    Once,
    /// For the rest of the session (or whatever the host remembers it for).
    Always,
    No,
}

/// What the user sees while a turn runs.
pub trait Events {
    fn text(&mut self, text: &str);
    fn thinking(&mut self, text: &str);
    /// The end of one model reply.
    fn end_reply(&mut self);
    fn tool_start(&mut self, name: &str, summary: &str);
    fn tool_end(&mut self, name: &str, output: &ToolOutput);
    fn approve(&mut self, name: &str, summary: &str, reason: &str) -> Approval;
    /// A question that is asked every time: yes or no, with no "Always" to offer or remember.
    fn approve_once(&mut self, name: &str, summary: &str, reason: &str) -> bool {
        !matches!(self.approve(name, summary, reason), Approval::No)
    }
    fn notice(&mut self, text: &str);
    fn usage(&mut self, _usage: &Usage) {}
    /// Messages the user typed to steer the answer while it runs; read between steps.
    fn steer(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Puts a question with a few options to the user and waits. None where there is nobody to ask.
    fn choose(&mut self, _question: &str, _options: &[String]) -> Option<String> {
        None
    }
}

/// One model request's timing, for the host's speed and token bookkeeping.
pub struct RequestDone<'a> {
    pub usage: Option<&'a Usage>,
    /// Bytes sent: system prompt, messages and tool schemas.
    pub prompt_bytes: u64,
    /// Time to the first streamed word, if any came.
    pub first: Option<Duration>,
    /// Streaming time after the first word.
    pub streaming: Duration,
    /// Characters streamed, text, thinking and tool arguments together.
    pub chars: usize,
}

/// What the host supplies: the conversation, the tools and the rules around them.
pub trait Harness {
    fn messages(&self) -> &[Message];
    /// Adds a message to the conversation (and to whatever log the host keeps).
    fn push(&mut self, message: Message);
    fn tools(&self) -> &[Arc<dyn Tool>];
    /// The tool schemas for the next request, read at every step, so a group turned on mid-turn (`enable_tools`) is
    /// sent from the next step (#260). None: the turn's own `schemas`.
    fn schemas(&self) -> Option<Vec<Value>> {
        None
    }
    fn cwd(&self) -> &Path;
    /// Before each model request: mail to take in, compaction.
    fn before_request(&mut self) {}
    /// After each model request that answered.
    fn request_done(&mut self, _done: &RequestDone) {}
    /// When the model stops calling tools: Some(message) keeps the turn going with that message.
    fn turn_end(&mut self) -> Option<String> {
        None
    }
    /// A call the host answers itself, without a tool (ending voice mode). Checked before the tools.
    fn intercept(&mut self, _call: &ToolCall) -> Option<ToolOutput> {
        None
    }
    /// Judges a call, and may rewrite its arguments.
    fn pre_tool(&mut self, _tool: &dyn Tool, _args: &mut Value) -> Decision {
        Decision::Allow
    }
    /// A call that judged `Ask`: whether it may run. By default the user is asked each time.
    fn ask(&mut self, tool: &dyn Tool, args: &Value, reason: &str, events: &mut dyn Events) -> bool {
        if tool.always_asks(args) {
            return events.approve_once(tool.name(), &tool.summary(args), reason);
        }
        events.approve(tool.name(), &tool.summary(args), reason) != Approval::No
    }
    fn tool_started(&mut self, _tool: &dyn Tool, _args: &Value) {}
    /// Runs a call that runs alone (not in a batch of reads). The host may answer it itself, by putting a question
    /// to the user, say.
    fn run_one(&mut self, tool: &dyn Tool, args: &Value, ctx: &ToolCtx, _events: &mut dyn Events) -> ToolOutput {
        tool.run(args, ctx)
    }
    fn post_tool(&mut self, _tool: &dyn Tool, _args: &Value, _output: &mut ToolOutput) {}
    /// Whether to stop running the rest of a round's tools (something was moved to the background).
    fn stop_tools(&mut self) -> bool {
        false
    }
    /// After a round of tools: Some(notice) ends the turn there.
    fn after_tools(&mut self) -> Option<String> {
        None
    }
}

/// One turn's settings.
pub struct Turn<'a> {
    pub provider: &'a dyn Provider,
    pub model: &'a str,
    pub system: &'a str,
    pub effort: Option<&'a str>,
    /// Tool schemas sent with each request.
    pub schemas: &'a [Value],
    /// Model requests for this message.
    pub budget: usize,
    /// How many times a finished turn may be kept going (a cut-off reply, a host's `turn_end`).
    pub max_continuations: usize,
    pub cancel: &'a AtomicBool,
}

/// bla's default step budget, which the desktop app uses as well.
pub const MAX_STEPS: usize = 600;
/// How many times a finished turn may be kept going, so it can't loop forever.
pub const MAX_CONTINUATIONS: usize = 25;

/// What the model is told when its step budget is used up: the last request has no tools.
pub const LAST_STEP: &str = "This is your last step for this message: tools won't run. Reply with what you did, what's left, and what \
to do next. Don't apologise or start new work.";

/// What a tool call in a reply cut off at the output limit is answered with: it is not run.
pub const CUT_CALLS: &str = "Not run: your reply was cut off at the output limit, so this call's arguments may be incomplete. \
Make it again in smaller pieces: write a long file in parts, or with several edits.";

/// What the model is told when its text was cut off at the output limit.
pub const CUT_TEXT: &str = "Your reply was cut off at the output limit. Go on from exactly where it stopped, without repeating it.";

/// What the model is told after an empty reply.
pub const EMPTY_REPLY: &str = "Your reply was empty. Answer, or call a tool to go on.";

/// The same call, with the same arguments, this many times in one message: the model is told so.
const REPEAT_NOTE_AT: u32 = 3;

fn repeat_note(times: u32) -> String {
    format!(
        "\n\n[You have made this exact call {times} times in this message. Use what it gave you, try something different, \
         or tell the user what is in the way.]"
    )
}

/// How long to wait before each new try of a request lost on the way.
const RETRY_WAITS: [u64; 3] = [2, 5, 15];

/// A request that failed on the way rather than by the server's decision, and is worth sending again.
pub fn transient(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.starts_with("the connection broke")
        || e.starts_with("http 502")
        || e.starts_with("http 503")
        || e.starts_with("http 504")
        || ["connection refused", "connection reset", "peer disconnected", "timed out", "timeout", "broken pipe", "unexpected eof"]
            .iter()
            .any(|w| e.contains(w))
}

/// Waits, unless stopped first. False when stopped.
fn wait_unless(cancel: &AtomicBool, wait: Duration) -> bool {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !cancel.load(Ordering::Relaxed)
}

/// Every tool call needs an answer, or the next request is invalid.
fn answer_unrun(host: &mut dyn Harness, calls: &[ToolCall], why: &str) {
    for call in calls {
        if !host.messages().iter().any(|m| m.tool_call_id.as_deref() == Some(&call.id)) {
            host.push(Message::tool(&call.id, why));
        }
    }
}

/// Adds what the user typed to steer the answer as their next message, all of it in one; true if there was
/// something.
fn take_steer(host: &mut dyn Harness, events: &mut dyn Events) -> bool {
    let steer = events.steer();
    if !steer.is_empty() {
        host.push(Message::user(steer.join("\n\n")));
    }
    !steer.is_empty()
}

/// Runs the turn for the user message already in the conversation. Err("cancelled") when stopped.
pub fn run(turn: &Turn, host: &mut dyn Harness, events: &mut dyn Events) -> Result<(), String> {
    let budget = turn.budget.max(1);
    let mut continuations = 0;
    let mut steps = 0;
    let mut last_step = false;
    let mut nudged = false;
    let mut repeats: HashMap<String, u32> = HashMap::new();
    loop {
        if turn.cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        if last_step {
            events.notice(&format!("Stopped after {steps} steps. Say \"continue\" to go on."));
            return Ok(());
        }
        if steps == budget {
            // One more request, without tools, so the turn ends with where things stand instead of mid-air.
            last_step = true;
            host.push(Message::note(LAST_STEP));
        }
        steps += 1;
        host.before_request();
        let reply = {
            let fresh = if last_step { None } else { host.schemas() };
            let messages = host.messages();
            let tools: &[Value] = if last_step { &[] } else { fresh.as_deref().unwrap_or(turn.schemas) };
            let request = Request { model: turn.model, system: turn.system, messages, tools, effort: turn.effort };
            let prompt_bytes = request.bytes(turn.provider.takes_reasoning(turn.model));
            let sent = Instant::now();
            let mut first: Option<Instant> = None;
            let mut chars = 0usize;
            // A request lost on the way — the connection dropped mid-answer, or a gateway answered 502, 503 or 504 —
            // is sent again rather than ending the turn. What the server refused (a 4xx, a rate limit) is not.
            let mut tries = 0;
            let reply = loop {
                let reply = {
                    let mut on = |delta: Delta| {
                        let t = match delta {
                            Delta::Text(t) | Delta::Thinking(t) => t,
                        };
                        if !t.is_empty() {
                            first.get_or_insert_with(Instant::now);
                        }
                        chars += t.chars().count();
                        match delta {
                            Delta::Text(t) => events.text(t),
                            Delta::Thinking(t) => events.thinking(t),
                        }
                    };
                    turn.provider.stream(&request, &mut on, turn.cancel)
                };
                match reply {
                    Err(e) if tries < RETRY_WAITS.len() && transient(&e) && !turn.cancel.load(Ordering::Relaxed) => {
                        let wait = RETRY_WAITS[tries];
                        tries += 1;
                        events.notice(&format!("{e} — sending it again in {wait}s ({tries} of {})", RETRY_WAITS.len()));
                        if !wait_unless(turn.cancel, Duration::from_secs(wait)) {
                            break Err(e);
                        }
                    }
                    other => break other,
                }
            };
            let args: usize = reply.as_ref().map(|r| r.message.tool_calls.iter().map(|c| c.arguments.chars().count()).sum()).unwrap_or(0);
            (reply, prompt_bytes, first.map(|f| f - sent), first.map(|f| f.elapsed()).unwrap_or_default(), chars + args)
        };
        let (reply, prompt_bytes, first, streaming, chars) = reply;
        events.end_reply();
        let mut reply = match reply {
            Ok(reply) => reply,
            Err(e) => {
                // Its timing still counts for the turn's speed.
                host.request_done(&RequestDone { usage: None, prompt_bytes, first, streaming, chars });
                return Err(e);
            }
        };
        if let Some(usage) = &reply.usage {
            events.usage(usage);
        }
        host.request_done(&RequestDone { usage: reply.usage.as_ref(), prompt_bytes, first, streaming, chars });
        // A call written as text, because the server's tool parser missed it, is run as the call it is.
        if reply.message.tool_calls.is_empty() && !last_step && reply.finish != "cancelled" {
            let tools = host.tools();
            if let Some((calls, rest)) = calls_in_text(&reply.message.content, |name| find_tool(tools, name).is_some()) {
                reply.message.tool_calls = calls;
                reply.message.content = rest;
            }
        }
        let calls = reply.message.tool_calls.clone();
        let empty = calls.is_empty() && reply.message.content.trim().is_empty();
        host.push(reply.message);
        if reply.finish == "cancelled" {
            answer_unrun(host, &calls, "Cancelled by the user.");
            return Err("cancelled".into());
        }
        // Cut off at the model's output limit: a call in it may have half its arguments, so none of them runs.
        // The model is told and goes on, in smaller pieces, bounded like any other continuation.
        if reply.finish == "length" {
            answer_unrun(host, &calls, CUT_CALLS);
            if last_step || continuations >= turn.max_continuations {
                events.notice("The reply was cut off at the model's output limit.");
                return Ok(());
            }
            continuations += 1;
            events.notice("↻ The reply was cut off at the model's output limit; asking it to go on.");
            if calls.is_empty() {
                host.push(Message::user(CUT_TEXT));
            }
            continue;
        }
        // An empty reply (no text, no calls) is no answer: asked once to give one, then taken as the end.
        if empty && !nudged && !last_step {
            nudged = true;
            events.notice("↻ The model sent an empty reply; asking it again.");
            host.push(Message::user(EMPTY_REPLY));
            continue;
        }
        if last_step && !calls.is_empty() {
            answer_unrun(host, &calls, "Not run: the step budget for this message is used up.");
            events.notice(&format!("Stopped after {steps} steps. Say \"continue\" to go on."));
            return Ok(());
        }
        if calls.is_empty() {
            match host.turn_end() {
                Some(message) if continuations < turn.max_continuations && !last_step => {
                    continuations += 1;
                    events.notice(&format!("↻ {}", crate::util::clip(message.lines().next().unwrap_or_default(), 120)));
                    host.push(Message::user(message));
                    continue;
                }
                _ => {
                    // A steer that came in as the answer ended still gets an answer in this turn.
                    if !last_step && take_steer(host, events) {
                        continue;
                    }
                    return Ok(());
                }
            }
        }
        run_tools(host, events, &calls, turn.cancel, &mut repeats);
        if let Some(notice) = host.after_tools() {
            events.notice(&notice);
            return Ok(());
        }
        take_steer(host, events);
    }
}

/// Decides each call in order (asking the user where needed), then runs them: reads in parallel, the rest one by
/// one. Every call gets its answer in the conversation.
fn run_tools(host: &mut dyn Harness, events: &mut dyn Events, calls: &[ToolCall], cancel: &AtomicBool, repeats: &mut HashMap<String, u32>) {
    struct Job {
        index: usize,
        tool: Arc<dyn Tool>,
        args: Value,
    }
    let mut outputs: Vec<Option<ToolOutput>> = vec![None; calls.len()];
    let mut jobs: Vec<Job> = Vec::new();
    for (index, call) in calls.iter().enumerate() {
        if let Some(output) = host.intercept(call) {
            outputs[index] = Some(output);
            continue;
        }
        let Some(tool) = find_tool(host.tools(), &call.name) else {
            let names: Vec<&str> = host.tools().iter().map(|t| t.name()).collect();
            outputs[index] = Some(ToolOutput::err(format!("There is no tool called {}. The tools are: {}.", call.name, names.join(", "))));
            continue;
        };
        let mut args: Value = match parse_arguments(&call.arguments) {
            Ok(v) => v,
            Err(e) => {
                outputs[index] = Some(ToolOutput::err(format!(
                    "The arguments are not valid JSON ({e}). Send them again as one JSON object, with quotes and newlines inside strings escaped."
                )));
                continue;
            }
        };
        let allowed = match host.pre_tool(tool.as_ref(), &mut args) {
            Decision::Allow => true,
            Decision::Deny(reason) => {
                events.tool_start(tool.name(), &tool.summary(&args));
                let output = ToolOutput::err(format!("Not allowed: {reason}"));
                events.tool_end(tool.name(), &output);
                outputs[index] = Some(output);
                false
            }
            Decision::Ask(reason) => {
                let yes = host.ask(tool.as_ref(), &args, &reason, events);
                if !yes {
                    outputs[index] = Some(ToolOutput::err("The user declined this tool call. Ask them how to go on, or try another way."));
                }
                yes
            }
        };
        if allowed {
            jobs.push(Job { index, tool, args });
        }
        if cancel.load(Ordering::Relaxed) {
            break;
        }
    }

    let cwd = host.cwd().to_path_buf();
    let mut i = 0;
    while i < jobs.len() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        // A run of read-only calls goes in parallel.
        let mut end = i + 1;
        if jobs[i].tool.kind(&jobs[i].args) == Kind::Read {
            while end < jobs.len() && jobs[end].tool.kind(&jobs[end].args) == Kind::Read {
                end += 1;
            }
        }
        let batch = &jobs[i..end];
        for job in batch {
            events.tool_start(job.tool.name(), &job.tool.summary(&job.args));
            host.tool_started(job.tool.as_ref(), &job.args);
        }
        let ctx = ToolCtx { cwd: &cwd, cancel };
        let results: Vec<ToolOutput> = if batch.len() == 1 {
            vec![host.run_one(batch[0].tool.as_ref(), &batch[0].args, &ctx, events)]
        } else {
            std::thread::scope(|scope| {
                let handles: Vec<_> = batch.iter().map(|job| scope.spawn(|| job.tool.run(&job.args, &ctx))).collect();
                handles.into_iter().map(|h| h.join().unwrap_or_else(|_| ToolOutput::err("The tool crashed."))).collect()
            })
        };
        for (job, mut output) in batch.iter().zip(results) {
            host.post_tool(job.tool.as_ref(), &job.args, &mut output);
            events.tool_end(job.tool.name(), &output);
            outputs[job.index] = Some(output);
        }
        i = end;
        if host.stop_tools() {
            break;
        }
    }

    for (call, output) in calls.iter().zip(outputs) {
        let images = output.as_ref().map(|o| o.images.clone()).unwrap_or_default();
        let mut content = match output {
            Some(o) if o.is_error && !o.content.starts_with("Error") => format!("Error: {}", o.content),
            Some(o) => o.content,
            None => "Cancelled by the user.".into(),
        };
        let seen = repeats.entry(format!("{}\u{0}{}", call.name, call.arguments.split_whitespace().collect::<String>())).or_default();
        *seen += 1;
        if *seen >= REPEAT_NOTE_AT {
            content.push_str(&repeat_note(*seen));
        }
        let mut message = Message::tool(&call.id, content);
        message.images = images;
        host.push(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Reply;
    use serde_json::json;
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// Answers each request with the next reply, and keeps what it was sent.
    struct Script {
        replies: Mutex<Vec<(Message, &'static str)>>,
        seen: Mutex<Vec<Vec<Message>>>,
    }

    impl Provider for Script {
        fn name(&self) -> &str {
            "script"
        }
        fn stream(&self, request: &Request, on: &mut dyn FnMut(Delta), _cancel: &AtomicBool) -> Result<Reply, String> {
            self.seen.lock().unwrap().push(request.messages.to_vec());
            let mut replies = self.replies.lock().unwrap();
            let (message, finish) = if replies.is_empty() { (Message::assistant_text("done"), "stop") } else { replies.remove(0) };
            on(Delta::Text(&message.content));
            Ok(Reply { message, usage: None, finish: finish.into() })
        }
        fn models(&self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
    }

    struct Echo;
    impl Tool for Echo {
        fn name(&self) -> &str {
            "echo"
        }
        fn description(&self) -> &str {
            "echo"
        }
        fn parameters(&self) -> Value {
            json!({"type": "object"})
        }
        fn kind(&self, _args: &Value) -> Kind {
            Kind::Read
        }
        fn run(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
            ToolOutput::ok(format!("echo {}", args["text"].as_str().unwrap_or_default()))
        }
    }

    struct Host {
        messages: Vec<Message>,
        tools: Vec<Arc<dyn Tool>>,
        cwd: PathBuf,
    }

    impl Harness for Host {
        fn messages(&self) -> &[Message] {
            &self.messages
        }
        fn push(&mut self, message: Message) {
            self.messages.push(message);
        }
        fn tools(&self) -> &[Arc<dyn Tool>] {
            &self.tools
        }
        fn cwd(&self) -> &Path {
            &self.cwd
        }
    }

    #[derive(Default)]
    struct Screen(Vec<String>);
    impl Events for Screen {
        fn text(&mut self, _text: &str) {}
        fn thinking(&mut self, _text: &str) {}
        fn end_reply(&mut self) {}
        fn tool_start(&mut self, name: &str, _summary: &str) {
            self.0.push(format!("start {name}"));
        }
        fn tool_end(&mut self, _name: &str, _output: &ToolOutput) {}
        fn approve(&mut self, _name: &str, _summary: &str, _reason: &str) -> Approval {
            Approval::No
        }
        fn notice(&mut self, text: &str) {
            self.0.push(text.to_string());
        }
    }

    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn call(name: &str, arguments: &str) -> Message {
        let mut m = Message::assistant_text("");
        m.tool_calls = vec![ToolCall { id: format!("c{}", NEXT.fetch_add(1, Ordering::Relaxed)), name: name.into(), arguments: arguments.into() }];
        m
    }

    fn turn(replies: Vec<(Message, &'static str)>, budget: usize) -> (Host, Screen, Vec<Vec<Message>>) {
        let provider = Script { replies: Mutex::new(replies), seen: Mutex::new(Vec::new()) };
        let mut host = Host { messages: vec![Message::user("hi")], tools: vec![Arc::new(Echo)], cwd: std::env::temp_dir() };
        let mut screen = Screen::default();
        let cancel = AtomicBool::new(false);
        let settings =
            Turn { provider: &provider, model: "m", system: "", effort: None, schemas: &[], budget, max_continuations: MAX_CONTINUATIONS, cancel: &cancel };
        run(&settings, &mut host, &mut screen).unwrap();
        let seen = provider.seen.into_inner().unwrap();
        (host, screen, seen)
    }

    #[test]
    fn a_tool_call_runs_and_its_result_goes_back() {
        let (host, _, seen) = turn(vec![(call("Echo", r#"{"text": "x"}"#), "tool_calls")], MAX_STEPS);
        assert_eq!(seen.len(), 2);
        assert_eq!(host.messages[2].content, "echo x");
        assert_eq!(host.messages.last().unwrap().content, "done");
    }

    #[test]
    fn a_call_written_as_text_runs() {
        let text = Message::assistant_text("Let me look.\n<tool_call>{\"name\": \"echo\", \"arguments\": {\"text\": \"y\"}}</tool_call>");
        let (host, _, _) = turn(vec![(text, "stop")], MAX_STEPS);
        assert_eq!(host.messages[1].content, "Let me look.");
        assert_eq!(host.messages[2].content, "echo y");
    }

    #[test]
    fn a_reply_cut_off_goes_on_and_its_call_never_runs() {
        let (host, screen, _) = turn(vec![(call("echo", r#"{"text": "#), "length"), (Message::assistant_text("half"), "length")], MAX_STEPS);
        assert_eq!(host.messages[2].content, CUT_CALLS, "the cut call is answered, not run");
        assert!(!screen.0.iter().any(|l| l.starts_with("start")));
        assert_eq!(host.messages[4].content, CUT_TEXT);
        assert_eq!(host.messages.last().unwrap().content, "done");
    }

    #[test]
    fn an_empty_reply_is_asked_again_once() {
        let (host, _, seen) = turn(vec![(Message::assistant_text(""), "stop"), (Message::assistant_text(" "), "stop")], MAX_STEPS);
        assert_eq!(seen.len(), 2, "nudged once, then taken as the end");
        assert_eq!(host.messages[2].content, EMPTY_REPLY);
    }

    #[test]
    fn the_last_step_has_no_tools_and_says_so() {
        let replies = (0..5).map(|_| (call("echo", r#"{"text": "again"}"#), "tool_calls")).collect();
        let (host, screen, seen) = turn(replies, 3);
        assert_eq!(seen.len(), 4, "the budget, then one request without tools");
        assert!(host.messages.iter().any(|m| m.note && m.content == LAST_STEP));
        assert!(host.messages.iter().any(|m| m.content.contains("made this exact call 3 times")));
        assert!(screen.0.last().unwrap().starts_with("Stopped after 4 steps"));
        assert_eq!(host.messages.last().unwrap().content, "Not run: the step budget for this message is used up.");
    }

    #[test]
    fn a_declined_call_is_answered() {
        struct Asks(Host);
        impl Harness for Asks {
            fn messages(&self) -> &[Message] {
                &self.0.messages
            }
            fn push(&mut self, message: Message) {
                self.0.messages.push(message);
            }
            fn tools(&self) -> &[Arc<dyn Tool>] {
                &self.0.tools
            }
            fn cwd(&self) -> &Path {
                &self.0.cwd
            }
            fn pre_tool(&mut self, _tool: &dyn Tool, _args: &mut Value) -> Decision {
                Decision::Ask("it may".into())
            }
        }
        let provider = Script { replies: Mutex::new(vec![(call("echo", "{}"), "tool_calls")]), seen: Mutex::new(Vec::new()) };
        let mut host = Asks(Host { messages: vec![Message::user("hi")], tools: vec![Arc::new(Echo)], cwd: std::env::temp_dir() });
        let cancel = AtomicBool::new(false);
        let settings = Turn { provider: &provider, model: "m", system: "", effort: None, schemas: &[], budget: 10, max_continuations: 2, cancel: &cancel };
        run(&settings, &mut host, &mut Screen::default()).unwrap();
        assert!(host.0.messages[2].content.contains("declined"));
    }
}
