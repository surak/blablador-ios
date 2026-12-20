//! The tools every session starts with: read, write and edit come from the shared engine; bash and its background
//! jobs are bla's own, since they go through bla's job table.

pub use blablador_engine::files::{forget_outputs, shorten, Edit, Read, Seen, Write};
#[cfg(test)]
use blablador_engine::files::{apply_edits, diff, Change};
use blablador_engine::files::{BASH_BYTES, BASH_LINES};
use crate::jobs;
use crate::plugin::{Kind, Plugin, Tool, ToolCtx, ToolOutput};
use crate::util;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// At start: removes folders an earlier bla left behind, once a day old and their process gone.
pub fn clear_old_outputs() {
    blablador_engine::files::clear_old_outputs(crate::audit::alive);
}

pub struct Bash;

impl Tool for Bash {
    fn name(&self) -> &str {
        "bash"
    }
    fn description(&self) -> &str {
        "Run a shell command in the working directory and get its output and exit code. Long output keeps its start and end (2000 lines or 50 KB in all), and the whole of it is saved to a file whose path the result gives. Default timeout 120 s, at most 600. Not for interactive programs. To find files or text use glob and grep, to see a file use read, not find, grep, cat or sed."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {
            "command": {"type": "string"},
            "timeout": {"type": "integer", "description": "Seconds, default 120"},
            "run_in_background": {"type": "boolean", "description": "Start it and carry on without waiting. It becomes a background job: it says here when it ends, bash_output reads it meanwhile by job id, bash_kill stops it, and /jobs shows it."}
        }, "required": ["command"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Exec
    }
    fn subject(&self, args: &Value) -> Option<String> {
        args["command"].as_str().map(String::from)
    }
    /// Runs it as a background job that this turn happens to wait for.
    ///
    /// Every running thing belongs in one table — agents, scripts, servers — and a command the model runs is
    /// only a job with someone waiting on it. Going through the table is what lets the screen show its output
    /// while it runs instead of a blank wait and then everything at once, and what lets the user push it into
    /// the background and get on with something else, with an id to come back by.
    fn run(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(command) = args["command"].as_str().filter(|c| !c.trim().is_empty()) else { return ToolOutput::err("Give a command.") };
        let seconds = args["timeout"].as_u64().unwrap_or(120).clamp(1, 600);
        let name = util::clip(command.trim().lines().next().unwrap_or(command), 30).to_string();
        let id = match crate::jobs::table().start_shell(command, Some(&name), ctx.cwd) {
            Ok(id) => id,
            Err(e) => return ToolOutput::err(e),
        };
        // Asked to be left running: hand back the job and carry on, without waiting at all.
        if args["run_in_background"].as_bool().unwrap_or(false) {
            if let Some(me) = crate::registry::self_id() {
                crate::jobs::table().notify(id, &me);
            }
            let pid = crate::jobs::table().pid_of(id).map(|p| format!(" (pid {p})")).unwrap_or_default();
            return ToolOutput::ok(format!(
                "Started job {id}{pid}. It tells you here when it ends; bash_output (id {id}) reads it meanwhile, \
                 bash_kill stops it."
            ));
        }
        crate::jobs::hold(id);
        let started = std::time::Instant::now();
        let outcome = loop {
            // Let go: the job carries on, nobody waits for it, and the id is how to find it again.
            if crate::jobs::detach_asked() {
                crate::jobs::release();
                crate::jobs::note_detached();
                if let Some(me) = crate::registry::self_id() {
                    crate::jobs::table().notify(id, &me);
                }
                let pid = crate::jobs::table().pid_of(id).map(|p| format!(" (pid {p})")).unwrap_or_default();
                return ToolOutput::ok(format!(
                    "The user moved this to the background as job {id}{pid}. It is still running and will say here when \
                     it ends. Do not wait for it, do not poll it, and do not start anything to watch it — say what you \
                     have and stop, so the user can type. /jobs shows it; bash_kill with id {id} stops it."
                ));
            }
            match crate::jobs::table().finished(id) {
                Some(code) => break Some(code),
                None if ctx.cancel.load(std::sync::atomic::Ordering::Relaxed) => break None,
                None if started.elapsed() > Duration::from_secs(seconds) => break None,
                None => std::thread::sleep(Duration::from_millis(60)),
            }
        };
        crate::jobs::release();
        let timed_out = outcome.is_none() && started.elapsed() > Duration::from_secs(seconds);
        let text = crate::jobs::table().peek(id, usize::MAX).unwrap_or_default();
        if outcome.is_none() {
            let _ = crate::jobs::table().kill(id);
        }
        let out = shorten(text.trim_end(), BASH_LINES, BASH_BYTES);
        match outcome {
            Some(Some(0)) => ToolOutput::ok(if out.is_empty() { "(no output)".into() } else { out }),
            Some(Some(code)) => ToolOutput::err(format!("{out}\n[exit code {code}]").trim_start().to_string()),
            Some(None) => ToolOutput::err(format!("{out}\n[stopped]").trim_start().to_string()),
            None if timed_out => ToolOutput::err(format!("{out}\n[stopped after {seconds} s]").trim_start().to_string()),
            None => ToolOutput::err(format!("{out}\n[stopped by the user]").trim_start().to_string()),
        }
    }
}

pub struct CoreTools {
    seen: Arc<Seen>,
}

impl CoreTools {
    pub fn new() -> CoreTools {
        CoreTools { seen: Arc::new(Seen::default()) }
    }
}

impl Plugin for CoreTools {
    fn name(&self) -> &str {
        "core-tools"
    }
    fn description(&self) -> &str {
        "read, write, edit, bash (with bash_output and bash_kill for what it leaves running), glob and grep"
    }
    fn tools(&self) -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(Read { seen: self.seen.clone() }),
            Arc::new(Write { seen: self.seen.clone() }),
            Arc::new(Edit { seen: self.seen.clone() }),
            Arc::new(Bash),
            Arc::new(Output),
            Arc::new(Kill),
            Arc::new(JobStatus),
            Arc::new(super::search::Glob),
            Arc::new(super::search::Grep),
        ]
    }
}

/// What you can see in /jobs, the model can read: everything this conversation has running or finished, and the progress
/// of one — an agent's last steps, a team's plan and board, an audit's findings so far. Results still come by themselves.
struct JobStatus;

impl Tool for JobStatus {
    fn name(&self) -> &str {
        "job_status"
    }
    fn description(&self) -> &str {
        "This conversation's background work. With no id: every job and agent, running or finished — commands, timers, \
         agents, teams, audits — with its id, kind and state. With an id (a job number, or an agent's id or name from \
         list_agents): its progress — an agent's last steps, a team's plan (each unit and its state) and latest board \
         posts, an audit's phase and findings so far, a command's last lines. Everything reports back by itself as a \
         message when it is done: read this to decide something or when the user asks, never in a loop to wait. \
         bash_kill with a job number stops any of them."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {"id": {"type": "string", "description": "A job number, or an agent's id or name; leave out for the list"}}})
    }
    fn kind(&self, _: &Value) -> Kind {
        Kind::Read
    }
    fn run(&self, args: &Value, _: &ToolCtx) -> ToolOutput {
        let wanted = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from).or_else(|| args["id"].as_u64().map(|n| n.to_string()));
        match wanted {
            None => ToolOutput::ok(job_list()),
            Some(id) => match job_progress(&id) {
                Ok(text) => ToolOutput::ok(text),
                Err(e) => ToolOutput::err(e),
            },
        }
    }
}

/// Every job of this process and every agent of this conversation, one line each.
fn job_list() -> String {
    let me = crate::registry::self_id().unwrap_or_default();
    let mut lines = Vec::new();
    let jobs = jobs::table().all();
    for j in &jobs {
        let state = if j.running { "running" } else { "finished" };
        lines.push(format!("job {}  {}  {state}  {}s  {}  ({})", j.id, j.sort.label(), j.seconds, util::clip(&j.name, 60), util::clip(&j.status, 80)));
    }
    // Agents that are not a job of this process: a team's members, and agents idle between messages.
    for a in crate::registry::mine() {
        if a.id == me || jobs.iter().any(|j| j.agent.as_deref() == Some(a.id.as_str())) {
            continue;
        }
        let name = if a.name.trim().is_empty() { a.kind.label().to_string() } else { a.name.clone() };
        lines.push(format!("agent {}  @{name}  {}  {}  {}", a.id, a.kind.label(), a.state.label(), util::clip(&a.doing, 80)));
    }
    if lines.is_empty() {
        "Nothing is running or has run in this conversation.".into()
    } else {
        lines.join("\n")
    }
}

/// One job's or agent's progress, by what it is.
fn job_progress(id: &str) -> Result<String, String> {
    if let Some(n) = id.trim_start_matches('#').parse::<usize>().ok() {
        let j = jobs::table().all().into_iter().find(|j| j.id == n).ok_or(format!("There is no job {n}; job_status with no id lists them."))?;
        let head = format!("job {}  {}  {}  {}s  {}", j.id, j.sort.label(), if j.running { "running" } else { "finished" }, j.seconds, j.name);
        let body = match j.sort {
            jobs::Sort::Agent => j.agent.as_deref().map(|a| crate::registry::steps_of(a, 30)).unwrap_or_default(),
            jobs::Sort::Audit => crate::audit::progress_of_mine().or_else(|| jobs::table().peek(n, 30)).unwrap_or_default(),
            // A team's is its plan and the latest of its board; a command's and a timer's, what it printed.
            _ => jobs::table().peek(n, if j.sort == jobs::Sort::Team { 80 } else { 30 }).unwrap_or_default(),
        };
        return Ok(format!("{head}\n{body}"));
    }
    let name = id.trim_start_matches('@');
    let a = crate::registry::mine()
        .into_iter()
        .find(|a| a.id == name || a.name == name)
        .ok_or(format!("No job or agent of this conversation is called {id}; job_status with no id lists them."))?;
    Ok(format!("agent {}  @{}  {}  {}\n{}", a.id, a.name, a.kind.label(), a.state.label(), crate::registry::steps_of(&a.id, 30)))
}

/// A background job's id, however the model spelled it.
fn id_arg(args: &Value) -> Option<usize> {
    args["id"].as_u64().map(|i| i as usize).or_else(|| args["id"].as_str().and_then(|s| s.trim().parse().ok()))
}

/// Reads a background job. Here beside `bash` rather than in its own plugin: starting a command and seeing
/// what it wrote are one facility, and splitting them let an agent have the first without the second.
struct Output;
struct Kill;

impl Tool for Output {
    fn name(&self) -> &str {
        "bash_output"
    }
    fn description(&self) -> &str {
        "Read a background job's output: by default only what is new since the last read; with since_last false, the last 200 KB. Also says whether it is still running."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {
            "id": {"type": "integer"},
            "since_last": {"type": "boolean"}
        }, "required": ["id"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Read
    }
    fn run(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        let Some(id) = id_arg(args) else { return ToolOutput::err("Give the job's id.") };
        match jobs::table().output(id, args["since_last"].as_bool().unwrap_or(true)) {
            Ok(t) => ToolOutput::ok(t),
            Err(e) => ToolOutput::err(e),
        }
    }
}

impl Tool for Kill {
    fn name(&self) -> &str {
        "bash_kill"
    }
    fn description(&self) -> &str {
        "Stop a background job and everything it started."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {"id": {"type": "integer"}}, "required": ["id"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Exec
    }
    fn subject(&self, args: &Value) -> Option<String> {
        id_arg(args).map(|id| format!("kill job {id}"))
    }
    fn run(&self, args: &Value, _ctx: &ToolCtx) -> ToolOutput {
        let Some(id) = id_arg(args) else { return ToolOutput::err("Give the job's id.") };
        match jobs::table().kill(id) {
            Ok(t) => ToolOutput::ok(t),
            Err(e) => ToolOutput::err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    /// job_status lists what this conversation has running and reads one: a job's last lines, and an agent's steps with a
    /// streamed reply joined into one; an id that is nothing here is an error, not an empty answer.
    #[test]
    fn job_status_lists_and_reads_background_work() {
        let id = crate::jobs::table().start_work("print-twice", "two lines", None, crate::jobs::Sort::Shell, |_, say| {
            say("line one\n");
            say("line two\n");
            "done".into()
        });
        for _ in 0..100 {
            if crate::jobs::table().peek(id, 5).is_some_and(|t| t.contains("line two")) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let cwd = std::env::temp_dir();
        let ctx = ToolCtx { cwd: &cwd, cancel: &cancel };
        let list = JobStatus.run(&json!({}), &ctx);
        assert!(list.content.contains(&format!("job {id}")) && list.content.contains("print-twice"), "{}", list.content);
        let one = JobStatus.run(&json!({"id": id.to_string()}), &ctx);
        assert!(one.content.contains("line one") && one.content.contains("line two"), "{}", one.content);
        assert!(JobStatus.run(&json!({"id": "nobody-here"}), &ctx).is_error);
        // An agent's log, read as steps.
        let agent = format!("steps-{}", crate::util::random_hex(6));
        std::fs::create_dir_all(crate::registry::agent_dir(&agent)).unwrap();
        std::fs::write(
            crate::registry::log_of(&agent),
            "{\"type\":\"wake\",\"prompt\":\"check the parser\"}\n{\"type\":\"text\",\"text\":\"Looking \"}\n{\"type\":\"text\",\"text\":\"now.\"}\n{\"type\":\"tool_start\",\"name\":\"grep\",\"summary\":\"parse\"}\n",
        )
        .unwrap();
        assert_eq!(crate::registry::steps_of(&agent, 10), "asked: check the parser\nsaid: Looking now.\ntool: grep parse");
        let _ = std::fs::remove_dir_all(crate::registry::agent_dir(&agent));
    }

    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bla-tools-{}", util::random_hex(8)));
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn edits_need_unique_exact_text() {
        let c = |o: &str, n: &str| Change { old: o.into(), new: n.into(), all: false };
        let ok = |t: &str, e: &[Change]| apply_edits(t, e).map(|r| r.0);
        assert_eq!(ok("a b a", &[c("b", "c")]).unwrap(), "a c a");
        assert!(apply_edits("a b a", &[c("a", "x")]).unwrap_err().contains("2 times"));
        assert_eq!(ok("a b a", &[Change { all: true, ..c("a", "x") }]).unwrap(), "x b x");
        assert!(apply_edits("a b", &[c("z", "x")]).unwrap_err().contains("not found"));
        assert_eq!(ok("one two", &[c("one", "1"), c("two", "2")]).unwrap(), "1 2");
        let near = apply_edits("fn main() {\n    let total = count(items);\n}\n", &[c("let total = count(item_list);", "x")]).unwrap_err();
        assert!(near.contains("     2\t    let total = count(items);"), "{near}");
    }

    #[test]
    fn near_misses_match_one_place_and_say_how() {
        let c = |o: &str, n: &str| Change { old: o.into(), new: n.into(), all: false };
        let one = |t: &str, o: &str, n: &str| apply_edits(t, &[c(o, n)]);
        // Typographic quotes and dashes in old_text.
        let (t, notes) = one("say(\"it's 1-2\");\n", "say(\u{201C}it\u{2019}s 1\u{2013}2\u{201D});", "say(\"x\");").unwrap();
        assert_eq!(t, "say(\"x\");\n");
        assert!(notes[0].contains("typographic"), "{notes:?}");
        // Trailing whitespace in the file.
        let (t, notes) = one("a = 1;   \nb = 2;\n", "a = 1;\nb = 2;\n", "a = 3;\nb = 4;\n").unwrap();
        assert_eq!(t, "a = 3;\nb = 4;\n");
        assert!(notes[0].contains("trailing whitespace"), "{notes:?}");
        // Wrong indentation: the new text takes the file's.
        let (t, notes) =
            one("fn f() {\n        if x {\n            y();\n        }\n}\n", "    if x {\n        y();\n    }", "    if x {\n        z();\n    }").unwrap();
        assert_eq!(t, "fn f() {\n        if x {\n            z();\n        }\n}\n");
        assert!(notes[0].contains("indentation"), "{notes:?}");
        // Whitespace inside a line.
        let (t, notes) = one("let  total =   a + b;\n", "let total = a + b;", "let total = a - b;").unwrap();
        assert_eq!(t, "let total = a - b;\n");
        assert!(notes[0].contains("collapsed"), "{notes:?}");
        // CRLF file, LF old_text: the line breaks stay CRLF.
        let (t, _) = one("a\r\nb\r\nc\r\n", "a\nb\n", "x\ny\n").unwrap();
        assert_eq!(t, "x\r\ny\r\nc\r\n");
        // CRLF file, old_text without a final break: the break after it stays CRLF.
        assert_eq!(one("a\r\nb\r\nc\r\n", "a\nb", "x\ny").unwrap().0, "x\r\ny\r\nc\r\n");
        assert_eq!(one("a = 1;\r\nb = 2;\r\n", "a = 1;   ", "a = 2;").unwrap().0, "a = 2;\r\nb = 2;\r\n");
        // Collapsed match keeps the file's indentation for every new line.
        assert_eq!(one("    x  = 1\n", "    x = 1", "    y = 2\n    z = 3").unwrap().0, "    y = 2\n    z = 3\n");
        // Collapsed match takes the line break old_text ended with, so it is not doubled.
        assert_eq!(one("let  total = a + b;\nlet y = 2;\n", "let total = a + b;\n", "let total = a - b;\n").unwrap().0, "let total = a - b;\nlet y = 2;\n");
        assert_eq!(one("let  x = 1;   \nz\n", "let x = 1;  \n", "let x = 2;\n").unwrap().0, "let x = 2;\nz\n");
        assert_eq!(one("let  x = 1;\r\nz\r\n", "let x = 1;\n", "let x = 2;\n").unwrap().0, "let x = 2;\r\nz\r\n");
        // Ambiguous after loosening: refused.
        let e = one("\tx = 1;\n  x = 1;\n", "    x = 1;\n", "y\n").unwrap_err();
        assert!(e.contains("2 places"), "{e}");
        // Already applied.
        let e = one("let total = sum(items);\n", "let total = count(items);", "let total = sum(items);").unwrap_err();
        assert!(e.contains("already in the file"), "{e}");
    }

    #[test]
    fn an_edit_shows_its_diff() {
        let before = (1..=20).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n") + "\n";
        let after = before.replace("line 5\n", "line five\n").replace("line 15\n", "");
        let d = diff(&before, &after);
        assert_eq!(d, "@@ -2,7 +2,7 @@\n line 2\n line 3\n line 4\n-line 5\n+line five\n line 6\n line 7\n line 8\n@@ -12,7 +12,6 @@\n line 12\n line 13\n line 14\n-line 15\n line 16\n line 17\n line 18");
        let dir = temp();
        std::fs::write(dir.join("f.txt"), &before).unwrap();
        let cancel = AtomicBool::new(false);
        let ctx = ToolCtx { cwd: &dir, cancel: &cancel };
        let tools = CoreTools::new().tools();
        tools[0].run(&json!({"path": "f.txt"}), &ctx);
        let out = tools[2].run(&json!({"path": "f.txt", "old_text": "line 5\n", "new_text": "line five\n"}), &ctx);
        assert!(out.content.contains("-line 5\n+line five"), "{}", out.content);
        // Emptying a file: the new side starts at line 0.
        assert_eq!(diff("a\nb\n", ""), "@@ -1,2 +0,0 @@\n-a\n-b");
        assert_eq!(diff("", "a\n"), "@@ -0,0 +1,1 @@\n+a");
        // Only the final newline or the line endings change: the diff still shows it.
        assert_eq!(diff("a", "a\n"), "@@ -1,1 +1,1 @@\n-a\n\\ No newline at end of file\n+a");
        assert!(!diff("a\nb", "a\r\nb\r\n").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_edit_after_a_formatter_needs_no_reread() {
        let dir = temp();
        let cancel = AtomicBool::new(false);
        let ctx = ToolCtx { cwd: &dir, cancel: &cancel };
        let tools = CoreTools::new().tools();
        let (read, write, edit) = (&tools[0], &tools[1], &tools[2]);
        let f = dir.join("f.rs");
        std::fs::write(&f, "fn a() {}\nfn b() {}\n").unwrap();
        read.run(&json!({"path": "f.rs"}), &ctx);
        // Rewritten with the same content (a formatter with nothing to do): a later mtime, no change.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&f, "fn a() {}\nfn b() {}\n").unwrap();
        let out = edit.run(&json!({"path": "f.rs", "old_text": "fn a() {}", "new_text": "fn a() { 1 }"}), &ctx);
        assert!(!out.is_error && !out.content.contains("changed on disk"), "{}", out.content);
        // Changed elsewhere: old_text still matches, so the edit goes ahead and says so.
        std::fs::write(&f, "// formatted\nfn a() { 1 }\nfn b() {}\n").unwrap();
        let out = edit.run(&json!({"path": "f.rs", "old_text": "fn b() {}", "new_text": "fn b() { 2 }"}), &ctx);
        assert!(!out.is_error && out.content.contains("had changed on disk"), "{}", out.content);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "// formatted\nfn a() { 1 }\nfn b() { 2 }\n");
        // That edit didn't show the rest of the file, so a whole-file write still needs a read; edits still work.
        assert!(write.run(&json!({"path": "f.rs", "content": "fn a() { 1 }\nfn b() { 2 }\n"}), &ctx).is_error);
        assert!(!edit.run(&json!({"path": "f.rs", "old_text": "fn a() { 1 }", "new_text": "fn a() { 3 }"}), &ctx).is_error);
        // The region itself changed: refused.
        std::fs::write(&f, "fn c() {}\n").unwrap();
        let out = edit.run(&json!({"path": "f.rs", "old_text": "fn b() { 2 }", "new_text": "x"}), &ctx);
        assert!(out.is_error && out.content.contains("changed on disk"), "{}", out.content);
        // A whole-file write still needs a fresh read.
        assert!(write.run(&json!({"path": "f.rs", "content": "y"}), &ctx).is_error);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn read_before_write_and_edit() {
        let dir = temp();
        let cancel = AtomicBool::new(false);
        let ctx = ToolCtx { cwd: &dir, cancel: &cancel };
        let plugin = CoreTools::new();
        let tools = plugin.tools();
        let (read, write, edit) = (&tools[0], &tools[1], &tools[2]);
        let created = write.run(&json!({"path": "a/b.txt", "content": "hello\nworld\n"}), &ctx);
        assert!(!created.is_error, "{}", created.content);
        std::fs::write(dir.join("other.txt"), "x").unwrap();
        assert!(edit.run(&json!({"path": "other.txt", "old_text": "x", "new_text": "y"}), &ctx).content.contains("haven't read"));
        assert!(!edit.run(&json!({"path": "a/b.txt", "old_text": "world", "new_text": "there"}), &ctx).is_error);
        assert_eq!(std::fs::read_to_string(dir.join("a/b.txt")).unwrap(), "hello\nthere\n");
        let out = read.run(&json!({"path": "a/b.txt", "offset": 2}), &ctx);
        assert_eq!(out.content, "     2\tthere\n");
        assert!(read.run(&json!({"path": "a"}), &ctx).content.contains("b.txt"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bash_output_and_exit_code() {
        // The commands are Unix shell; Windows runs cmd.
        if cfg!(windows) {
            return;
        }
        let dir = temp();
        let cancel = AtomicBool::new(false);
        let ctx = ToolCtx { cwd: &dir, cancel: &cancel };
        let ok = Bash.run(&json!({"command": "echo hi; echo oops >&2"}), &ctx);
        assert_eq!(ok.content, "hi\noops");
        let failed = Bash.run(&json!({"command": "exit 3"}), &ctx);
        assert!(failed.is_error && failed.content.contains("exit code 3"));
        std::env::set_var("BLABLADOR_API_KEY", "secret-test");
        let env = Bash.run(&json!({"command": "echo \"[$BLABLADOR_API_KEY]\""}), &ctx);
        assert_eq!(env.content, "[]");
        // Long output keeps its first and last lines, and the whole of it is in the file the result names.
        let long = Bash.run(&json!({"command": "seq 1 5000"}), &ctx);
        assert!(long.content.starts_with("1\n2\n") && long.content.contains("\n5000\n[Output cut"), "{}", util::clip(&long.content, 200));
        let saved = long.content.rsplit(" are in ").next().unwrap().split(": read").next().unwrap();
        assert_eq!(std::fs::read_to_string(saved).unwrap().lines().count(), 5000);
        let _ = std::fs::remove_file(saved);
        let slow = Bash.run(&json!({"command": "sleep 5", "timeout": 1}), &ctx);
        assert!(slow.content.contains("stopped after 1 s"));
        // A background job holding the pipes doesn't keep the call waiting.
        let started = std::time::Instant::now();
        let background = Bash.run(&json!({"command": "sleep 30 & echo started"}), &ctx);
        assert!(background.content.contains("started"), "{}", background.content);
        assert!(started.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(dir);
    }
}
