//! `/proof`: theorems proved in Lean 4 by bla's `proof` plugin, answered in a chat of the app, as the Mac app's
//! LeanProof does. The first `/proof` starts a bla session (`bla --json … "/proof …"`); every later message in that
//! chat goes to the same session (`bla -r SESSION`), so confirming the statement, "continue" or `/proof paper` are
//! just replies. Lean and Mathlib are installed only when the user types `/proof setup`, as in the terminal.

use crate::api::Api;
use eframe::egui;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Shared {
    running: bool,
    pid: Option<u32>,
    /// The bla session answering, once bla has said it.
    session: Option<String>,
    text: String,
    /// Tool calls, notices and thinking: the reply's thinking section.
    steps: Vec<String>,
    error: Option<String>,
    version: u64,
}

#[derive(Default)]
pub struct Proof {
    shared: Arc<Mutex<Shared>>,
}

/// One line of `bla --json`, applied to the state.
fn apply(s: &mut Shared, line: &str) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let text = v["text"].as_str().unwrap_or_default().to_string();
    match v["type"].as_str().unwrap_or_default() {
        "session" => s.session = v["id"].as_str().filter(|id| !id.is_empty()).map(String::from),
        "text" => s.text.push_str(&text),
        "thinking" => s.steps.push(text),
        "reply_end" => {
            if !s.text.is_empty() && !s.text.ends_with("\n\n") {
                s.text.push_str("\n\n");
            }
        }
        "tool_start" => s.steps.push(format!("▸ **{}** {}", v["name"].as_str().unwrap_or_default(), v["summary"].as_str().unwrap_or_default())),
        "tool_end" => {
            let content = v["content"].as_str().unwrap_or_default();
            let first: Vec<&str> = content.lines().take(6).collect();
            let mark = if v["is_error"].as_bool().unwrap_or(false) { "✗" } else { "✓" };
            s.steps.push(format!("{mark} {}", first.join("\n")));
        }
        "notice" => s.steps.push(text),
        "error" => s.error = Some(text),
        _ => return,
    }
    s.version += 1;
}

/// The reply: what bla said, the step it is on while nothing is said yet, and a failure if there was one.
fn render(s: &Shared) -> String {
    let mut out = s.text.trim().to_string();
    if out.is_empty() && s.running {
        out = match s.steps.last() {
            Some(step) => format!("_{}…_", step.lines().next().unwrap_or_default().chars().take(200).collect::<String>()),
            None => "_Starting…_".into(),
        };
    }
    if let Some(e) = &s.error {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("**Error:** {e}"));
    }
    out
}

/// A chat title from what was asked.
pub fn title(request: &str) -> String {
    let rest = request.strip_prefix("/proof").unwrap_or(request).trim();
    if rest.is_empty() { "Proof".into() } else { format!("Proof: {}", rest.chars().take(50).collect::<String>()) }
}

/// Where bla works: its own folder, so a chat's files never land in the user's.
pub(crate) fn work_dir() -> PathBuf {
    crate::audit::bla_home().join("proof").join("work")
}

/// The PATH bla gets: elan's folder (Lean) and the usual install places first, since an app started from a menu
/// often has a bare one.
fn path_with_tools() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        dirs.push(PathBuf::from(&home).join(".elan").join("bin"));
        dirs.push(PathBuf::from(&home).join(".local").join("bin"));
    }
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/Library/TeX/texbin"].map(PathBuf::from));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

impl Proof {
    pub fn running(&self) -> bool {
        self.shared.lock().unwrap().running
    }

    /// The reply, its thinking section, its version, whether it ended, and the bla session.
    pub fn answer(&self) -> (String, String, u64, bool, Option<String>) {
        let s = self.shared.lock().unwrap();
        (render(&s), s.steps.join("\n\n"), s.version, !s.running, s.session.clone())
    }

    /// Runs one message through bla: `/proof …` or a reply in a proof chat, in `session` when the chat has one.
    pub fn start(&mut self, ctx: &egui::Context, api: &Api, request: &str, session: Option<String>, author: &str) {
        *self.shared.lock().unwrap() = Shared { running: true, session: session.clone(), version: 1, ..Default::default() };
        let fail = |shared: &Arc<Mutex<Shared>>, text: String| {
            let mut s = shared.lock().unwrap();
            s.running = false;
            s.error = Some(text);
            s.version += 1;
        };
        let Some(bla) = crate::audit::find_bla() else {
            fail(&self.shared, format!("proofs are made by bla, the command line, and it isn't installed here. Download it from {}.", crate::audit::RELEASES));
            return;
        };
        let dir = work_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut cmd = Command::new(bla);
        cmd.args(["--json", "--quiet", "--mode", "accept-edits"]);
        // The default model (DeepSeek at HZDR) on Blablador: fast for drafting, whatever bla's own settings say.
        if api.is_blablador() {
            cmd.args(["-m", blablador_models::DEFAULT_MODEL]);
        }
        if let Some(session) = &session {
            cmd.args(["-r", session]);
        }
        cmd.arg(request).current_dir(&dir).env("PATH", path_with_tools()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if !api.key.is_empty() {
            cmd.env("BLABLADOR_API_KEY", &api.key);
        }
        if !api.endpoint.is_empty() {
            cmd.env("BLABLADOR_ENDPOINT", &api.endpoint);
        }
        // The person the app greets is the author of a proof's paper.
        if !author.is_empty() {
            cmd.env("BLA_AUTHOR_NAME", author);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return fail(&self.shared, format!("could not start bla: {e}")),
        };
        self.shared.lock().unwrap().pid = Some(child.id());
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        std::thread::spawn(move || {
            let tail = std::thread::spawn(move || {
                let mut last = Vec::new();
                if let Some(err) = stderr {
                    for line in BufReader::new(err).lines().map_while(Result::ok) {
                        last.push(line);
                        if last.len() > 5 {
                            last.remove(0);
                        }
                    }
                }
                last.join("\n")
            });
            if let Some(out) = stdout {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    apply(&mut shared.lock().unwrap(), &line);
                    ctx.request_repaint();
                }
            }
            let status = child.wait();
            let tail = tail.join().unwrap_or_default();
            let mut s = shared.lock().unwrap();
            s.running = false;
            s.pid = None;
            if s.error.is_none() && s.text.trim().is_empty() && !status.as_ref().is_ok_and(|st| st.success()) {
                s.error = Some(format!("bla stopped ({}).\n{tail}", status.map(|s| s.to_string()).unwrap_or_default()));
            }
            s.version += 1;
            ctx.request_repaint();
        });
    }

    /// Stops bla as Ctrl-C would: it ends the answer it is writing.
    pub fn stop(&self) {
        let Some(pid) = self.shared.lock().unwrap().pid else { return };
        #[cfg(unix)]
        let _ = Command::new("kill").args(["-INT", &pid.to_string()]).status();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000).status();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_follows_bla() {
        let mut s = Shared { running: true, ..Default::default() };
        assert_eq!(render(&s), "_Starting…_");
        apply(&mut s, r#"{"type":"session","id":"20261211-1"}"#);
        assert_eq!(s.session.as_deref(), Some("20261211-1"));
        apply(&mut s, r#"{"type":"tool_start","name":"lean_check","summary":"4 lines"}"#);
        assert_eq!(render(&s), "_▸ **lean_check** 4 lines…_", "the step it is on while nothing is said");
        apply(&mut s, r#"{"type":"tool_end","name":"lean_check","content":"ok, 0 sorries","is_error":false}"#);
        apply(&mut s, r#"{"type":"notice","text":"$ lake exe cache get"}"#);
        apply(&mut s, r#"{"type":"text","text":"Proved and "}"#);
        apply(&mut s, r#"{"type":"text","text":"**ACCEPTED**."}"#);
        apply(&mut s, r#"{"type":"reply_end"}"#);
        assert_eq!(render(&s), "Proved and **ACCEPTED**.");
        let trace = s.steps.join("\n\n");
        assert!(trace.contains("▸ **lean_check** 4 lines") && trace.contains("✓ ok, 0 sorries") && trace.contains("lake exe cache get"), "{trace}");
        let version = s.version;
        apply(&mut s, "not json");
        assert_eq!(s.version, version);
        apply(&mut s, r#"{"type":"error","text":"no key"}"#);
        assert!(render(&s).ends_with("**Error:** no key"));
    }

    #[test]
    fn titles() {
        assert_eq!(title("/proof"), "Proof");
        assert_eq!(title("/proof √2 is irrational"), "Proof: √2 is irrational");
    }
}
