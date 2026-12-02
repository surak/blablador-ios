//! The key hand-off in `bla login`: ask the Blablador Token Generator for a key, let the user approve it in a
//! browser (here or on another machine, over SSH), and collect it by polling while the prompt still takes a pasted
//! key or a number. The requests and answers are `blablador_models::handoff`; only the HTTP is here.

use blablador_models::handoff::{self, Poll, Started};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

/// The token generator, or `BLA_TOKEN_GENERATOR` (the tests' fake one).
pub fn base() -> String {
    std::env::var("BLA_TOKEN_GENERATOR").ok().filter(|b| !b.is_empty()).unwrap_or_else(blablador_models::token_generator)
}

fn post(url: &str, body: &str) -> Result<(u16, String), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into();
    // Every status comes back with its body: the caller tells a refusal from a slow-down by both.
    match agent.post(url).header("Content-Type", "application/json").send(body) {
        Ok(r) => Ok((r.status().as_u16(), crate::http::text(r).unwrap_or_default())),
        Err(e) => Err(e.to_string()),
    }
}

/// Starts a request; `None` when the token generator is too old for it or unreachable (then the prefilled form).
pub fn start(base: &str, name: &str) -> Option<Started> {
    let body = handoff::start_body(name, &blablador_models::today(), 365, None);
    let (status, text) = post(&format!("{base}/api/v1/key-requests"), &body).ok()?;
    handoff::parse_started(status, &text)
}

/// One poll.
pub fn poll_once(base: &str, request_id: &str) -> Poll {
    match post(&format!("{base}/api/v1/key-requests/poll"), &handoff::poll_body(request_id)) {
        Ok((status, text)) => handoff::parse_poll(status, &text),
        Err(e) => Poll::Failed(e),
    }
}

/// Polls until the request is settled, the time runs out or `stop` is set; the final answer goes to `tx`.
pub fn wait(base: &str, started: &Started, stop: &AtomicBool, step: Duration, tx: &Sender<Poll>) {
    let mut interval = started.interval;
    // A little past the server's own expiry, so the server says "expired" rather than us guessing.
    let deadline = std::time::Instant::now() + Duration::from_secs(started.expires_in + 30);
    loop {
        // Sleep in small steps so Cancel (a typed key) stops at once.
        let until = std::time::Instant::now() + step * interval as u32;
        while std::time::Instant::now() < until {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(step.min(Duration::from_millis(100)));
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let answer = if std::time::Instant::now() > deadline { Poll::Expired } else { poll_once(base, &started.request_id) };
        interval = handoff::next_interval(interval, &answer);
        if handoff::is_final(&answer) {
            let _ = tx.send(answer);
            return;
        }
    }
}

/// Starts polling on a thread of its own.
pub fn spawn(base: String, started: Started, stop: Arc<AtomicBool>, tx: Sender<Poll>) {
    std::thread::spawn(move || wait(&base, &started, &stop, Duration::from_secs(1), &tx));
}

/// What ended the prompt.
pub enum Input {
    Typed(String),
    Handed(Poll),
}

/// Reads a hidden line from the terminal while watching `rx`: whichever comes first wins. Raw mode, so no reader
/// thread is left blocked on stdin to steal the chat's first line afterwards. Ctrl-C gives an empty line.
pub fn read_key_or_answer(rx: &std::sync::mpsc::Receiver<Poll>) -> Input {
    use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    use ratatui::crossterm::terminal;
    let mut typed = String::new();
    let mut watching = true;
    if terminal::enable_raw_mode().is_err() {
        return Input::Typed(rpassword::read_password().unwrap_or_default());
    }
    let result = loop {
        if watching {
            if let Ok(answer) = rx.try_recv() {
                if let Poll::Approved { .. } = answer {
                    break Input::Handed(answer);
                }
                // Denied or expired: say so in the prompt and keep taking a pasted key.
                let _ = terminal::disable_raw_mode();
                eprintln!("{}", handoff::final_message(&answer).unwrap_or("The request ended."));
                eprintln!("Run `bla login` again to try again, or paste a key, then Enter.");
                let _ = terminal::enable_raw_mode();
                watching = false;
            }
        }
        match event::poll(Duration::from_millis(150)) {
            Ok(true) => match event::read() {
                Ok(Event::Key(k)) if k.kind != KeyEventKind::Release => match k.code {
                    KeyCode::Enter => break Input::Typed(typed),
                    KeyCode::Char('c') | KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        break Input::Typed(String::new())
                    }
                    KeyCode::Char(c) => typed.push(c),
                    KeyCode::Backspace => {
                        typed.pop();
                    }
                    _ => {}
                },
                Ok(Event::Paste(text)) => typed.push_str(&text),
                Ok(_) => {}
                Err(_) => break Input::Typed(typed),
            },
            Ok(false) => {}
            Err(_) => break Input::Typed(typed),
        }
    };
    let _ = terminal::disable_raw_mode();
    eprintln!();
    result
}
