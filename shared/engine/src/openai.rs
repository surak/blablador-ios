//! The OpenAI-compatible chat wire (Blablador's): the history as the endpoint takes it, streamed replies folded into a
//! message, and the retries that find out what a model's server refuses (pictures, earlier reasoning, a thinking
//! effort, an optional field) and remember it. How the bytes travel is the host's: a [Transport].

use crate::llm::{Delta, Message, Provider, Reply, Request, ToolCall, Usage};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How requests reach the endpoint. bla sends them with its own blocking client, the desktop app with its own.
pub trait Transport: Send + Sync {
    /// POSTs `body` as JSON to `path` under the endpoint and returns the answer's body as it streams. A refusal is an
    /// error that starts with `HTTP <status>`: the retries below read that.
    fn post(&self, path: &str, body: &Value) -> Result<Box<dyn std::io::Read + Send>, String>;
    /// GETs `path` under the endpoint as JSON.
    fn get(&self, path: &str) -> Result<Value, String>;
}

/// The sampling fields for a request: the user's `sampling` setting when it is an object, nothing when it is false,
/// else what the model family's makers recommend.
pub fn sampling_fields(setting: &Value, model: &str, effort: Option<&str>) -> Value {
    match setting {
        Value::Object(fields) => Value::Object(fields.clone()),
        Value::Bool(false) => Value::Object(Default::default()),
        _ => {
            let mut out = serde_json::Map::new();
            if let Some((temperature, top_p)) = blablador_models::recommended_sampling(model, effort != Some("off")) {
                out.insert("temperature".into(), temperature.into());
                if let Some(p) = top_p {
                    out.insert("top_p".into(), p.into());
                }
            }
            Value::Object(out)
        }
    }
}

/// What a provider found out about each model's server by being refused, so the wasted round-trip happens once.
/// Shared between providers for the same endpoint with [OpenAi::with_learned].
#[derive(Default)]
pub struct Learned {
    /// Models that answered 400 or 422 while an effort was attached, and went through without it. Noted
    /// so the wasted round-trip happens once rather than on every request, and so the pages can say the
    /// effort is being ignored instead of showing a level that never leaves the machine.
    pub no_effort: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Models that refused a request with pictures and took it without: they get notes in place of pictures.
    pub blind: std::sync::Mutex<std::collections::HashSet<String>>,
    /// Models whose server refused a request carrying earlier reasoning and took it without: it is left out for them.
    pub no_reasoning: std::sync::Mutex<std::collections::HashSet<String>>,
}

pub struct OpenAi {
    transport: Box<dyn Transport>,
    learned: std::sync::Arc<Learned>,
    /// The endpoint's model list and when it was read, kept a minute: the context window and the real model behind an
    /// alias both come from it, and both are asked for at the start and at every /model.
    listing: std::sync::Mutex<Option<(std::time::Instant, Value)>>,
    /// The `sampling` setting: see [sampling_fields].
    sampling: Value,
    /// Whether the request's effort is sent as `reasoning_effort` fields. Off for a host that sends its own (the
    /// desktop app tries each family's own fields in turn).
    send_effort: bool,
}

impl OpenAi {
    pub fn new(transport: Box<dyn Transport>) -> OpenAi {
        OpenAi { transport, learned: Default::default(), listing: Default::default(), sampling: Value::Null, send_effort: true }
    }

    /// The same, with the user's `sampling` setting in place of the recommended one.
    pub fn with_sampling(mut self, sampling: Value) -> OpenAi {
        self.sampling = sampling;
        self
    }

    /// The same, sharing what is learned with other providers for this endpoint (the desktop app makes one a turn).
    pub fn with_learned(mut self, learned: std::sync::Arc<Learned>) -> OpenAi {
        self.learned = learned;
        self
    }

    /// The same, leaving the effort fields to the transport.
    pub fn without_effort_fields(mut self) -> OpenAi {
        self.send_effort = false;
        self
    }

    /// Sends through another transport from now on, keeping what was learned.
    pub fn set_transport(&mut self, transport: Box<dyn Transport>) {
        self.transport = transport;
    }

    /// This model's entry in the endpoint's list, read at most once a minute.
    fn entry(&self, model: &str) -> Option<Value> {
        let mut kept = self.listing.lock().unwrap_or_else(|e| e.into_inner());
        if kept.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(60)) {
            *kept = Some((std::time::Instant::now(), self.transport.get("models").ok()?));
        }
        kept.as_ref()?.1["data"].as_array()?.iter().find(|m| m["id"].as_str() == Some(model)).cloned()
    }
}

/// The OpenAI wire form of the history.
pub fn wire_messages(system: &str, messages: &[Message]) -> Vec<Value> {
    wire(system, messages, true, true)
}

/// Says where a picture was, for a model that can't see: what it would have been shown.
const UNSEEN: &str = "[A picture was here, but this model can't see pictures: use look_at_image to ask about it.]";

/// The messages as the endpoint takes them. With `see`, pictures go as image parts; a tool's go in a user message
/// right after the tool results, since a tool message carries only text. Without, each becomes a note. With `think`,
/// an assistant message carries its reasoning back: thinking models (DeepSeek, Kimi, GLM, Qwen, gpt-oss) lose their plan
/// between tool calls without it, and DeepSeek and Kimi refuse a tool-call turn that lacks it. It goes as
/// `reasoning_content`, which most servers read, and as `reasoning`, which vLLM and Ollama read.
///
/// Roles alternate, as some chat templates insist: a note from bla right after tool results goes in the last result,
/// and user messages in a row (a tool's picture, mail, what the user typed meanwhile) go as one.
pub fn wire(system: &str, messages: &[Message], see: bool, think: bool) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(messages.len() + 1);
    if !system.is_empty() {
        out.push(json!({"role": "system", "content": system}));
    }
    let parts = |text: &str, images: &[String]| -> Value {
        let mut parts = vec![json!({"type": "text", "text": text})];
        parts.extend(images.iter().map(|url| json!({"type": "image_url", "image_url": {"url": url}})));
        Value::from(parts)
    };
    // A user message, joined to the one before it if that is a user message too.
    let user = |out: &mut Vec<Value>, content: Value| {
        if let Some(last) = out.last_mut().filter(|m| m["role"] == "user") {
            let as_parts = |c: &Value| match c {
                Value::Array(a) => a.clone(),
                other => vec![json!({"type": "text", "text": other.as_str().unwrap_or_default()})],
            };
            last["content"] = match (&last["content"], &content) {
                (Value::String(a), Value::String(b)) => Value::from(format!("{a}\n\n{b}")),
                (a, b) => Value::from([as_parts(a), as_parts(b)].concat()),
            };
        } else {
            out.push(json!({"role": "user", "content": content}));
        }
    };
    let mut pending: Vec<String> = Vec::new();
    for (n, m) in messages.iter().enumerate() {
        let text = if !see && !m.images.is_empty() { format!("{}\n{UNSEEN}", m.content).trim().to_string() } else { m.content.clone() };
        // A tool's pictures wait until the results and the notes after them are all in.
        let flush = |out: &mut Vec<Value>, pending: &mut Vec<String>| {
            if !pending.is_empty() && messages.get(n + 1).is_none_or(|next| next.role != "tool" && !next.note) {
                user(out, parts("The picture from the tool result above.", pending));
                pending.clear();
            }
        };
        match m.role.as_str() {
            "tool" => {
                out.push(json!({"role": "tool", "tool_call_id": m.tool_call_id, "content": text}));
                if see {
                    pending.extend(m.images.iter().cloned());
                }
                flush(&mut out, &mut pending);
                continue;
            }
            "user" if m.note && out.last().is_some_and(|l| l["role"] == "tool") => {
                let last = out.last_mut().unwrap();
                last["content"] = Value::from(format!("{}\n\n[{text}]", last["content"].as_str().unwrap_or_default()));
                flush(&mut out, &mut pending);
                continue;
            }
            "user" if see && !m.images.is_empty() => {
                user(&mut out, parts(&text, &m.images));
                continue;
            }
            "user" => {
                user(&mut out, Value::from(text));
                continue;
            }
            _ => {}
        }
        let m = &Message { content: text, ..m.clone() };
        match m.role.as_str() {
            "assistant" => {
                let mut v = json!({"role": "assistant", "content": if m.content.is_empty() && !m.tool_calls.is_empty() { Value::Null } else { Value::from(m.content.clone()) }});
                if !m.tool_calls.is_empty() {
                    v["tool_calls"] = m
                        .tool_calls
                        .iter()
                        .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": if c.arguments.is_empty() { "{}" } else { &c.arguments }}}))
                        .collect();
                }
                if think && !m.reasoning.is_empty() {
                    v["reasoning_content"] = Value::from(m.reasoning.clone());
                    v["reasoning"] = Value::from(m.reasoning.clone());
                }
                out.push(v);
            }
            _ => out.push(json!({"role": m.role, "content": m.content})),
        }
    }
    out
}

/// Request fields for a thinking effort.
pub fn effort_fields(effort: &str) -> Value {
    match effort {
        "off" => json!({"reasoning_effort": "low", "chat_template_kwargs": {"enable_thinking": false, "thinking": false}}),
        "max" => json!({"reasoning_effort": "high"}),
        other => json!({"reasoning_effort": other}),
    }
}

/// Folds one streamed chunk into the reply; returns text and thinking to show.
pub struct StreamState {
    pub content: String,
    pub reasoning: String,
    pub calls: Vec<ToolCall>,
    pub finish: String,
    pub usage: Option<Usage>,
}

impl StreamState {
    pub fn new() -> StreamState {
        StreamState { content: String::new(), reasoning: String::new(), calls: Vec::new(), finish: String::new(), usage: None }
    }

    pub fn feed(&mut self, chunk: &Value, on: &mut dyn FnMut(Delta)) {
        if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(Usage { input: u["prompt_tokens"].as_u64().unwrap_or(0), output: u["completion_tokens"].as_u64().unwrap_or(0) });
        }
        let Some(choice) = chunk["choices"].get(0) else { return };
        if let Some(f) = choice["finish_reason"].as_str() {
            self.finish = f.into();
        }
        let delta = &choice["delta"];
        for key in ["reasoning_content", "reasoning"] {
            if let Some(t) = delta[key].as_str().filter(|t| !t.is_empty()) {
                self.reasoning.push_str(t);
                on(Delta::Thinking(t));
            }
        }
        if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.content.push_str(t);
            on(Delta::Text(t));
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for (n, c) in calls.iter().enumerate() {
                let index = c["index"].as_u64().map(|i| i as usize).unwrap_or(n);
                // A broken or hostile server can't make us allocate without end.
                if index > self.calls.len() + 64 {
                    continue;
                }
                while self.calls.len() <= index {
                    self.calls.push(ToolCall::default());
                }
                let call = &mut self.calls[index];
                if let Some(id) = c["id"].as_str().filter(|s| !s.is_empty()) {
                    call.id = id.into();
                }
                if let Some(name) = c["function"]["name"].as_str() {
                    call.name.push_str(name);
                }
                if let Some(args) = c["function"]["arguments"].as_str() {
                    call.arguments.push_str(args);
                }
            }
        }
    }

    pub fn into_reply(mut self) -> Reply {
        self.calls.retain(|c| !c.name.is_empty());
        for (n, c) in self.calls.iter_mut().enumerate() {
            if c.id.is_empty() {
                c.id = format!("call_{n}_{}", crate::util::random_hex(8));
            }
        }
        Reply {
            message: Message {
                role: "assistant".into(),
                content: self.content,
                tool_calls: self.calls,
                tool_call_id: None,
                reasoning: self.reasoning,
                images: Vec::new(),
                note: false,
            },
            usage: self.usage,
            finish: self.finish,
        }
    }
}

impl std::ops::Deref for OpenAi {
    type Target = Learned;
    fn deref(&self) -> &Learned {
        &self.learned
    }
}

impl Provider for OpenAi {
    fn ignores_effort(&self, model: &str) -> bool {
        self.no_effort.lock().unwrap().contains(model)
    }

    fn name(&self) -> &str {
        "openai"
    }

    fn takes_reasoning(&self, model: &str) -> bool {
        !self.no_reasoning.lock().unwrap().contains(model)
    }

    fn stream(&self, request: &Request, on: &mut dyn FnMut(Delta), cancel: &AtomicBool) -> Result<Reply, String> {
        let pictures = request.messages.iter().any(|m| !m.images.is_empty());
        let see = !self.blind.lock().unwrap().contains(request.model);
        let think = !self.no_reasoning.lock().unwrap().contains(request.model);
        let mut body = json!({
            "model": request.model,
            "messages": wire(request.system, request.messages, see, think),
            "stream": true,
            "stream_options": {"include_usage": true},
        });
        if !request.tools.is_empty() {
            body["tools"] = Value::from(request.tools.to_vec());
        }
        if let (Some(b), Value::Object(extra)) = (body.as_object_mut(), sampling_fields(&self.sampling, request.model, request.effort)) {
            b.extend(extra);
        }
        // A model already known not to take an effort is not asked twice: the first refusal was enough.
        let sent_effort = request.effort.filter(|_| self.send_effort && !self.ignores_effort(request.model));
        if let Some(effort) = sent_effort {
            if let (Some(b), Value::Object(extra)) = (body.as_object_mut(), effort_fields(effort)) {
                b.extend(extra);
            }
        }
        // A model that can't see refuses pictures: ask again with a note in their place, and remember.
        let mut unseen = None;
        let first = match self.transport.post("chat/completions", &body) {
            Err(e) if pictures && see && (e.starts_with("HTTP 400") || e.starts_with("HTTP 422")) => {
                let blind_messages = Value::from(wire(request.system, request.messages, false, think));
                let seeing = std::mem::replace(&mut body["messages"], blind_messages.clone());
                let again = self.transport.post("chat/completions", &body);
                if again.is_ok() {
                    self.blind.lock().unwrap().insert(request.model.to_string());
                } else {
                    // Maybe not the pictures (an optional field, say): they go back for the retries below, which
                    // fall back to these messages if the model refuses both.
                    body["messages"] = seeing;
                    unseen = Some(blind_messages);
                }
                again
            }
            other => other,
        };
        // A server that doesn't take reasoning back answers 400: ask again without it, and remember.
        let thought = think && request.messages.iter().any(|m| m.role == "assistant" && !m.reasoning.is_empty());
        let first = match first {
            Err(e) if thought && (e.starts_with("HTTP 400") || e.starts_with("HTTP 422")) => {
                let plain = |see| Value::from(wire(request.system, request.messages, see, false));
                let thinking = std::mem::replace(&mut body["messages"], plain(see));
                match self.transport.post("chat/completions", &body) {
                    Ok(r) => {
                        self.no_reasoning.lock().unwrap().insert(request.model.to_string());
                        Ok(r)
                    }
                    // Not the reasoning, then: the field retries below go with it as before.
                    Err(e) => {
                        body["messages"] = thinking;
                        Err(e)
                    }
                }
            }
            other => other,
        };
        // Servers that don't know an optional field answer 400; ask again without them.
        let response = match first {
            Err(e) if e.starts_with("HTTP 400") || e.starts_with("HTTP 422") => {
                let had_effort = body.as_object().is_some_and(|b| b.contains_key("reasoning_effort"));
                if let Some(b) = body.as_object_mut() {
                    for key in ["reasoning_effort", "chat_template_kwargs"] {
                        b.remove(key);
                    }
                }
                // Drop the effort alone first. Taking stream_options with it would cost the usage report,
                // and with it the only exact token count there is.
                match (had_effort, self.transport.post("chat/completions", &body)) {
                    (true, Ok(r)) => {
                        self.no_effort.lock().unwrap().insert(request.model.to_string());
                        r
                    }
                    (_, Ok(r)) => r,
                    (_, Err(_)) => {
                        if let Some(b) = body.as_object_mut() {
                            b.remove("stream_options");
                        }
                        // Refused for a field and the pictures or the reasoning as well: try without those
                        // too, one at a time and then both, and remember what it took.
                        let mut tries = vec![(see, think)];
                        if thought {
                            tries.push((see, false));
                        }
                        if unseen.is_some() {
                            tries.push((false, think));
                            if thought {
                                tries.push((false, false));
                            }
                        }
                        let mut last = Err(String::new());
                        for (i, (see_now, think_now)) in tries.into_iter().enumerate() {
                            if i > 0 {
                                body["messages"] = Value::from(wire(request.system, request.messages, see_now, think_now));
                            }
                            last = self.transport.post("chat/completions", &body);
                            if last.is_ok() {
                                if see && !see_now {
                                    self.blind.lock().unwrap().insert(request.model.to_string());
                                }
                                if think && !think_now {
                                    self.no_reasoning.lock().unwrap().insert(request.model.to_string());
                                }
                                break;
                            }
                        }
                        last?
                    }
                }
            }
            other => other?,
        };
        let mut state = StreamState::new();
        let reader = BufReader::new(response);
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) {
                state.finish = "cancelled".into();
                state.calls.clear();
                break;
            }
            let line = line.map_err(|e| format!("the connection broke: {e}"))?;
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                break;
            }
            if let Ok(chunk) = serde_json::from_str::<Value>(data) {
                if let Some(message) = chunk["error"]["message"].as_str() {
                    return Err(message.to_string());
                }
                state.feed(&chunk, on);
            }
        }
        Ok(state.into_reply())
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let v = self.transport.get("models")?;
        let mut ids: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect();
        ids.sort();
        Ok(ids)
    }

    fn models_with_context(&self) -> Result<Vec<(String, Option<u64>)>, String> {
        let v = self.transport.get("models")?;
        let mut list: Vec<(String, Option<u64>)> =
            v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(|id| (id.to_string(), crate::context::from_entry(m)))).collect();
        list.sort();
        Ok(list)
    }

    fn context_length(&self, model: &str) -> Option<u64> {
        crate::context::from_entry(&self.entry(model)?)
    }

    /// What `/models` says is behind this name: Blablador's aliases and long names have a `root`, the model itself
    /// (`alias-fast` is `openai/gpt-oss-120b`).
    fn model_root(&self, model: &str) -> Option<String> {
        let root = self.entry(model)?["root"].as_str()?.trim().to_string();
        // Some roots are where the weights sit on the server (/p/scratch/…/DeepSeek-V4.1-Flash-1214): the model is the
        // last part, and the server's paths are not the model's business.
        let root = if root.starts_with('/') { root.rsplit('/').find(|p| !p.is_empty()).unwrap_or_default().to_string() } else { root };
        (!root.is_empty() && root != model).then_some(root)
    }
}
