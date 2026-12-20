//! Client for Blablador's OpenAI-compatible API: models, streaming chat completions, embeddings and rerank.

use anyhow::{anyhow, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::time::Duration;

pub const DEFAULT_ENDPOINT: &str = "https://api.blablador.fz-juelich.de/v1";
/// Which model is for what lives in the shared crate, so `bla` and the app always give the same answer.
pub use blablador_models::{DEFAULT_MODEL, EMBEDDING_MODEL, RERANK_MODEL};
pub const FALLBACK_EMBEDDING_MODEL: &str = "alias-embeddings";

/// What a new key made for this app is called: "Blablador desktop (<OS>, <hostname>)".
#[cfg(test)]
pub fn key_name(os: &str, host: Option<&str>) -> String {
    blablador_models::handoff::desktop_key_name(os, host)
}

/// The Blablador Token Generator's form for a new key, filled in for this app (the fallback of the hand-off).
pub fn new_key_url() -> String {
    let name = crate::handoff::key_name();
    blablador_models::new_token_url(&name, &blablador_models::token_description(&name, &blablador_models::today()), 365)
}

#[cfg(test)]
mod key_tests {
    #[test]
    fn new_key_link_names_the_system() {
        assert_eq!(super::key_name("windows", Some("LAB-PC")), "Blablador desktop (Windows, LAB-PC)");
        assert_eq!(super::key_name("macos", None), "Blablador desktop (macOS)");
        assert_eq!(super::key_name("linux", Some("pi")), "Blablador desktop (Linux, pi)");
        let url = super::new_key_url();
        assert!(url.starts_with("https://token.blablador.fz-juelich.de/tokens/new?name=Blablador%20desktop%20%28"), "{url}");
        assert!(url.contains("&description=API%20key%20for%20Blablador%20desktop") && url.ends_with("&days=365"), "{url}");
    }

    #[test]
    fn plain_http_endpoints_are_refused_unless_local() {
        assert!(super::endpoint_error("https://api.blablador.fz-juelich.de/v1").is_none());
        assert!(super::endpoint_error("http://localhost:8000/v1").is_none());
        assert!(super::endpoint_error("http://127.0.0.1:8000/v1").is_none());
        assert!(super::endpoint_error("").is_none(), "the default endpoint is https");
        for bad in ["http://example.org/v1", "http://api.blablador.fz-juelich.de/v1", "ftp://example.org/v1", "not a url"] {
            assert!(super::endpoint_error(bad).is_some(), "{bad} must be refused");
        }
    }
}

/// A failed request, with the server's status so callers can react to 400s and 500s.
#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    pub body: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Server returned {}. {}", self.status, self.body)
    }
}

impl std::error::Error for HttpError {}

pub fn http_status(error: &anyhow::Error) -> Option<u16> {
    error.downcast_ref::<HttpError>().map(|e| e.status)
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

impl ToolCall {
    pub fn wire(&self) -> Value {
        json!({ "id": self.id, "type": "function", "function": { "name": self.name, "arguments": self.arguments } })
    }
}

/// What `stream_chat` reports. Chat replies stream through the agent engine; only an aside (and `complete`) read
/// these now, and not every field.
#[allow(dead_code)]
pub enum StreamEvent {
    Content(String),
    Reasoning(String),
    ToolCalls(Vec<ToolCall>),
    Usage { prompt: u64, completion: u64 },
    /// Why the reply ended (`stop`, `tool_calls`, `length`…), as the server said.
    Finish(String),
}

#[derive(Clone)]
pub struct Api {
    pub endpoint: String,
    pub key: String,
    /// Minutes to wait for a reply; 0 waits as long as it takes.
    pub timeout_minutes: u64,
    client: reqwest::Client,
    /// Set when the endpoint was refused; nothing is sent anywhere then.
    error: Option<String>,
}

/// Plain `http` to anything but this computer would send the key in the clear, as `bla` refuses it too.
pub fn endpoint_error(endpoint: &str) -> Option<String> {
    let endpoint = endpoint.trim();
    if endpoint.is_empty() || endpoint.starts_with("https://") {
        return None;
    }
    if endpoint.starts_with("http://") {
        let host = endpoint["http://".len()..].split(['/', ':']).next().unwrap_or_default();
        if matches!(host, "localhost" | "127.0.0.1" | "[::1]") {
            return None;
        }
        return Some(format!("{endpoint} is plain http: the key would travel unencrypted. Use https."));
    }
    Some(format!("{endpoint} is not an http(s) address"))
}

impl Api {
    pub fn new(endpoint: &str, key: &str, timeout_minutes: u64) -> Api {
        let client = reqwest::Client::builder()
            .user_agent(crate::api::user_agent())
            .connect_timeout(Duration::from_secs(30))
            // Something between here and Blablador forgets a connection that is quiet for about a minute, and a
            // video is minutes of quiet while it is made: the request then hung or failed with "timed out". Pings
            // and keep-alives keep it alive, as curl's and the Mac app's do.
            .http2_keep_alive_interval(Duration::from_secs(20))
            .http2_keep_alive_while_idle(true)
            .http2_keep_alive_timeout(Duration::from_secs(20))
            .tcp_keepalive(Duration::from_secs(60))
            .build()
            .expect("HTTP client");
        Api { endpoint: endpoint.trim().trim_end_matches('/').to_string(), key: key.trim().to_string(), timeout_minutes, client, error: endpoint_error(endpoint) }
    }

    fn url(&self, path: &str) -> String {
        let base = if self.endpoint.is_empty() { DEFAULT_ENDPOINT } else { &self.endpoint };
        format!("{base}/{path}")
    }

    /// The Blablador Token Generator's name for this key (`GET /api/v1/user`, `user.name`), as the other apps greet
    /// with; only on Blablador, and None when it can't say.
    pub async fn user_name(&self) -> Option<String> {
        if !self.is_blablador() || self.key.is_empty() || self.error.is_some() {
            return None;
        }
        // The fixed token generator: the environment override is for the hand-off, before there is a key, and
        // must not redirect a request that carries one.
        let url = format!("{}/api/v1/user", blablador_models::TOKEN_GENERATOR);
        let response = self.client.get(url).bearer_auth(&self.key).timeout(Duration::from_secs(15)).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        blablador_models::token_user_name(&response.text().await.ok()?)
    }

    pub fn is_blablador(&self) -> bool {
        self.endpoint.is_empty() || self.endpoint == DEFAULT_ENDPOINT
    }

    /// alias-fast on Blablador, the chat's own model on other endpoints.
    pub fn helper_model(&self, chat_model: &str) -> String {
        let endpoint = if self.is_blablador() { DEFAULT_ENDPOINT } else { &self.endpoint };
        blablador_models::helper_model(endpoint, chat_model).to_string()
    }

    fn post(&self, path: &str, body: &Value, timeout: Duration) -> Result<reqwest::RequestBuilder> {
        if let Some(error) = &self.error {
            return Err(anyhow!("{error}"));
        }
        if self.key.is_empty() {
            return Err(anyhow!("No API key set. Add your Blablador API key in Settings."));
        }
        Ok(self.client.post(self.url(path)).bearer_auth(&self.key).json(body).timeout(timeout))
    }

    async fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body: String = response.text().await.unwrap_or_default().chars().take(500).collect();
        Err(HttpError { status: status.as_u16(), body }.into())
    }

    /// The request timeout the settings ask for; 0 minutes waits a week.
    pub fn reply_timeout(&self) -> Duration {
        if self.timeout_minutes == 0 { Duration::from_secs(7 * 24 * 3600) } else { Duration::from_secs(self.timeout_minutes * 60) }
    }

    /// A streamed POST, answered as it is: the agent engine reads the status and the stream itself.
    pub async fn send_streaming(&self, path: &str, body: &Value) -> Result<reqwest::Response> {
        Ok(self.post(path, body, self.reply_timeout())?.header("Accept", "text/event-stream").send().await?)
    }

    /// A GET under the endpoint, as JSON (the whole model list, for the agent engine).
    pub async fn get_json(&self, path: &str) -> Result<Value> {
        if let Some(error) = &self.error {
            return Err(anyhow!("{error}"));
        }
        if self.key.is_empty() {
            return Err(anyhow!("No API key set. Add your Blablador API key in Settings."));
        }
        let response = self.client.get(self.url(path)).bearer_auth(&self.key).timeout(Duration::from_secs(30)).send().await?;
        Ok(Self::checked(response).await?.json().await?)
    }

    /// Chat model ids, sorted. `/models` lists embedders, image and video models and the molecular job APIs
    /// (see proteins.rs) next to the chat models; the shared table is what tells them apart.
    pub async fn models(&self) -> Result<Vec<String>> {
        if let Some(error) = &self.error {
            return Err(anyhow!("{error}"));
        }
        if self.key.is_empty() {
            return Err(anyhow!("No API key set. Add your Blablador API key in Settings."));
        }
        let response = self.client.get(self.url("models")).bearer_auth(&self.key).timeout(Duration::from_secs(30)).send().await?;
        let value: Value = Self::checked(response).await?.json().await?;
        let mut ids: Vec<String> = value["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["id"].as_str().map(String::from))
            .filter(|id| blablador_models::is_chat_capable(id))
            .collect();
        ids.sort_by_key(|id| id.to_lowercase());
        Ok(ids)
    }

    pub async fn embeddings(&self, texts: &[String], model: &str) -> Result<Vec<Vec<f32>>> {
        let request = self.post("embeddings", &json!({ "model": model, "input": texts }), Duration::from_secs(45))?;
        let value: Value = Self::checked(request.send().await?).await?.json().await?;
        let mut items: Vec<(u64, Vec<f32>)> = value["data"]
            .as_array()
            .ok_or_else(|| anyhow!("No embeddings in the answer."))?
            .iter()
            .map(|item| {
                let vector = item["embedding"].as_array().into_iter().flatten().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
                (item["index"].as_u64().unwrap_or(0), vector)
            })
            .collect();
        items.sort_by_key(|(index, _)| *index);
        Ok(items.into_iter().map(|(_, vector)| vector).collect())
    }

    /// Document indices, most relevant first.
    pub async fn rerank(&self, query: &str, documents: &[String]) -> Result<Vec<usize>> {
        let body = json!({ "model": RERANK_MODEL, "query": query, "documents": documents });
        let value: Value = Self::checked(self.post("rerank", &body, Duration::from_secs(60))?.send().await?).await?.json().await?;
        let mut results: Vec<(usize, f64)> = value["results"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (r["index"].as_u64().unwrap_or(0) as usize, r["relevance_score"].as_f64().unwrap_or(0.0)))
            .collect();
        results.sort_by(|a, b| b.1.total_cmp(&a.1));
        Ok(results.into_iter().map(|(index, _)| index).collect())
    }

    /// A POST that is never cached, whose answer comes back whole: the molecular job API (see proteins.rs)
    /// reads its own errors out of the body, so nothing may be swallowed on the way.
    pub async fn post_text(&self, path: &str, body: &Value, timeout: Duration) -> Result<(u16, String)> {
        let response = self.post(path, body, timeout)?.header("Cache-Control", "no-store").send().await?;
        let status = response.status().as_u16();
        Ok((status, response.text().await.unwrap_or_default()))
    }

    /// A plain JSON POST, e.g. for the Room Mapper's chat/completions commands.
    pub async fn post_json(&self, path: &str, body: &Value, timeout: Duration) -> Result<Value> {
        Ok(Self::checked(self.post(path, body, timeout)?.send().await?).await?.json().await?)
    }

    /// A JSON POST whose answer is a file (Drama 3's sound), returned whole.
    pub async fn post_for_bytes(&self, path: &str, body: &Value, timeout: Duration) -> Result<Vec<u8>> {
        Ok(Self::checked(self.post(path, body, timeout)?.send().await?).await?.bytes().await?.to_vec())
    }

    /// A multipart/form-data POST (images/edits, videos/sync, audio/transcriptions); the answer comes back whole.
    pub async fn post_form(&self, path: &str, form: crate::media::Form, timeout: Duration) -> Result<Vec<u8>> {
        if let Some(error) = &self.error {
            return Err(anyhow!("{error}"));
        }
        if self.key.is_empty() {
            return Err(anyhow!("No API key set. Add your Blablador API key in Settings."));
        }
        let (content_type, body) = form.finish();
        let request = self.client.post(self.url(path)).bearer_auth(&self.key).header("Content-Type", content_type).body(body).timeout(timeout);
        Ok(Self::checked(request.send().await?).await?.bytes().await?.to_vec())
    }

    /// What a vision model sees in a picture (a data URL), as text.
    pub async fn look_at(&self, model: &str, prompt: &str, picture: &str) -> Result<String> {
        let body = json!({
            "model": model,
            "messages": [{ "role": "user", "content": [
                { "type": "text", "text": prompt },
                { "type": "image_url", "image_url": { "url": picture } },
            ]}],
            "max_tokens": 4096,
            "temperature": 0,
        });
        let answer = self.post_json("chat/completions", &body, Duration::from_secs(300)).await?;
        let text = answer["choices"][0]["message"]["content"].as_str().unwrap_or_default().trim().to_string();
        if text.is_empty() {
            return Err(anyhow::anyhow!("{model} said nothing about the picture"));
        }
        Ok(text)
    }

    /// One reply without tools, as text.
    pub async fn complete(&self, model: &str, system: &str, user: &str) -> Result<String> {
        let messages = [json!({ "role": "system", "content": system }), json!({ "role": "user", "content": user })];
        let mut text = String::new();
        self.stream_chat(model, &messages, &[], &[Map::new()], |event| {
            if let StreamEvent::Content(delta) = event {
                text.push_str(&delta)
            }
        })
        .await?;
        Ok(text)
    }

    /// Streams a chat completion. `candidates` are extra request fields to try in order (see effort.rs); the next
    /// is tried when the server answers 400 or 422. Returns the index of the one that was accepted.
    pub async fn stream_chat(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        candidates: &[Map<String, Value>],
        mut on_event: impl FnMut(StreamEvent),
    ) -> Result<usize> {
        let mut body = json!({ "model": model, "messages": messages, "stream": true });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        let timeout = if self.timeout_minutes == 0 { Duration::from_secs(7 * 24 * 3600) } else { Duration::from_secs(self.timeout_minutes * 60) };
        let fallback = [Map::new()];
        let candidates = if candidates.is_empty() { &fallback[..] } else { candidates };

        // Ask for token counts at the end of the stream; a server that rejects the option gets every candidate
        // again without it, and isn't asked again while the app runs.
        let ask_usage = !usage_rejected().lock().unwrap().contains(&self.endpoint);
        let mut attempts: Vec<(usize, bool)> = Vec::new();
        if ask_usage {
            attempts.extend((0..candidates.len()).map(|i| (i, true)));
        }
        attempts.extend((0..candidates.len()).map(|i| (i, false)));
        let mut accepted = None;
        for (attempt, &(index, with_usage)) in attempts.iter().enumerate() {
            let mut request_body = body.clone();
            for (key, value) in &candidates[index] {
                request_body[key] = value.clone();
            }
            if with_usage {
                request_body["stream_options"] = json!({ "include_usage": true });
            }
            let response = self.post("chat/completions", &request_body, timeout)?.header("Accept", "text/event-stream").send().await?;
            let status = response.status().as_u16();
            if (status == 400 || status == 422) && attempt + 1 < attempts.len() {
                continue;
            }
            let response = Self::checked(response).await?;
            if ask_usage && !with_usage {
                usage_rejected().lock().unwrap().insert(self.endpoint.clone());
            }
            accepted = Some((index, response));
            break;
        }
        let (index, response) = accepted.ok_or_else(|| anyhow!("The server refused the request."))?;

        let mut calls: Vec<(u64, ToolCall)> = Vec::new();
        let mut last_usage: Option<(u64, u64)> = None;
        let mut finish: Option<String> = None;
        let mut buffer = Vec::<u8>::new();
        let mut stream = response.bytes_stream();
        'reading: while let Some(piece) = stream.next().await {
            buffer.extend_from_slice(&piece?);
            while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(payload) = line.trim().strip_prefix("data:") else { continue };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    break 'reading;
                }
                let Ok(chunk) = serde_json::from_str::<Value>(payload) else { continue };
                // Some servers repeat running totals in many chunks: only the last one counts.
                if let Some(usage) = chunk.get("usage").filter(|u| u.is_object()) {
                    last_usage = Some((usage["prompt_tokens"].as_u64().unwrap_or(0), usage["completion_tokens"].as_u64().unwrap_or(0)));
                }
                if let Some(reason) = chunk["choices"][0]["finish_reason"].as_str() {
                    finish = Some(reason.to_string());
                }
                let delta = &chunk["choices"][0]["delta"];
                if let Some(thinking) = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str()) {
                    if !thinking.is_empty() {
                        on_event(StreamEvent::Reasoning(thinking.into()));
                    }
                }
                if let Some(content) = delta["content"].as_str() {
                    if !content.is_empty() {
                        on_event(StreamEvent::Content(content.into()));
                    }
                }
                for call in delta["tool_calls"].as_array().into_iter().flatten() {
                    let position = call["index"].as_u64().unwrap_or(0);
                    let current = match calls.iter_mut().find(|(p, _)| *p == position) {
                        Some((_, current)) => current,
                        None => {
                            calls.push((position, ToolCall::default()));
                            &mut calls.last_mut().unwrap().1
                        }
                    };
                    if let Some(id) = call["id"].as_str() {
                        current.id = id.into();
                    }
                    if let Some(name) = call["function"]["name"].as_str() {
                        current.name.push_str(name);
                    }
                    if let Some(arguments) = call["function"]["arguments"].as_str() {
                        current.arguments.push_str(arguments);
                    }
                }
            }
        }
        if !calls.is_empty() {
            calls.sort_by_key(|(position, _)| *position);
            on_event(StreamEvent::ToolCalls(calls.into_iter().map(|(_, call)| call).collect()));
        }
        if let Some((prompt, completion)) = last_usage {
            on_event(StreamEvent::Usage { prompt, completion });
        }
        if let Some(reason) = finish {
            on_event(StreamEvent::Finish(reason));
        }
        Ok(index)
    }
}

/// Endpoints that refused `stream_options.include_usage` (token counts).
fn usage_rejected() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static REJECTED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    REJECTED.get_or_init(Default::default)
}

/// Who is asking, for the service's usage counts: app, version and platform, never the person.
/// "Blablador-Desktop/4.0.0 (macOS 26.2; aarch64)", "(Windows 10.0.26100; x86_64)", "(Linux raspbian 12; aarch64)".
pub fn user_agent() -> String {
    format!("Blablador-Desktop/{} ({})", env!("CARGO_PKG_VERSION"), blablador_models::platform::describe())
}
