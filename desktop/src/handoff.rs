//! The key hand-off in the desktop app: "Get a Blablador API key" asks the token generator for a key, opens the
//! approval page and polls until the user approves; the key is then saved as if it had been pasted. The requests
//! and answers are `blablador_models::handoff`; only the HTTP (reqwest) is here.

use blablador_models::handoff::{self, Poll, Started};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// This app's key name: "Blablador desktop (<OS>, <hostname>)".
pub fn key_name() -> String {
    handoff::desktop_key_name(std::env::consts::OS, blablador_models::handoff::hostname().as_deref())
}

async fn post(client: &reqwest::Client, url: &str, body: String) -> Result<(u16, String), String> {
    let response = client
        .post(url)
        .header("Content-Type", "application/json")
        .timeout(Duration::from_secs(15))
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    Ok((status, response.text().await.unwrap_or_default()))
}

/// Starts a request; `None` for an older token generator (404/405) or no network — then the prefilled form.
pub async fn start(base: &str, name: &str) -> Option<Started> {
    let client = reqwest::Client::new();
    let body = handoff::start_body(name, &blablador_models::today(), 365, None);
    let (status, text) = post(&client, &format!("{base}/api/v1/key-requests"), body).await.ok()?;
    handoff::parse_started(status, &text)
}

/// Polls every `interval` × `unit` (longer after a 429) until approved, denied or expired, or until `stop`.
pub async fn wait(base: &str, started: &Started, stop: &AtomicBool, unit: Duration) -> Option<Poll> {
    let client = reqwest::Client::new();
    let mut interval = started.interval;
    let deadline = std::time::Instant::now() + Duration::from_secs(started.expires_in + 30);
    loop {
        tokio::time::sleep(unit * interval as u32).await;
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let answer = if std::time::Instant::now() > deadline {
            Poll::Expired
        } else {
            match post(&client, &format!("{base}/api/v1/key-requests/poll"), handoff::poll_body(&started.request_id)).await {
                Ok((status, text)) => handoff::parse_poll(status, &text),
                Err(e) => Poll::Failed(e),
            }
        };
        interval = handoff::next_interval(interval, &answer);
        if handoff::is_final(&answer) {
            return Some(answer);
        }
    }
}

/// What the Settings window shows while a request runs.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Starting,
    Waiting { code: String, url: String },
    /// Denied or expired: the message, and a Try again button.
    Ended(String),
}

/// One running request, as the app holds it.
pub struct KeyRequest {
    pub state: State,
    pub stop: Arc<AtomicBool>,
}

/// What the background task tells the app.
pub enum Event {
    /// `None`: fall back to the prefilled form.
    Started(Option<Started>),
    Settled(Poll),
}

/// After a key arrives: Settings stays open only when the user opened it; the window that opened by itself because
/// there was no key closes, so the whole setup is over.
pub fn settings_after_key(show_settings: bool, opened_for_missing_key: bool) -> bool {
    show_settings && !opened_for_missing_key
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    fn fake(answers: Vec<(u16, &'static str)>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let Ok((stream, _)) = listener.accept() else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut buf = vec![0; length];
                reader.read_exact(&mut buf).unwrap();
                let mut stream = stream;
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        base
    }

    #[tokio::test]
    async fn approved_after_pending_and_429() {
        let base = fake(vec![
            (201, r#"{"request_id":"id","user_code":"WDJBMJHT","approve_url":"https://t/k","expires_in":600,"interval":1}"#),
            (200, r#"{"status":"pending"}"#),
            (429, ""),
            (200, r#"{"status":"approved","token":"blablador-k","name":"n","expires_at":"x"}"#),
        ]);
        let started = start(&base, "Blablador desktop (Linux, pi)").await.unwrap();
        assert_eq!(started.user_code, "WDJB-MJHT");
        let answer = wait(&base, &started, &AtomicBool::new(false), Duration::from_millis(5)).await;
        assert!(matches!(answer, Some(Poll::Approved { ref token, .. }) if token == "blablador-k"));
    }

    #[tokio::test]
    async fn expired_older_server_and_cancel() {
        let base = fake(vec![
            (201, r#"{"request_id":"id","user_code":"AAAA-BBBB","approve_url":"https://t/k","interval":1}"#),
            (200, r#"{"status":"expired"}"#),
        ]);
        let started = start(&base, "x").await.unwrap();
        assert_eq!(wait(&base, &started, &AtomicBool::new(false), Duration::from_millis(5)).await, Some(Poll::Expired));
        assert_eq!(wait(&base, &started, &AtomicBool::new(true), Duration::from_millis(5)).await, None);
        assert!(start(&fake(vec![(405, "")]), "x").await.is_none());
        assert!(start("http://127.0.0.1:9", "x").await.is_none());
    }

    #[test]
    fn the_setup_closes_when_the_key_arrives() {
        assert!(!settings_after_key(true, true), "opened because there was no key: closes");
        assert!(settings_after_key(true, false), "opened by the user: stays");
        assert!(!settings_after_key(false, false));
        assert!(key_name().starts_with("Blablador desktop ("));
    }
}
