//! `bla acp`: bla as an agent of the Agent Client Protocol (https://agentclientprotocol.com, protocol version 1).
//! JSON-RPC 2.0, one message per line, on stdin and stdout. The apps start bla this way for the work they hand it
//! (proofs, papers), and an editor that speaks ACP can use bla as its agent.
//!
//! - `initialize`: protocol version 1; bla loads sessions and takes text and resource links in a prompt.
//! - `session/new` and `session/load`: a bla session, the same files `bla -r` opens; loading replays its messages.
//! - `session/prompt`: one turn, slash commands included (`/proof …`, `/paper …`). What happens goes out as
//!   `session/update`; a question goes to the client as `session/request_permission`, and the turn waits for it.
//! - `session/cancel`: the turn stops and its prompt ends with `cancelled`.
//!
//! Nothing else may write to stdout while this runs: it is the protocol's.

use crate::agent::Agent;
use crate::plugin::{CommandResult, ToolOutput};
use crate::session::Session;
use crate::ui::{Approval, Ui};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

pub const PROTOCOL_VERSION: u64 = 1;

/// Writes whole messages, one per line; shared by the turn and the reader.
#[derive(Clone)]
pub struct Out {
    write: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl Out {
    pub fn new(write: Box<dyn Write + Send>) -> Out {
        Out { write: Arc::new(Mutex::new(write)) }
    }

    fn send(&self, message: Value) {
        let mut w = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(w, "{message}");
        let _ = w.flush();
    }

    fn result(&self, id: &Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn error(&self, id: &Value, code: i64, message: &str) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    fn update(&self, session: &str, update: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": update}}));
    }
}

/// Requests bla sent to the client, waiting for their answers.
#[derive(Clone, Default)]
struct Pending {
    next: Arc<AtomicU64>,
    waiting: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
}

impl Pending {
    /// Sends a request and waits for its result; None when the client answered with an error or went away.
    fn ask(&self, out: &Out, method: &str, params: Value) -> Option<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = channel();
        self.waiting.lock().unwrap().insert(id, tx);
        out.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let answer = rx.recv().ok();
        self.waiting.lock().unwrap().remove(&id);
        answer.and_then(|a| a.get("result").cloned())
    }

    fn answered(&self, id: u64, message: Value) {
        if let Some(tx) = self.waiting.lock().unwrap().remove(&id) {
            let _ = tx.send(message);
        }
    }

    /// The client is gone: every question is a no.
    fn close(&self) {
        self.waiting.lock().unwrap().clear();
    }
}

/// What a tool does, in ACP's words, for the client's icon.
pub fn kind(tool: &str) -> &'static str {
    match tool {
        "read" | "read_file" | "list_files" | "ls" => "read",
        "write" | "edit" | "write_file" | "edit_file" | "multi_edit" => "edit",
        "grep" | "glob" | "search" | "search_files" => "search",
        "bash" | "run_command" | "shell" => "execute",
        "web_fetch" | "fetch" | "read_page" | "web_search" => "fetch",
        _ if tool.starts_with("lean_") => "execute",
        _ => "other",
    }
}

/// A turn's events as `session/update`s, and its questions as `session/request_permission`.
struct AcpUi<'a> {
    out: &'a Out,
    pending: &'a Pending,
    session: String,
    calls: u64,
    /// Open tool calls as (toolCallId, tool name): parallel reads start together and end in the same order.
    open: Vec<(String, String)>,
    /// Whether text went out since the last reply ended, so replies get a blank line between them.
    reply_open: bool,
}

impl AcpUi<'_> {
    fn chunk(&self, kind: &str, text: &str) {
        if !text.is_empty() {
            self.out.update(&self.session, json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}));
        }
    }
}

impl Ui for AcpUi<'_> {
    fn text(&mut self, text: &str) {
        if !text.is_empty() {
            self.chunk("agent_message_chunk", text);
            self.reply_open = true;
        }
    }
    fn thinking(&mut self, text: &str) {
        self.chunk("agent_thought_chunk", text);
    }
    fn end_reply(&mut self) {
        if self.reply_open {
            self.chunk("agent_message_chunk", "\n\n");
            self.reply_open = false;
        }
    }
    fn tool_start(&mut self, name: &str, summary: &str) {
        self.calls += 1;
        let id = format!("call_{}", self.calls);
        let title = if summary.is_empty() { name.to_string() } else { format!("{name} {}", crate::util::clip(summary, 200)) };
        self.out.update(
            &self.session,
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind(name), "status": "in_progress", "rawInput": {"summary": summary}}),
        );
        self.open.push((id, name.to_string()));
    }
    fn tool_end(&mut self, name: &str, output: &ToolOutput) {
        let Some(at) = self.open.iter().position(|(_, open)| open == name) else { return };
        let (id, _) = self.open.remove(at);
        let status = if output.is_error { "failed" } else { "completed" };
        let text = crate::util::clip(&output.content, 4000);
        self.out.update(
            &self.session,
            json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": status, "content": [{"type": "content", "content": {"type": "text", "text": text}}]}),
        );
    }
    fn approve(&mut self, name: &str, summary: &str, reason: &str) -> Approval {
        self.calls += 1;
        let id = format!("call_{}", self.calls);
        let title = format!("{name} {}", crate::util::clip(summary, 500));
        let params = json!({
            "sessionId": self.session,
            "toolCall": {"toolCallId": id, "title": title, "kind": kind(name), "status": "pending",
                         "content": [{"type": "content", "content": {"type": "text", "text": reason}}],
                         "rawInput": {"summary": summary}},
            "options": [
                {"optionId": "allow-once", "name": "Allow", "kind": "allow_once"},
                {"optionId": "allow-always", "name": "Always allow", "kind": "allow_always"},
                {"optionId": "reject-once", "name": "Don't allow", "kind": "reject_once"}
            ]
        });
        answer(self.pending.ask(self.out, "session/request_permission", params).as_ref())
    }
    fn notice(&mut self, text: &str) {
        self.chunk("agent_thought_chunk", &format!("{text}\n"));
    }
    fn error(&mut self, text: &str) {
        self.chunk("agent_message_chunk", &format!("\n\nError: {text}"));
    }
}

/// The client's answer to a permission request. Anything but a selected allow is a no.
pub fn answer(result: Option<&Value>) -> Approval {
    let outcome = result.and_then(|r| r.get("outcome"));
    if outcome.and_then(|o| o.get("outcome")).and_then(Value::as_str) != Some("selected") {
        return Approval::No;
    }
    match outcome.and_then(|o| o.get("optionId")).and_then(Value::as_str) {
        Some("allow-once") => Approval::Once,
        Some("allow-always") => Approval::Always,
        _ => Approval::No,
    }
}

/// The prompt's text: text blocks as they are, a resource's text in a fence, a link as its address.
pub fn prompt_text(blocks: &Value) -> String {
    let mut parts = Vec::new();
    for block in blocks.as_array().into_iter().flatten() {
        match block["type"].as_str().unwrap_or_default() {
            "text" => parts.push(block["text"].as_str().unwrap_or_default().to_string()),
            "resource_link" => parts.push(block["uri"].as_str().unwrap_or_default().to_string()),
            "resource" => {
                let r = &block["resource"];
                if let Some(text) = r["text"].as_str() {
                    parts.push(format!("{}:\n```\n{text}\n```", r["uri"].as_str().unwrap_or_default()));
                }
            }
            _ => {}
        }
    }
    parts.join("\n\n")
}

/// Incoming messages: requests and notifications for the main loop; answers go to whoever waits for them, and a
/// cancel sets the flag at once, since the loop is busy with the turn it cancels.
fn read(pending: Pending, cancel: Arc<AtomicBool>) -> Receiver<Value> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if message.get("method").is_none() {
                if let Some(id) = message.get("id").and_then(Value::as_u64) {
                    pending.answered(id, message);
                }
                continue;
            }
            if message["method"] == "session/cancel" {
                cancel.store(true, Ordering::Relaxed);
            }
            if tx.send(message).is_err() {
                break;
            }
        }
        pending.close();
    });
    rx
}

/// Runs until stdin closes.
pub fn serve(agent: &mut Agent) {
    let out = Out::new(Box::new(std::io::stdout()));
    let pending = Pending::default();
    let incoming = read(pending.clone(), agent.cancel.clone());
    // A prompt that came while a turn ran waits here.
    let mut queued: std::collections::VecDeque<Value> = Default::default();
    loop {
        let message = match queued.pop_front() {
            Some(m) => m,
            None => match incoming.recv() {
                Ok(m) => m,
                Err(_) => break,
            },
        };
        let id = message.get("id").cloned();
        let params = &message["params"];
        let method = message["method"].as_str().unwrap_or_default().to_string();
        let Some(id) = id else { continue }; // notifications: cancel was handled by the reader
        match method.as_str() {
            "initialize" => out.result(
                &id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "agentCapabilities": {
                        "loadSession": true,
                        "promptCapabilities": {"image": false, "audio": false, "embeddedContext": true},
                        "mcpCapabilities": {"http": false, "sse": false}
                    },
                    "agentInfo": {"name": "bla", "title": "bla — Helmholtz Blablador", "version": env!("CARGO_PKG_VERSION")},
                    "authMethods": []
                }),
            ),
            "authenticate" => out.result(&id, json!({})),
            "session/new" => {
                let cwd = params["cwd"].as_str().map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir());
                let Some(cwd) = cwd else {
                    out.error(&id, -32602, "cwd must be an absolute path to a folder");
                    continue;
                };
                let session = Session::new(&cwd, &agent.model.clone());
                agent.switch(session);
                out.result(&id, json!({"sessionId": agent.session.id}));
            }
            "session/load" => {
                let wanted = params["sessionId"].as_str().unwrap_or_default();
                match Session::open(wanted) {
                    Ok(session) => {
                        agent.switch(session);
                        for m in agent.session.messages.clone() {
                            let kind = match m.role.as_str() {
                                "user" => "user_message_chunk",
                                "assistant" => "agent_message_chunk",
                                _ => continue,
                            };
                            if !m.content.trim().is_empty() {
                                out.update(&agent.session.id, json!({"sessionUpdate": kind, "content": {"type": "text", "text": m.content}}));
                            }
                        }
                        out.result(&id, json!({}));
                    }
                    Err(e) => out.error(&id, -32002, &e),
                }
            }
            "session/prompt" => {
                if params["sessionId"].as_str() != Some(agent.session.id.as_str()) {
                    out.error(&id, -32602, "no such session: start one with session/new or session/load");
                    continue;
                }
                agent.cancel.store(false, Ordering::Relaxed);
                let question = prompt_text(&params["prompt"]);
                let mut ui = AcpUi { out: &out, pending: &pending, session: agent.session.id.clone(), calls: 0, open: Vec::new(), reply_open: false };
                let stop = prompt(agent, &question, &mut ui);
                // A cancel's prompt ends with cancelled, never an error.
                let stop = if agent.cancel.swap(false, Ordering::Relaxed) { "cancelled" } else { stop };
                out.result(&id, json!({"stopReason": stop}));
                // Anything that came in meanwhile, in order.
                while let Ok(m) = incoming.try_recv() {
                    queued.push_back(m);
                }
            }
            _ => out.error(&id, -32601, &format!("bla does not do {method}")),
        }
    }
}

/// One prompt: a slash command as in a chat (its text is the answer, its prompt the turn), else a turn.
fn prompt(agent: &mut Agent, question: &str, ui: &mut AcpUi) -> &'static str {
    let mut question = question.to_string();
    if let Some(rest) = question.trim().strip_prefix('/') {
        let (name, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let (name, rest) = (name.to_string(), rest.trim().to_string());
        match agent.command(&name, &rest) {
            Some(Ok(CommandResult::Output(text))) => {
                ui.text(&text);
                return "end_turn";
            }
            Some(Ok(CommandResult::Prompt(p))) => question = p,
            Some(Err(e)) => {
                ui.error(&e);
                return "end_turn";
            }
            None => {}
        }
    }
    match agent.turn(&question, ui) {
        Ok(()) => "end_turn",
        Err(e) => {
            ui.error(&e);
            "end_turn"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_permission_is_yes_only_when_an_allow_was_picked() {
        assert!(matches!(answer(Some(&json!({"outcome": {"outcome": "selected", "optionId": "allow-once"}}))), Approval::Once));
        assert!(matches!(answer(Some(&json!({"outcome": {"outcome": "selected", "optionId": "allow-always"}}))), Approval::Always));
        assert!(matches!(answer(Some(&json!({"outcome": {"outcome": "selected", "optionId": "reject-once"}}))), Approval::No));
        assert!(matches!(answer(Some(&json!({"outcome": {"outcome": "cancelled"}}))), Approval::No));
        assert!(matches!(answer(Some(&json!({"outcome": {"outcome": "something new"}}))), Approval::No));
        assert!(matches!(answer(None), Approval::No), "a client that went away");
    }

    #[test]
    fn a_prompt_becomes_text() {
        let blocks = json!([
            {"type": "text", "text": "/paper multiverses"},
            {"type": "resource_link", "uri": "file:///tmp/notes.md", "name": "notes.md"},
            {"type": "resource", "resource": {"uri": "file:///tmp/a.txt", "text": "hello"}},
            {"type": "image", "mimeType": "image/png", "data": "AAAA"}
        ]);
        assert_eq!(prompt_text(&blocks), "/paper multiverses\n\nfile:///tmp/notes.md\n\nfile:///tmp/a.txt:\n```\nhello\n```");
    }

    #[test]
    fn tools_have_acp_kinds() {
        assert_eq!(kind("bash"), "execute");
        assert_eq!(kind("edit"), "edit");
        assert_eq!(kind("lean_verify"), "execute");
        assert_eq!(kind("something"), "other");
    }
}
