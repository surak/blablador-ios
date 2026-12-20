//! Model provider for OpenAI-compatible endpoints (Blablador by default). The wire, the stream and the retries are the
//! shared engine's ([blablador_engine::openai]); this is how bla sends the bytes: its own blocking client, the live key,
//! and the rate-limit bookkeeping other agents on the same key read.

use crate::llm::{Delta, Provider, Reply, Request};
use crate::plugin::Plugin;
use blablador_engine::openai::Transport;
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
use blablador_engine::openai::{wire, wire_messages, StreamState};
#[cfg(test)]
use crate::llm::{Message, ToolCall, Usage};
#[cfg(test)]
use serde_json::json;

/// How long a reply may send nothing at all before its connection counts as dead. Models stream their reasoning,
/// so minutes of silence mean a connection that died without closing (a dropped VPN): it used to take ten minutes
/// to notice. Images and other slow requests that answer in one piece go through `blablador`'s own agent.
pub const SILENCE: Duration = Duration::from_secs(180);

/// bla's way to the endpoint.
struct Ureq {
    endpoint: String,
    key: String,
    agent: ureq::Agent,
}

impl Ureq {
    /// The key to send now: the one saved since this was built wins, so `/login` in the chat takes effect at once.
    fn live_key(&self) -> Result<String, String> {
        let key = crate::secret::api_key().filter(|k| !k.trim().is_empty()).unwrap_or_else(|| self.key.clone());
        if key.trim().is_empty() {
            return Err("No API key. Run `bla login`, or set BLABLADOR_API_KEY.".into());
        }
        Ok(key)
    }

    fn post(&self, path: &str, body: &Value) -> Result<crate::http::Response, String> {
        // The key as it is now, not as it was at startup: a key given by /login in the chat must work at once, and
        // bla can be started with no key at all.
        let key = self.live_key()?;
        match crate::http::check(
            self.agent
                .post(&format!("{}/{path}", self.endpoint))
                .header("Authorization", &format!("Bearer {key}"))
                .header("Content-Type", "application/json")
                .send(body.to_string()),
        ) {
            Ok(r) => {
                // It answered, so any hold other agents were waiting out is over: say so once rather than leave
                // them sitting through the rest of a Retry-After the gateway has stopped enforcing.
                crate::pace::answered(body["model"].as_str().unwrap_or_default());
                Ok(r)
            }
            Err(crate::http::Failure::Status(code, r)) => {
                // Read before the body is consumed: on a 429 this is the only thing the gateway tells us
                // about its limits, since it sends no quota headers at all.
                let retry = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
                let text = crate::http::text(r).unwrap_or_default();
                let message = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().or(v["detail"].as_str()).map(String::from))
                    .unwrap_or_else(|| crate::util::clip(&text, 300).to_string());
                if code == 429 {
                    let model = body["model"].as_str().unwrap_or_default();
                    crate::stats::record_limit(model, retry);
                    // Tell every other agent on this key, so they wait rather than each spending a request to
                    // be refused the same way.
                    crate::pace::refused(model, retry);
                    // Limits are counted per model, so say which one and for how long: the next thing the
                    // user wants to know is whether a smaller model would go through right now.
                    let wait = retry.map(|s| format!(" Try again in {s}s.")).unwrap_or_default();
                    return Err(format!("Rate limit reached for {model}.{wait} ({message})"));
                }
                Err(format!("HTTP {code}: {message}"))
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

impl Transport for Ureq {
    fn post(&self, path: &str, body: &Value) -> Result<Box<dyn std::io::Read + Send>, String> {
        Ok(Box::new(crate::http::reader(Ureq::post(self, path, body)?)))
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        let key = self.live_key()?;
        let response = self.agent.get(&format!("{}/{path}", self.endpoint)).header("Authorization", &format!("Bearer {key}")).call();
        let response = crate::http::check(response).map_err(|e| e.to_string())?;
        crate::http::json(response)
    }
}

pub struct OpenAi {
    inner: blablador_engine::openai::OpenAi,
    #[cfg(test)]
    endpoint: String,
    #[cfg(test)]
    key: String,
}

/// What the engine's provider learned about each model, for the tests.
impl std::ops::Deref for OpenAi {
    type Target = blablador_engine::openai::OpenAi;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl OpenAi {
    pub fn new(endpoint: &str, key: String, allow_insecure: bool) -> Result<OpenAi, String> {
        let endpoint = endpoint.trim().trim_end_matches('/').to_string();
        let host = endpoint.split("://").nth(1).unwrap_or_default().split(['/', ':']).next().unwrap_or_default();
        let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
        if endpoint.starts_with("http://") && !local && !allow_insecure {
            return Err(format!("{endpoint} is plain http: the key would travel unencrypted. Use https, or set allowInsecureHttp."));
        }
        if !endpoint.starts_with("https://") && !endpoint.starts_with("http://") {
            return Err(format!("{endpoint} is not an http(s) address"));
        }
        let agent = crate::http::agent(Duration::from_secs(20), Some(SILENCE));
        let transport = Ureq { endpoint: endpoint.clone(), key: key.clone(), agent };
        Ok(OpenAi {
            inner: blablador_engine::openai::OpenAi::new(Box::new(transport)),
            #[cfg(test)]
            endpoint,
            #[cfg(test)]
            key,
        })
    }

    /// The same, with the user's `sampling` setting in place of the recommended one.
    pub fn with_sampling(mut self, sampling: Value) -> OpenAi {
        self.inner = self.inner.with_sampling(sampling);
        self
    }

    /// The same, giving up after `silence` without a byte instead of `SILENCE` (the tests' short wait).
    #[cfg(test)]
    pub fn with_silence(mut self, silence: Duration) -> OpenAi {
        let agent = crate::http::agent(Duration::from_secs(20), Some(silence));
        self.inner.set_transport(Box::new(Ureq { endpoint: self.endpoint.clone(), key: self.key.clone(), agent }));
        self
    }
}

impl Provider for OpenAi {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn stream(&self, request: &Request, on: &mut dyn FnMut(Delta), cancel: &AtomicBool) -> Result<Reply, String> {
        self.inner.stream(request, on, cancel)
    }
    fn models(&self) -> Result<Vec<String>, String> {
        self.inner.models()
    }
    fn context_length(&self, model: &str) -> Option<u64> {
        self.inner.context_length(model)
    }
    fn takes_reasoning(&self, model: &str) -> bool {
        self.inner.takes_reasoning(model)
    }
    fn model_root(&self, model: &str) -> Option<String> {
        self.inner.model_root(model)
    }
    fn ignores_effort(&self, model: &str) -> bool {
        self.inner.ignores_effort(model)
    }
    fn models_with_context(&self) -> Result<Vec<(String, Option<u64>)>, String> {
        self.inner.models_with_context()
    }
}

pub struct OpenAiPlugin {
    provider: Arc<OpenAi>,
}

impl OpenAiPlugin {
    pub fn new(provider: OpenAi) -> OpenAiPlugin {
        OpenAiPlugin { provider: Arc::new(provider) }
    }
}

impl Plugin for OpenAiPlugin {
    fn name(&self) -> &str {
        "openai"
    }
    fn description(&self) -> &str {
        "Model provider for OpenAI-compatible endpoints (Blablador)"
    }
    fn providers(&self) -> Vec<Arc<dyn Provider>> {
        vec![self.provider.clone()]
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tools_picture_follows_the_tool_results_and_a_blind_model_gets_a_note() {
        let mut called = Message::assistant_text("");
        called.tool_calls = vec![
            ToolCall { id: "1".into(), name: "read".into(), arguments: "{}".into() },
            ToolCall { id: "2".into(), name: "read".into(), arguments: "{}".into() },
        ];
        let mut seen = Message::tool("1", "Read the picture a.png");
        seen.images = vec!["data:image/png;base64,AAAA".into()];
        let mut asked = Message::user("and this?");
        asked.images = vec!["data:image/jpeg;base64,BBBB".into()];
        let messages = vec![called, seen, Message::tool("2", "text"), asked];
        let w = wire("", &messages, true, true);
        let roles: Vec<&str> = w.iter().map(|m| m["role"].as_str().unwrap()).collect();
        // Nothing comes between the tool results; the picture follows them, in one user message with the next.
        assert_eq!(roles, ["assistant", "tool", "tool", "user"]);
        assert_eq!(w[3]["content"][1]["image_url"]["url"], "data:image/png;base64,AAAA");
        assert_eq!(w[3]["content"][2]["text"], "and this?");
        assert_eq!(w[3]["content"][3]["image_url"]["url"], "data:image/jpeg;base64,BBBB");
        let blind = wire("", &messages, false, true);
        assert_eq!(blind.len(), 4);
        assert!(blind[1]["content"].as_str().unwrap().contains("look_at_image"));
        assert!(blind[3]["content"].as_str().unwrap().starts_with("and this?"));
        assert!(!serde_json::to_string(&blind).unwrap().contains("base64"));
    }

    use super::*;

    #[test]
    fn folds_streamed_tool_calls() {
        let mut state = StreamState::new();
        let mut shown = String::new();
        let chunks = [
            json!({"choices": [{"delta": {"reasoning_content": "hmm"}}]}),
            json!({"choices": [{"delta": {"content": "Looking"}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "a", "function": {"name": "read", "arguments": "{\"pa"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "th\":\"x\"}"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 1, "function": {"name": "bash", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5}}),
        ];
        for c in &chunks {
            state.feed(c, &mut |d| {
                if let Delta::Text(t) = d {
                    shown.push_str(t)
                }
            });
        }
        let reply = state.into_reply();
        assert_eq!(shown, "Looking");
        assert_eq!(reply.message.reasoning, "hmm");
        assert_eq!(reply.message.tool_calls[0], ToolCall { id: "a".into(), name: "read".into(), arguments: "{\"path\":\"x\"}".into() });
        assert_eq!(reply.message.tool_calls[1].name, "bash");
        assert!(!reply.message.tool_calls[1].id.is_empty());
        assert_eq!(reply.finish, "tool_calls");
        assert_eq!(reply.usage, Some(Usage { input: 10, output: 5 }));
    }

    #[test]
    fn roles_alternate() {
        let mut called = Message::assistant_text("");
        called.tool_calls = vec![ToolCall { id: "1".into(), name: "read".into(), arguments: "{}".into() }];
        let mut seen = Message::tool("1", "Read a.png");
        seen.images = vec!["data:image/png;base64,AAAA".into()];
        let messages = vec![Message::user("go"), Message::note("mail"), called, seen, Message::note("last step"), Message::user("steer")];
        let w = wire_messages("", &messages);
        let roles: Vec<&str> = w.iter().map(|m| m["role"].as_str().unwrap()).collect();
        // The note before any tool joins the user's message; the one after the results goes in the last of them, and
        // the picture and what the user typed go together.
        assert_eq!(roles, ["user", "assistant", "tool", "user"]);
        assert_eq!(w[0]["content"], "go\n\nmail");
        assert_eq!(w[2]["content"], "Read a.png\n\n[last step]");
        assert_eq!(w[3]["content"][1]["image_url"]["url"], "data:image/png;base64,AAAA");
        assert_eq!(w[3]["content"][2]["text"], "steer");
    }

    #[test]
    fn wire_form() {
        let messages = vec![
            Message::user("hi"),
            Message {
                role: "assistant".into(),
                tool_calls: vec![ToolCall { id: "1".into(), name: "read".into(), arguments: String::new() }],
                reasoning: "secret".into(),
                ..Default::default()
            },
            Message::tool("1", "file"),
        ];
        let wire = wire_messages("sys", &messages);
        assert_eq!(wire[0], json!({"role": "system", "content": "sys"}));
        assert_eq!(wire[2]["content"], Value::Null);
        assert_eq!(wire[2]["tool_calls"][0]["function"]["arguments"], "{}");
        // The reasoning goes back in both fields servers read.
        assert_eq!(wire[2]["reasoning_content"], "secret");
        assert_eq!(wire[2]["reasoning"], "secret");
        assert!(super::wire("sys", &messages, true, false)[2].get("reasoning_content").is_none());
        assert!(wire[1].get("reasoning_content").is_none());
        assert_eq!(wire[3], json!({"role": "tool", "tool_call_id": "1", "content": "file"}));
    }

    #[test]
    fn refuses_plain_http_elsewhere() {
        assert!(OpenAi::new("http://example.com/v1", "k".into(), false).is_err());
        assert!(OpenAi::new("http://localhost:8000/v1", "k".into(), false).is_ok());
        assert!(OpenAi::new("https://api.blablador.fz-juelich.de/v1/", "k".into(), false).is_ok());
        assert!(OpenAi::new("file:///etc/passwd", "k".into(), true).is_err());
    }

    #[test]
    fn a_silent_reply_counts_as_a_dead_connection() {
        // A server that starts the reply, streams one bit of reasoning, then says nothing: a connection that died.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0u8; 65536];
            let _ = socket.read(&mut buf);
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n");
            let _ = socket.write_all(b"data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Reading\"}}]}\n\n");
            let _ = socket.flush();
            // Held open, silent, far longer than the test waits: only the silence limit can end the reply.
            std::thread::sleep(Duration::from_secs(60));
        });
        let provider = OpenAi::new(&address, "k".into(), false).unwrap().with_silence(Duration::from_millis(500));
        fn request_owned() -> Request<'static> {
            Request { model: "m", system: "", messages: &[], tools: &[], effort: None }
        }
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(provider.stream(&request_owned(), &mut |_| {}, &AtomicBool::new(false)).map(|_| ()));
        });
        let answer = finished.recv_timeout(Duration::from_secs(45)).expect("still waiting on a silent connection");
        let Err(error) = answer else { panic!("a silent reply was taken as finished") };
        // The audit then waits for the network and tries again instead of setting the model aside.
        assert!(blablador_models::audit::is_network_error(&error), "{error}");
    }

    #[test]
    fn a_model_that_refuses_pictures_and_a_field_still_answers_without_both() {
        // Refuses any body with a picture or stream_options; answers the rest.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 65536];
                // Head and body: read until the declared length has come.
                loop {
                    let n = socket.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let Some(end) = text.find("\r\n\r\n") else {
                        if n == 0 {
                            break;
                        } else {
                            continue;
                        }
                    };
                    let length = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + length || n == 0 {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&got);
                if text.contains("image_url") || text.contains("stream_options") {
                    let _ = socket.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 2\r\nconnection: close\r\n\r\nno");
                } else {
                    let _ = socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n");
                }
            }
        });
        let provider = OpenAi::new(&address, "k".into(), false).unwrap();
        let mut asked = Message::user("what is this?");
        asked.images = vec!["data:image/png;base64,AAAA".into()];
        let messages = vec![asked];
        let request = Request { model: "m", system: "", messages: &messages, tools: &[], effort: None };
        let answer = provider.stream(&request, &mut |_| {}, &AtomicBool::new(false));
        assert!(answer.is_ok(), "{:?}", answer.err());
        assert!(provider.blind.lock().unwrap().contains("m"));
    }

    /// A fake endpoint that refuses any request whose body `refuses` and answers the rest with "hi"; also returns
    /// every body it was sent.
    pub fn serve(refuses: fn(&str) -> bool) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let bodies: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
        let kept = bodies.clone();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for socket in listener.incoming() {
                let mut socket = socket.unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = socket.read(&mut buf).unwrap_or(0);
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).to_string();
                    let Some(end) = text.find("\r\n\r\n") else { if n == 0 { break } else { continue } };
                    let length = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if got.len() >= end + 4 + length || n == 0 {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&got).to_string();
                kept.lock().unwrap().push(text.clone());
                if refuses(&text) {
                    let _ = socket.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 2\r\nconnection: close\r\n\r\nno");
                } else {
                    let _ = socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"hi\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n");
                }
            }
        });
        (address, bodies)
    }

    /// A server that refuses both a field and the reasoning still gets a request without either.
    #[test]
    fn a_server_that_refuses_reasoning_and_a_field_still_answers() {
        let mut thought = Message::assistant_text("");
        thought.reasoning = "plan".into();
        thought.tool_calls = vec![ToolCall { id: "1".into(), name: "read".into(), arguments: "{}".into() }];
        let mut asked = Message::user("what is this?");
        asked.images = vec!["data:image/png;base64,AAAA".into()];
        let messages = vec![asked, thought, Message::tool("1", "a")];
        let request = Request { model: "m", system: "", messages: &messages, tools: &[], effort: None };
        // Reasoning and stream_options refused.
        let (address, _) = serve(|b| b.contains("reasoning_content") || b.contains("stream_options"));
        let provider = OpenAi::new(&address, "k".into(), false).unwrap();
        assert!(provider.stream(&request, &mut |_| {}, &AtomicBool::new(false)).is_ok());
        assert!(provider.no_reasoning.lock().unwrap().contains("m"));
        assert!(!provider.blind.lock().unwrap().contains("m"));
        // Pictures, reasoning and stream_options all refused.
        let (address, _) = serve(|b| b.contains("reasoning_content") || b.contains("stream_options") || b.contains("image_url"));
        let provider = OpenAi::new(&address, "k".into(), false).unwrap();
        assert!(provider.stream(&request, &mut |_| {}, &AtomicBool::new(false)).is_ok());
        assert!(provider.no_reasoning.lock().unwrap().contains("m") && provider.blind.lock().unwrap().contains("m"));
    }

    #[test]
    fn reasoning_goes_back_until_the_server_refuses_it() {
        let mut thought = Message::assistant_text("");
        thought.reasoning = "plan: read a then b".into();
        thought.tool_calls = vec![ToolCall { id: "1".into(), name: "read".into(), arguments: "{}".into() }];
        let messages = vec![Message::user("go"), thought, Message::tool("1", "a")];
        let request = Request { model: "m", system: "", messages: &messages, tools: &[], effort: None };

        let (address, bodies) = serve(|_| false);
        let provider = OpenAi::new(&address, "k".into(), false).unwrap();
        assert!(provider.stream(&request, &mut |_| {}, &AtomicBool::new(false)).is_ok());
        assert!(bodies.lock().unwrap()[0].contains("plan: read a then b"));

        // A server that rejects the field: answered without it, and not offered it again.
        let (address, bodies) = serve(|body| body.contains("reasoning_content"));
        let provider = OpenAi::new(&address, "k".into(), false).unwrap();
        assert!(provider.stream(&request, &mut |_| {}, &AtomicBool::new(false)).is_ok());
        assert!(provider.stream(&request, &mut |_| {}, &AtomicBool::new(false)).is_ok());
        assert_eq!(bodies.lock().unwrap().len(), 3);
        assert!(!bodies.lock().unwrap()[2].contains("plan: read a then b"));
        // And what is no longer sent is no longer counted (#249).
        assert!(!provider.takes_reasoning("m") && provider.takes_reasoning("other"));
        let thought = "plan: read a then b".len() as u64;
        assert_eq!(request.bytes(true), request.bytes(false) + thought);
    }
}
