//! One chat history for bla and the Mac app. Every conversation had in bla's chat is handed to the app
//! (`Blablador --chats put`, since only the app can open its key in the Keychain) and shows up in its history;
//! `bla sessions` lists the app's chats as `app:<id>` and `bla -r app:<id>` carries one on in the terminal.
//! Only the interactive chat shares: the sessions bla runs by itself (audits, agents, swarms, `--json` jobs) never
//! reach the history. Nothing happens where there is no Mac app.

use crate::llm::Message;
use crate::session::Session;
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

/// The Mac app's binary, when there is one (macOS only).
fn app() -> Option<std::path::PathBuf> {
    // Tests never reach the user's installed app, only a stand-in named by BLABLADOR_APP.
    if cfg!(test) {
        return std::env::var_os("BLABLADOR_APP").map(std::path::PathBuf::from).filter(|p| p.is_file());
    }
    if cfg!(target_os = "macos") {
        crate::plugins::memory::mac_app()
    } else {
        None
    }
}

/// What the app keeps of a session: the questions and the answers, not the tool calls in between.
pub fn chat_json(session: &Session, model: &str) -> Option<Value> {
    let messages: Vec<Value> = session
        .messages
        .iter()
        .filter(|m| (m.role == "user" || m.role == "assistant") && !m.content.trim().is_empty())
        .map(|m| json!({"role": m.role, "content": m.content}))
        .collect();
    if !messages.iter().any(|m| m["role"] == "assistant") {
        return None;
    }
    // Its name, as bla shows it: given, made by the title model, or the first line.
    let title: String = if session.messages.iter().any(|m| m.role == "user") { session.title().chars().take(60).collect() } else { "bla".into() };
    let mut chat = json!({"cliSession": session.id, "title": title, "model": model, "cwd": session.cwd, "messages": messages});
    if let Some(id) = &session.app_chat {
        chat["id"] = json!(id);
    }
    Some(chat)
}

/// Hands the conversation to the app, in the background so the chat never waits for it.
pub fn share(session: &Session, model: &str) {
    let (Some(app), Some(chat)) = (app(), chat_json(session, model)) else { return };
    std::thread::spawn(move || {
        let child = Command::new(app)
            .arg("--chats")
            .arg("put")
            .env_remove("BLABLADOR_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(chat.to_string().as_bytes());
            }
            let _ = child.wait();
        }
    });
}

fn run(args: &[&str]) -> Option<Value> {
    let out = Command::new(app()?).arg("--chats").args(args).env_remove("BLABLADOR_API_KEY").output().ok()?;
    out.status.success().then(|| serde_json::from_slice(&out.stdout).ok()).flatten()
}

/// The app's chats that didn't start in bla (those are bla sessions already): (`app:<id>`, title, seconds since 1970).
pub fn list() -> Vec<(String, String, f64)> {
    let Some(Value::Array(chats)) = run(&["list"]) else { return Vec::new() };
    chats
        .iter()
        .filter(|c| c["cli"].as_str().unwrap_or_default().is_empty())
        .map(|c| {
            (format!("app:{}", c["id"].as_str().unwrap_or_default()), c["title"].as_str().unwrap_or_default().to_string(), c["updated"].as_f64().unwrap_or(0.0))
        })
        .collect()
}

/// What `Blablador --chats list full` knows: the chats that didn't start in bla, with their text for search and
/// preview, and the names chosen in the app for chats that are bla sessions (by session id).
#[derive(Default)]
pub struct Chats {
    pub unlinked: Vec<(String, String, f64, String)>,
    pub names: std::collections::HashMap<String, String>,
}

pub fn list_full_with_names() -> Chats {
    let Some(Value::Array(chats)) = run(&["list", "full"]) else { return Chats::default() };
    let mut out = Chats::default();
    for c in &chats {
        let cli = c["cli"].as_str().unwrap_or_default();
        let title = c["title"].as_str().unwrap_or_default().to_string();
        if cli.is_empty() {
            out.unlinked.push((
                format!("app:{}", c["id"].as_str().unwrap_or_default()),
                title,
                c["updated"].as_f64().unwrap_or(0.0),
                c["text"].as_str().unwrap_or_default().to_owned(),
            ));
        } else if c["named"].as_bool() == Some(true) && !title.trim().is_empty() {
            out.names.insert(cli.to_string(), title);
        }
    }
    out
}

/// Tells the app the user named this session, so the chat it keeps has the same name. Quiet when the app isn't
/// there or hasn't got the session yet: the name is kept here either way.
pub fn rename(session_id: &str, name: &str) {
    let Some(app) = app() else { return };
    let (id, name) = (session_id.to_string(), name.to_string());
    std::thread::spawn(move || {
        let _ = Command::new(app).args(["--chats", "rename", &id, &name]).env_remove("BLABLADOR_API_KEY").output();
    });
}

/// An app chat as a new bla session in `cwd`, linked to it so what follows goes back into the same chat.
pub fn open(id: &str, cwd: &std::path::Path, model: &str) -> Result<Session, String> {
    let uuid = id.trim_start_matches("app:");
    let chat = run(&["get", uuid]).ok_or_else(|| format!("No chat {id} in the Blablador app."))?;
    let mut session = Session::new(cwd, chat["model"].as_str().filter(|m| !m.is_empty()).unwrap_or(model));
    session.app_title = chat["title"].as_str().filter(|t| !t.trim().is_empty()).map(String::from);
    session.app_chat = chat["id"].as_str().map(String::from);
    for m in chat["messages"].as_array().into_iter().flatten() {
        let content = m["content"].as_str().unwrap_or_default();
        match m["role"].as_str() {
            Some("user") => session.push(Message::user(content)),
            Some("assistant") => session.push(Message::assistant_text(content)),
            _ => {}
        }
    }
    Ok(session)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for `Blablador --chats …`: lists one app-only chat and one named chat that is a bla session,
    /// and records what `rename` was asked.
    #[test]
    fn names_chosen_in_the_app_are_read_and_names_chosen_here_are_sent() {
        let dir = crate::util::test_home().join(crate::util::random_hex(8));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls");
        let script = dir.join("app");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nif [ \"$2\" = rename ]; then echo \"$3|$4\" >> '{}'; exit 0; fi\n\
                 echo '[{{\"id\":\"A1\",\"title\":\"Only in app\",\"updated\":5,\"cli\":\"\",\"named\":false,\"text\":\"hello\"}},\
                 {{\"id\":\"A2\",\"title\":\"Renamed in app\",\"updated\":6,\"cli\":\"sess-1\",\"named\":true,\"text\":\"x\"}},\
                 {{\"id\":\"A3\",\"title\":\"Automatic\",\"updated\":7,\"cli\":\"sess-2\",\"named\":false,\"text\":\"y\"}}]'\n",
                log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let saved = std::env::var_os("BLABLADOR_APP");
        std::env::set_var("BLABLADOR_APP", &script);
        let chats = list_full_with_names();
        rename("sess-9", "My name");
        for _ in 0..50 {
            if std::fs::read_to_string(&log).is_ok_and(|t| t.lines().any(|l| l == "sess-9|My name")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        match saved {
            Some(v) => std::env::set_var("BLABLADOR_APP", v),
            None => std::env::remove_var("BLABLADOR_APP"),
        }
        assert_eq!(chats.unlinked.len(), 1);
        assert_eq!(chats.unlinked[0].1, "Only in app");
        assert_eq!(chats.names.len(), 1);
        assert_eq!(chats.names["sess-1"], "Renamed in app");
        // Other tests may rename while the stand-in is set, so look for this call among the lines.
        assert!(std::fs::read_to_string(&log).unwrap().lines().any(|l| l == "sess-9|My name"));
    }
}
