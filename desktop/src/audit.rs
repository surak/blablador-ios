//! The security audit in the chat: `/audit [folder]` (or the side panel's button) runs `bla audit <folder> --json`,
//! and what it does is the answer to that message, written as it goes and ending with the report.
//!
//! The audit itself lives in bla (several models hunt, two other families confirm each finding, a judge settles
//! splits), so the terminal and the app run exactly the same one. bla is found next to the app (the Windows
//! installer puts bla.exe there; the Mac app has it in Resources), then on the PATH. The app's key and endpoint go
//! to it in its environment. `/audit stop` stops it after the jobs in flight; `/audit resume` carries it on.

use crate::api::Api;
use eframe::egui;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub const RELEASES: &str = "https://github.com/surak/blablador-ios/releases/latest";

#[derive(Default)]
struct Shared {
    running: bool,
    pid: Option<u32>,
    id: Option<String>,
    events: Vec<String>,
    progress: String,
    /// The report's Markdown and where it was written, once it is done.
    report: Option<(String, String)>,
    stopped: bool,
    error: Option<String>,
    /// Goes up with every change, so the chat rewrites the answer only when there is something new.
    version: u64,
}

#[derive(Default)]
pub struct Audit {
    folder: Option<PathBuf>,
    shared: Arc<Mutex<Shared>>,
}

/// One line of `bla audit --json`, applied to the state.
fn apply(s: &mut Shared, line: &str) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let text = || v["text"].as_str().unwrap_or_default().to_string();
    match v["type"].as_str().unwrap_or_default() {
        "start" => {
            s.id = v["id"].as_str().map(String::from);
            let core: Vec<&str> = v["core"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).collect();
            s.events.push(format!("Models checking each other: {}", core.join(", ")));
        }
        "event" => s.events.push(text()),
        "progress" => s.progress = text(),
        "error" => s.error = Some(text()),
        "done" => s.report = Some((v["markdown"].as_str().unwrap_or_default().to_string(), v["report"].as_str().unwrap_or_default().to_string())),
        "stopped" => s.stopped = true,
        _ => return,
    }
    s.version += 1;
}

/// The answer in the chat: the steps so far while it runs, then the report.
fn render(s: &Shared) -> String {
    let steps: Vec<String> = s.events.iter().map(|e| {
        let e = e.trim();
        if e.starts_with("Audit ") { format!("**{e}**") } else { format!("- {e}") }
    }).collect();
    let mut out = String::new();
    if let Some((markdown, path)) = &s.report {
        out.push_str(markdown.trim());
        out.push_str(&format!("\n\n---\nReport file: `{path}`\n"));
        return out;
    }
    out.push_str(&steps.join("\n"));
    if s.running && !s.progress.is_empty() {
        out.push_str(&format!("\n\n_{}…_", s.progress));
    } else if s.running && steps.is_empty() {
        out.push_str("_Starting the audit…_");
    }
    if s.stopped {
        out.push_str(&format!(
            "\n\n**Stopped.** Type `/audit resume` to carry on where it stopped{}.",
            s.id.as_deref().map(|id| format!(" (or `bla audit --resume {id}` in a terminal)")).unwrap_or_default()
        ));
    }
    if let Some(e) = &s.error {
        out.push_str(&format!("\n\n**The audit failed:** {e}"));
    }
    out
}

/// Where bla keeps its audits: BLA_HOME, else ~/.bla.
fn bla_home() -> PathBuf {
    std::env::var_os("BLA_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default()).join(".bla")
    })
}

/// The newest audit that never got to its report, and its folder. Ids start with the date, so the newest sorts last.
fn last_unfinished(home: &Path) -> Option<(String, PathBuf)> {
    let mut ids: Vec<String> = std::fs::read_dir(home.join("audits")).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    ids.sort();
    ids.into_iter().rev().find_map(|id| {
        let text = std::fs::read_to_string(home.join("audits").join(&id).join("state.json")).ok()?;
        let state: Value = serde_json::from_str(&text).ok()?;
        (state["phase"].as_u64().unwrap_or(0) < 5).then(|| (id, PathBuf::from(state["target"].as_str().unwrap_or_default())))
    })
}

/// Where bla is: beside this program, inside the Mac app, then on the PATH and the usual install places.
fn find_bla() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "bla.exe" } else { "bla" };
    let mut places = Vec::new();
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            places.push(dir.join(exe));
            places.push(dir.join("../Resources").join(exe));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        places.push(PathBuf::from(&home).join(".local/bin").join(exe));
        places.push(PathBuf::from(&home).join(".cargo/bin").join(exe));
    }
    for p in ["/opt/homebrew/bin/bla", "/usr/local/bin/bla", "/Applications/Blablador.app/Contents/Resources/bla"] {
        places.push(PathBuf::from(p));
    }
    places.into_iter().find(|p| p.is_file())
}

impl Audit {
    pub fn running(&self) -> bool {
        self.shared.lock().unwrap().running
    }

    /// The answer as it stands, its version, and whether the audit has ended.
    pub fn answer(&self) -> (String, u64, bool) {
        let s = self.shared.lock().unwrap();
        (render(&s), s.version, !s.running)
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Whether there is a stopped audit to carry on: this one, or the newest unfinished one on disk (started before
    /// the app was last opened, or in a terminal).
    pub fn resumable(&mut self) -> bool {
        if self.running() {
            return false;
        }
        if let Some((id, folder)) = last_unfinished(&bla_home()) {
            self.shared.lock().unwrap().id = Some(id);
            self.folder = Some(folder);
            return true;
        }
        false
    }

    pub fn start(&mut self, ctx: &egui::Context, api: &Api, folder: PathBuf) {
        self.launch(ctx, api, folder, None);
    }

    pub fn resume(&mut self, ctx: &egui::Context, api: &Api) {
        let (id, folder) = (self.shared.lock().unwrap().id.clone(), self.folder.clone());
        if let (Some(id), Some(folder)) = (id, folder) {
            self.launch(ctx, api, folder, Some(id));
        }
    }

    fn launch(&mut self, ctx: &egui::Context, api: &Api, folder: PathBuf, resume: Option<String>) {
        // A resumed audit keeps the steps it had shown, so the answer reads on from where it stopped.
        let events = if resume.is_some() { std::mem::take(&mut self.shared.lock().unwrap().events) } else { Vec::new() };
        *self.shared.lock().unwrap() = Shared { running: true, events, version: 1, ..Default::default() };
        self.folder = Some(folder.clone());
        let fail = |shared: &Arc<Mutex<Shared>>, text: String| {
            let mut s = shared.lock().unwrap();
            s.running = false;
            s.error = Some(text);
            s.version += 1;
        };
        let Some(bla) = find_bla() else {
            fail(&self.shared, format!("the audit is run by bla, the command line, and it isn't installed here. Download it from {RELEASES}."));
            return;
        };
        let mut cmd = Command::new(bla);
        cmd.arg("audit");
        match &resume {
            Some(id) => cmd.args(["--resume", id]),
            None => cmd.arg(&folder),
        };
        cmd.arg("--json").current_dir(&folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if !api.key.is_empty() {
            cmd.env("BLABLADOR_API_KEY", &api.key);
        }
        if !api.endpoint.is_empty() {
            cmd.env("BLABLADOR_ENDPOINT", &api.endpoint);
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
            // Drained so a chatty stderr never blocks bla; its last lines explain a failure.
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
            let mut answered = false;
            if let Some(out) = stdout {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    answered |= line.trim_start().starts_with('{');
                    apply(&mut shared.lock().unwrap(), &line);
                    ctx.request_repaint();
                }
            }
            let status = child.wait();
            let tail = tail.join().unwrap_or_default();
            let mut s = shared.lock().unwrap();
            s.running = false;
            s.pid = None;
            if s.report.is_none() && !s.stopped && s.error.is_none() {
                s.error = Some(if !answered {
                    format!("this bla can't run audits; install a newer one from {RELEASES}.\n{tail}")
                } else {
                    format!("bla ended without a report ({}).\n{tail}", status.map(|s| s.to_string()).unwrap_or_default())
                });
            }
            s.version += 1;
            ctx.request_repaint();
        });
    }

    /// Stops after the jobs that are running (bla saves after each one), so `/audit resume` carries on from there.
    pub fn stop(&self) {
        let Some(pid) = self.shared.lock().unwrap().pid else { return };
        #[cfg(unix)]
        let _ = Command::new("kill").args(["-INT", &pid.to_string()]).status();
        // Windows has no Ctrl-C to send to a windowless child; bla's state is saved after every job, so stopping
        // it outright loses only the jobs in flight.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).creation_flags(0x0800_0000).status();
            let mut s = self.shared.lock().unwrap();
            s.stopped = true;
            s.version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_finds_the_newest_unfinished_audit() {
        let home = std::env::temp_dir().join(format!("bla-home-{}", std::process::id()));
        assert_eq!(last_unfinished(&home), None);
        for (id, phase, target) in [("20261201-100000-a", 2, "/old"), ("20261201-120000-b", 3, "/newer"), ("20261201-130000-c", 5, "/done")] {
            let d = home.join("audits").join(id);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("state.json"), serde_json::json!({"phase": phase, "target": target}).to_string()).unwrap();
        }
        assert_eq!(last_unfinished(&home), Some(("20261201-120000-b".into(), PathBuf::from("/newer"))));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn the_answer_follows_the_audit() {
        let mut s = Shared { running: true, ..Default::default() };
        assert!(render(&s).contains("Starting"));
        apply(&mut s, r#"{"type":"start","id":"a1","core":["m1","m2"]}"#);
        apply(&mut s, r#"{"type":"event","text":"Audit 2/5: 6 hunting jobs"}"#);
        apply(&mut s, r#"{"type":"event","text":"  F1 high: SQL injection at db.py:3 (found by m1)"}"#);
        apply(&mut s, r#"{"type":"progress","text":"hunting 3/6","phase":2}"#);
        let text = render(&s);
        assert!(text.contains("**Audit 2/5: 6 hunting jobs**") && text.contains("- F1 high: SQL injection") && text.contains("_hunting 3/6…_"), "{text}");
        assert_eq!(s.version, 4);
        apply(&mut s, "not json");
        assert_eq!(s.version, 4, "noise changes nothing");

        apply(&mut s, r##"{"type":"done","report":"/r.md","markdown":"# Security audit of shop"}"##);
        s.running = false;
        assert!(render(&s).starts_with("# Security audit of shop") && render(&s).contains("`/r.md`"));

        let mut s = Shared { id: Some("a2".into()), ..Default::default() };
        apply(&mut s, r#"{"type":"stopped","id":"a2"}"#);
        assert!(render(&s).contains("/audit resume") && render(&s).contains("--resume a2"));
    }
}
