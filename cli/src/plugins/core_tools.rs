//! The four tools every session starts with, as in pi: read, write, edit and bash.
//!
//! Files must be read before they are changed, and must not have changed on disk since: the model then
//! never overwrites work it hasn't seen. Writes go to a temporary file first and are renamed into place.

use crate::jobs;
use crate::plugin::{Kind, Plugin, Tool, ToolCtx, ToolOutput};
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const READ_LINES: usize = 2000;
const READ_BYTES: usize = 50 * 1024;
const BASH_LINES: usize = 2000;
const BASH_BYTES: usize = 50 * 1024;
const MAX_FILE: u64 = 20 * 1024 * 1024;

/// A hash of each file's content when it was last read or written by a tool, so a change can check what happened
/// in between. Content rather than modification time: a formatter that rewrites a file unchanged, or a touch, is no
/// change.
#[derive(Default)]
pub struct Seen(Mutex<HashMap<PathBuf, Option<u64>>>);

fn content_hash(path: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let bytes = std::fs::read(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    Some(h.finish())
}

impl Seen {
    fn record(&self, path: &Path) {
        self.0.lock().unwrap().insert(path.to_path_buf(), content_hash(path));
    }

    /// An error when an existing file wasn't read first; otherwise whether its content changed since.
    fn check(&self, path: &Path, shown: &str) -> Result<bool, String> {
        if !path.exists() {
            return Ok(false);
        }
        match self.0.lock().unwrap().get(path) {
            None => Err(format!("{shown} exists and you haven't read it yet. Read it first, then change it.")),
            Some(hash) => Ok(*hash != content_hash(path)),
        }
    }
}

fn path_arg(args: &Value) -> Option<&str> {
    args["path"].as_str().or(args["file_path"].as_str()).filter(|p| !p.trim().is_empty())
}

/// Writes through a temporary file in the same folder, keeping the file's permissions.
fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_file_name(format!(".{}.bla-{}", path.file_name().and_then(|n| n.to_str()).unwrap_or("file"), util::random_hex(6)));
    std::fs::write(&tmp, contents)?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub struct Read {
    seen: Arc<Seen>,
}

impl Tool for Read {
    fn name(&self) -> &str {
        "read"
    }
    fn description(&self) -> &str {
        "Read a text file, with line numbers, or look at a picture (PNG, JPEG, GIF, WebP): you see it yourself, and can come back to it later. Long files come in parts: give offset (first line, from 1) and limit. A folder lists its entries."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {
            "path": {"type": "string", "description": "File or folder, relative to the working directory or absolute"},
            "offset": {"type": "integer", "description": "First line to read, from 1"},
            "limit": {"type": "integer", "description": "How many lines"}
        }, "required": ["path"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Read
    }
    fn subject(&self, args: &Value) -> Option<String> {
        path_arg(args).map(String::from)
    }
    fn run(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(given) = path_arg(args) else { return ToolOutput::err("Give a path.") };
        let path = util::resolve(ctx.cwd, given);
        if path.is_dir() {
            let mut names: Vec<String> = match std::fs::read_dir(&path) {
                Ok(entries) => entries.flatten().map(|e| e.file_name().to_string_lossy().to_string() + if e.path().is_dir() { "/" } else { "" }).collect(),
                Err(e) => return ToolOutput::err(format!("{given}: {e}")),
            };
            names.sort();
            return ToolOutput::ok(if names.is_empty() { "(empty folder)".to_string() } else { names.join("\n") });
        }
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > MAX_FILE => {
                return ToolOutput::err(format!("{given} is {} MB; read parts of it with bash (head, sed -n).", m.len() / 1_000_000))
            }
            Err(e) => return ToolOutput::err(format!("{given}: {e}")),
            _ => {}
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return ToolOutput::err(format!("{given}: {e}")),
        };
        if let Some(url) = picture(&bytes) {
            self.seen.record(&path);
            return ToolOutput {
                content: format!("Read the picture {given}: it is attached for you to see."),
                is_error: false,
                images: vec![url],
                shown: None,
            };
        }
        // UTF-16 (PowerShell's `>`, Notepad's "Unicode") has NUL bytes too, but is text.
        let Some((text, _)) = blablador_models::text::decode(&bytes) else {
            let image =
                bytes.starts_with(&[0x89, b'P', b'N', b'G']) || bytes.starts_with(&[0xff, 0xd8]) || bytes.starts_with(b"GIF8") || bytes.starts_with(b"RIFF");
            return ToolOutput::err(if image {
                format!("{given} is an image: use look_at_image to see it (or ocr_image for the exact text of a document).")
            } else {
                format!("{given} is a binary file.")
            });
        };
        self.seen.record(&path);
        let lines: Vec<&str> = text.lines().collect();
        let offset = args["offset"].as_u64().unwrap_or(1).max(1) as usize;
        let limit = args["limit"].as_u64().map(|l| l as usize).unwrap_or(READ_LINES).min(READ_LINES);
        if offset > lines.len().max(1) {
            return ToolOutput::err(format!("{given} has {} lines.", lines.len()));
        }
        let mut out = String::new();
        let mut last = offset - 1;
        for (i, line) in lines.iter().enumerate().skip(offset - 1).take(limit) {
            let numbered = format!("{:>6}\t{}\n", i + 1, util::clip(line, 2000));
            if out.len() + numbered.len() > READ_BYTES {
                break;
            }
            out.push_str(&numbered);
            last = i + 1;
        }
        if last < lines.len() {
            out.push_str(&format!("\n[Lines {offset}–{last} of {}. Read on with offset={}.]", lines.len(), last + 1));
        }
        if out.is_empty() {
            out = "(empty file)".into();
        }
        ToolOutput::ok(out)
    }
}

pub struct Write {
    seen: Arc<Seen>,
}

impl Tool for Write {
    fn name(&self) -> &str {
        "write"
    }
    fn description(&self) -> &str {
        "Write a whole file: create it, or replace an existing file you have read. Folders are created as needed."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {
            "path": {"type": "string"},
            "content": {"type": "string", "description": "The complete new content"}
        }, "required": ["path", "content"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Write
    }
    fn subject(&self, args: &Value) -> Option<String> {
        path_arg(args).map(String::from)
    }
    fn summary(&self, args: &Value) -> String {
        let lines = args["content"].as_str().map(|c| c.lines().count()).unwrap_or(0);
        format!("{} ({lines} lines)", path_arg(args).unwrap_or_default())
    }
    fn run(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(given) = path_arg(args) else { return ToolOutput::err("Give a path.") };
        let Some(content) = args["content"].as_str() else { return ToolOutput::err("Give the content.") };
        let path = util::resolve(ctx.cwd, given);
        if path.is_dir() {
            return ToolOutput::err(format!("{given} is a folder."));
        }
        // Replacing the whole file needs the whole file seen as it is now.
        match self.seen.check(&path, given) {
            Err(e) => return ToolOutput::err(e),
            Ok(true) => return ToolOutput::err(format!("{given} changed on disk since you read it. Read it again first.")),
            Ok(false) => {}
        }
        let existed = path.exists();
        if let Err(e) = write_atomic(&path, content.as_bytes()) {
            return ToolOutput::err(format!("{given}: {e}"));
        }
        self.seen.record(&path);
        ToolOutput::ok(format!("{} {given} ({} lines).", if existed { "Replaced" } else { "Created" }, content.lines().count()))
    }
}

pub struct Edit {
    seen: Arc<Seen>,
}

/// One replacement: `all` replaces every occurrence instead of demanding exactly one.
pub struct Change {
    pub old: String,
    pub new: String,
    pub all: bool,
}

/// The file's lines most like the first line of `old`, so a failed edit says where the text really is.
fn closest(text: &str, old: &str) -> Option<String> {
    let first = old.lines().map(str::trim).find(|l| !l.is_empty())?;
    let words: Vec<&str> = first.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| w.len() > 1).collect();
    if words.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let (best, score) =
        lines.iter().enumerate().map(|(i, l)| (i, words.iter().filter(|w| l.contains(*w)).count())).max_by_key(|&(i, n)| (n, std::cmp::Reverse(i)))?;
    if score * 2 < words.len() {
        return None;
    }
    let span = old.lines().count().max(1);
    let shown: Vec<String> = lines.iter().enumerate().skip(best).take(span.min(8)).map(|(i, l)| format!("{:>6}\t{l}", i + 1)).collect();
    Some(shown.join("\n"))
}

/// Straight quotes and plain hyphens for their typographic look-alikes, one character for one.
fn plain_char(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => '"',
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}' | '\u{2014}' | '\u{2015}' | '\u{2212}' => '-',
        '\u{00A0}' | '\u{2007}' | '\u{202F}' => ' ',
        c => c,
    }
}

/// `text` normalised, with the byte span in `text` each normalised character came from. With `collapse`, every run
/// of whitespace becomes one space covering the whole run.
fn normalised(text: &str, collapse: bool) -> (String, Vec<(usize, usize)>) {
    let mut out = String::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let c = plain_char(c);
        if collapse && c.is_whitespace() {
            if out.ends_with(' ') && spans.last().is_some_and(|s| s.1 == i) {
                spans.last_mut().unwrap().1 = end;
                continue;
            }
            out.push(' ');
        } else {
            out.push(c);
        }
        spans.push((i, end));
    }
    (out, spans)
}

/// Where `old` occurs in `text` once character-normalised, as byte ranges of `text`.
fn char_matches(text: &str, old: &str, collapse: bool) -> Vec<(usize, usize)> {
    let (t, spans) = normalised(text, collapse);
    let (o, _) = normalised(if collapse { old.trim() } else { old }, collapse);
    if o.is_empty() {
        return Vec::new();
    }
    // Byte offsets in `t` to character indices, so each hit maps back through `spans`.
    let index: HashMap<usize, usize> = t.char_indices().enumerate().map(|(n, (b, _))| (b, n)).collect();
    let lead = collapse && old.starts_with(char::is_whitespace);
    let trail = if collapse { &old[old.trim_end().len()..] } else { "" };
    t.match_indices(o.as_str())
        .filter_map(|(b, m)| {
            let first = *index.get(&b)?;
            let last = first + m.chars().count() - 1;
            Some(widened(text, spans[first].0, spans[last].1, lead, trail))
        })
        .collect()
}

/// A collapsed match widened over the whitespace `old` had around its text: the line's indentation before it when
/// `old` was indented, and trailing blanks plus one line break after it when `old` ended with them.
fn widened(text: &str, mut a: usize, mut b: usize, lead: bool, trail: &str) -> (usize, usize) {
    let bytes = text.as_bytes();
    if lead {
        while a > 0 && matches!(bytes[a - 1], b' ' | b'\t') {
            a -= 1;
        }
    }
    if !trail.is_empty() {
        while b < bytes.len() && matches!(bytes[b], b' ' | b'\t') {
            b += 1;
        }
        if trail.contains('\n') {
            if text[b..].starts_with("\r\n") {
                b += 2;
            } else if text[b..].starts_with('\n') {
                b += 1;
            }
        }
    }
    (a, b)
}

/// Where the lines of `old` occur in `text` as whole lines, each line compared after `norm`. The range covers the
/// matched lines, and their final line break only if `old` ends with one.
fn line_matches(text: &str, old: &str, norm: fn(&str) -> String) -> Vec<(usize, usize)> {
    let ends_nl = old.ends_with('\n');
    let want: Vec<String> = old.strip_suffix('\n').unwrap_or(old).split('\n').map(norm).collect();
    if want.iter().all(|l| l.is_empty()) {
        return Vec::new();
    }
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            lines.push((start, i));
            start = i + 1;
        }
    }
    if start < text.len() {
        lines.push((start, text.len()));
    }
    let have: Vec<String> = lines.iter().map(|&(a, b)| norm(&text[a..b])).collect();
    (0..have.len().saturating_sub(want.len() - 1))
        .filter(|&i| have[i..i + want.len()] == want[..])
        .map(|i| {
            let (a, mut b) = (lines[i].0, lines[i + want.len() - 1].1);
            if ends_nl && b < text.len() {
                b += 1;
            } else if b > a && b < text.len() && text.as_bytes()[b - 1] == b'\r' {
                // The CRLF break stays whole when `old` stops before it.
                b -= 1;
            }
            (a, b)
        })
        .collect()
}

fn plain(line: &str) -> String {
    line.chars().map(plain_char).collect()
}

/// The ways a near miss may still match, loosest last; each must find exactly one place.
const LOOSE: &[(&str, fn(&str, &str) -> Vec<(usize, usize)>)] = &[
    ("typographic quotes and dashes", |t, o| char_matches(t, o, false)),
    ("trailing whitespace ignored", |t, o| line_matches(t, o, |l| plain(l).trim_end().to_string())),
    ("indentation ignored", |t, o| line_matches(t, o, |l| plain(l).trim().to_string())),
    ("whitespace collapsed", |t, o| char_matches(t, o, true)),
];

/// The leading whitespace of the first line that has text.
fn indent_of(text: &str) -> &str {
    let line = text.split('\n').find(|l| !l.trim().is_empty()).unwrap_or("");
    &line[..line.len() - line.trim_start().len()]
}

/// `new` fitted to the text it replaces: re-indented when the model's indentation differed, and with CRLF line breaks
/// when the replaced text has them.
fn fitted(new: &str, old: &str, found: &str) -> String {
    let (said, real) = (indent_of(old), indent_of(found));
    let mut out = new.replace("\r\n", "\n");
    if said != real && out.split('\n').filter(|l| !l.trim().is_empty()).all(|l| l.starts_with(said)) {
        out = out.split('\n').map(|l| if l.trim().is_empty() { l.to_string() } else { format!("{real}{}", &l[said.len()..]) }).collect::<Vec<_>>().join("\n");
    }
    if found.contains("\r\n") {
        out = out.replace('\n', "\r\n");
    }
    out
}

/// Applies the replacements in order; each old text must occur exactly once unless `all` is set. When the exact text is
/// missing, a looser comparison may still find it in one place; the notes say which did.
pub fn apply_edits(text: &str, edits: &[Change]) -> Result<(String, Vec<String>), String> {
    let mut out = text.to_string();
    let mut notes = Vec::new();
    for (n, c) in edits.iter().enumerate() {
        let which = if edits.len() > 1 { format!("Edit {}: ", n + 1) } else { String::new() };
        if c.old.is_empty() {
            return Err(format!("{which}old_text is empty."));
        }
        if c.old == c.new {
            return Err(format!("{which}old_text and new_text are the same; nothing to change."));
        }
        match out.matches(c.old.as_str()).count() {
            0 => {
                let mut loose = None;
                for (how, find) in LOOSE {
                    match find(&out, &c.old).as_slice() {
                        [] => continue,
                        [one] => {
                            loose = Some((*how, *one));
                            break;
                        }
                        many => return Err(format!("{which}old_text was not found exactly, and with {how} it matches {} places; copy it exactly from the file, with enough lines to be unique.", many.len())),
                    }
                }
                if let Some((how, (a, b))) = loose {
                    let new = fitted(&c.new, &c.old, &out[a..b]);
                    out.replace_range(a..b, &new);
                    notes.push(format!("{which}old_text matched only with {how}."));
                    continue;
                }
                let mut hint = if let Some(near) = closest(&out, &c.old) {
                    format!(" The closest text in the file is:\n{near}\nCopy old_text exactly from it (without the line numbers).")
                } else {
                    " Read the file again and copy the text exactly.".to_string()
                };
                if !c.new.trim().is_empty() && out.contains(c.new.as_str()) {
                    hint.push_str(" new_text is already in the file: maybe this change was already made.");
                }
                return Err(format!("{which}old_text was not found.{hint}"));
            }
            _ if c.all => out = out.replace(c.old.as_str(), &c.new),
            1 => out = out.replacen(c.old.as_str(), &c.new, 1),
            count => {
                return Err(format!(
                    "{which}old_text occurs {count} times; include more surrounding lines so it is unique, or set replace_all to change every one."
                ))
            }
        }
    }
    Ok((out, notes))
}

/// Lines of context around each change in an edit's diff, and the most diff lines shown.
const DIFF_CONTEXT: usize = 3;
const DIFF_LINES: usize = 120;

/// A compact unified diff of `before` and `after`, with `DIFF_CONTEXT` lines around each change.
pub fn diff(before: &str, after: &str) -> String {
    // Lines keep their breaks, so a change to a line ending or the final newline still shows.
    let a: Vec<&str> = before.split_inclusive('\n').collect();
    let b: Vec<&str> = after.split_inclusive('\n').collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    // Each line: ' ', '-' or '+', with its line numbers in before and after.
    let mut ops: Vec<(char, usize, usize)> = (0..head).map(|i| (' ', i, i)).collect();
    if am.len() * bm.len() <= 4_000_000 {
        // Longest common subsequence of the changed middle, so separate changes show separately.
        let (n, m) = (am.len(), bm.len());
        let mut len = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                len[i * (m + 1) + j] =
                    if am[i] == bm[j] { len[(i + 1) * (m + 1) + j + 1] + 1 } else { len[(i + 1) * (m + 1) + j].max(len[i * (m + 1) + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                ops.push((' ', head + i, head + j));
                i += 1;
                j += 1;
            } else if i < n && (j == m || len[(i + 1) * (m + 1) + j] >= len[i * (m + 1) + j + 1]) {
                ops.push(('-', head + i, head + j));
                i += 1;
            } else {
                ops.push(('+', head + i, head + j));
                j += 1;
            }
        }
    } else {
        ops.extend((0..am.len()).map(|i| ('-', head + i, head)));
        ops.extend((0..bm.len()).map(|j| ('+', head + am.len(), head + j)));
    }
    ops.extend((0..tail).map(|k| (' ', a.len() - tail + k, b.len() - tail + k)));
    // Hunks: runs of changes, joined when their context would touch.
    let changed: Vec<usize> = ops.iter().enumerate().filter(|(_, o)| o.0 != ' ').map(|(i, _)| i).collect();
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for &i in &changed {
        let (from, to) = (i.saturating_sub(DIFF_CONTEXT), (i + DIFF_CONTEXT + 1).min(ops.len()));
        match hunks.last_mut() {
            Some(h) if from <= h.1 => h.1 = to,
            _ => hunks.push((from, to)),
        }
    }
    let mut out: Vec<String> = Vec::new();
    for (from, to) in hunks {
        let part = &ops[from..to];
        let olds = part.iter().filter(|o| o.0 != '+').count();
        let news = part.iter().filter(|o| o.0 != '-').count();
        // An empty side starts at line 0, as in a unified diff.
        let (old_start, new_start) = (part[0].1 + usize::from(olds > 0), part[0].2 + usize::from(news > 0));
        out.push(format!("@@ -{old_start},{olds} +{new_start},{news} @@"));
        for &(k, i, j) in part {
            let line = if k == '+' { b[j] } else { a[i] };
            out.push(format!("{k}{}", line.trim_end_matches('\n').trim_end_matches('\r')));
            if !line.ends_with('\n') {
                out.push("\\ No newline at end of file".to_string());
            }
        }
    }
    if out.len() > DIFF_LINES {
        let more = out.len() - DIFF_LINES;
        out.truncate(DIFF_LINES);
        out.push(format!("[{more} more diff lines; read the file to see the rest.]"));
    }
    out.join("\n")
}

impl Tool for Edit {
    fn name(&self) -> &str {
        "edit"
    }
    fn description(&self) -> &str {
        "Change a file you have read by replacing exact text; the result shows the diff. old_text should match the file exactly and occur once (a near miss in quotes, dashes or whitespace is still found if it fits one place only) (or set replace_all to change every occurrence, e.g. to rename). Several changes to one file go in edits, applied in order."
    }
    fn parameters(&self) -> Value {
        json!({"type": "object", "properties": {
            "path": {"type": "string"},
            "old_text": {"type": "string", "description": "Exact text to replace"},
            "new_text": {"type": "string", "description": "What replaces it"},
            "replace_all": {"type": "boolean", "description": "Replace every occurrence of old_text"},
            "edits": {"type": "array", "description": "Several replacements instead of old_text/new_text",
                      "items": {"type": "object", "properties": {"old_text": {"type": "string"}, "new_text": {"type": "string"}, "replace_all": {"type": "boolean"}}, "required": ["old_text", "new_text"]}}
        }, "required": ["path"]})
    }
    fn kind(&self, _args: &Value) -> Kind {
        Kind::Write
    }
    fn subject(&self, args: &Value) -> Option<String> {
        path_arg(args).map(String::from)
    }
    fn run(&self, args: &Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(given) = path_arg(args) else { return ToolOutput::err("Give a path.") };
        let path = util::resolve(ctx.cwd, given);
        let change = |e: &Value| -> Option<Change> {
            let old = e["old_text"].as_str().or(e["old_string"].as_str())?;
            let new = e["new_text"].as_str().or(e["new_string"].as_str()).unwrap_or_default();
            Some(Change { old: old.into(), new: new.into(), all: e["replace_all"].as_bool().unwrap_or(false) })
        };
        // Some models send edits as a JSON string rather than an array.
        let list = match &args["edits"] {
            Value::String(s) => serde_json::from_str::<Value>(s).unwrap_or(Value::Null),
            other => other.clone(),
        };
        let mut edits: Vec<Change> = list.as_array().map(|l| l.iter().filter_map(change).collect()).unwrap_or_default();
        edits.extend(change(args));
        if edits.is_empty() {
            return ToolOutput::err("Give old_text and new_text, or edits.");
        }
        if !path.exists() {
            return ToolOutput::err(format!("{given} doesn't exist; use write to create it."));
        }
        // Changed since read (a formatter, a command): the edit still goes ahead when its old text matches in the file
        // as it is now, since only that region has to be as the model saw it.
        let stale = match self.seen.check(&path, given) {
            Err(e) => return ToolOutput::err(e),
            Ok(stale) => stale,
        };
        // Written back in the file's own encoding: a UTF-16 file stays UTF-16, a byte order mark stays.
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return ToolOutput::err(format!("{given}: {e}")),
        };
        let Some((text, encoding)) = blablador_models::text::decode(&bytes) else {
            return ToolOutput::err(format!("{given} is a binary file."));
        };
        // Only a file that reads back to its own bytes: one in another encoding (Latin-1, Shift-JIS) would come back
        // with every character it couldn't read replaced, on lines the edit never touched.
        if blablador_models::text::encode(&text, encoding) != bytes {
            return ToolOutput::err(format!(
                "{given} isn't UTF-8 or UTF-16, so editing it here would damage it: convert it first, or change it with a command."
            ));
        }
        let (changed, mut notes) = match apply_edits(&text, &edits) {
            Ok(t) => t,
            Err(e) if stale => {
                return ToolOutput::err(format!("{given} changed on disk since you read it, and the edit no longer fits it: {e} Read it again first."))
            }
            Err(e) => return ToolOutput::err(e),
        };
        if stale {
            notes.insert(0, format!("{given} had changed on disk since you read it; old_text still matched, so the edit was made."));
        }
        if let Err(e) = write_atomic(&path, &blablador_models::text::encode(&changed, encoding)) {
            return ToolOutput::err(format!("{given}: {e}"));
        }
        // After a stale edit the model has seen only its own region, so the file stays unseen for a whole-file write.
        if !stale {
            self.seen.record(&path);
        }
        let delta = changed.lines().count() as i64 - text.lines().count() as i64;
        let mut said =
            format!("Edited {given}: {} change{}, {}{delta} lines.", edits.len(), if edits.len() == 1 { "" } else { "s" }, if delta >= 0 { "+" } else { "" });
        for note in notes {
            said.push_str(&format!("\n{note}"));
        }
        let shown = diff(&text, &changed);
        if !shown.is_empty() {
            said.push_str(&format!("\n{shown}"));
        }
        ToolOutput::ok(said)
    }
}

/// Pictures the model is shown itself, up to this size; a bigger one goes through look_at_image.
const MAX_PICTURE: usize = 5 * 1024 * 1024;

/// A PNG, JPEG, GIF or WebP file as a data URL, by its first bytes.
fn picture(bytes: &[u8]) -> Option<String> {
    use base64::Engine;
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return None;
    };
    (bytes.len() <= MAX_PICTURE).then(|| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Long output cut to its start and end, with the whole of it saved to a temporary file whose path the result gives,
/// so nothing is lost: the model reads the middle there if it needs it.
pub fn shorten(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let (kept, cut) = blablador_models::text::head_and_tail(text, max_lines, max_bytes);
    if !cut {
        return kept;
    }
    match save_output(text) {
        Some(path) => {
            format!("{kept}\n[Output cut to its start and end; all {} lines are in {}: read or grep it there.]", text.lines().count(), path.display())
        }
        None => format!("{kept}\n[Output cut to its start and end.]"),
    }
}

/// Folders of saved output start with this, then the owning process id and a random part: `bla-output-<pid>-<hex>`.
const OUTPUT_PREFIX: &str = "bla-output-";

/// This process's own folder for saved output, of a name nobody can guess. Made on first use.
fn output_folder() -> &'static Path {
    static FOLDER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    FOLDER.get_or_init(|| std::env::temp_dir().join(format!("{OUTPUT_PREFIX}{}-{}", std::process::id(), util::random_hex(12))))
}

/// Saves full output in this process's folder, readable by this user only.
fn save_output(text: &str) -> Option<PathBuf> {
    save_output_in(output_folder(), text)
}

fn save_output_in(folder: &Path, text: &str) -> Option<PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if let Err(e) = builder.create(folder) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return None;
        }
    }
    // Made by someone else, or swapped after a clean-up: only a real folder nobody else can write into.
    let meta = std::fs::symlink_metadata(folder).ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return None;
    }
    let path = folder.join(format!("{}.txt", util::random_hex(12)));
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    use std::io::Write as _;
    open.open(&path).ok()?.write_all(text.as_bytes()).ok()?;
    Some(path)
}

/// Removes this process's saved output, when bla ends. It may hold anything a command printed.
pub fn forget_outputs() {
    let folder = output_folder();
    if std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// At start: removes folders an earlier bla left behind (it crashed or was killed), once they are a day old and
/// their process is gone. A live bla's folder is never touched, nor a symlink or anything not named like ours.
pub fn clear_old_outputs() {
    clear_old_outputs_in(&std::env::temp_dir(), Duration::from_secs(24 * 3600), crate::audit::alive);
}

fn clear_old_outputs_in(temp: &Path, age: Duration, alive: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(temp) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(pid) = name.strip_prefix(OUTPUT_PREFIX).and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok()) else { continue };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else { continue };
        if !meta.is_dir() {
            continue;
        }
        let old = meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d >= age);
        if old && pid != std::process::id() && !alive(pid) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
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
    #[test]
    fn a_picture_is_read_as_a_picture() {
        let png = [&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13][..], b"IHDR"].concat();
        assert!(super::picture(&png).unwrap().starts_with("data:image/png;base64,"));
        assert!(super::picture(b"plain text").is_none());
        assert!(super::picture(&[&[0xff, 0xd8, 0xff][..], &vec![0; super::MAX_PICTURE]].concat()).is_none());
    }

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

    /// Saved output goes in this process's own private folder, which goes when bla ends (#248).
    #[test]
    fn saved_output_is_private_per_process_and_removed() {
        let text: String = (0..5_000).map(|i| format!("line {i}\n")).collect();
        let short = shorten(&text, 100, 100_000);
        let path = PathBuf::from(short.rsplit(" are in ").next().unwrap().split(": read").next().unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let folder = path.parent().unwrap().to_path_buf();
        assert_eq!(folder, output_folder());
        let name = folder.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with(&format!("{OUTPUT_PREFIX}{}-", std::process::id())), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        }
        forget_outputs();
        assert!(!folder.exists());
    }

    /// A folder that is a symlink or that others can write into is refused (#248).
    #[cfg(unix)]
    #[test]
    fn saved_output_refuses_a_symlink_or_open_folder() {
        use std::os::unix::fs::PermissionsExt;
        let temp = std::env::temp_dir().join(format!("bla-test-{}", util::random_hex(8)));
        std::fs::create_dir(&temp).unwrap();
        let open = temp.join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(save_output_in(&open, "x").is_none());
        let real = temp.join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = temp.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(save_output_in(&link, "x").is_none());
        assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// Leftovers of a process that is gone are removed once old; a live one's, and anything else, stay (#248).
    #[test]
    fn old_outputs_of_dead_processes_are_cleared() {
        let temp = std::env::temp_dir().join(format!("bla-test-{}", util::random_hex(8)));
        std::fs::create_dir(&temp).unwrap();
        let dead = temp.join(format!("{OUTPUT_PREFIX}999991-aa"));
        let live = temp.join(format!("{OUTPUT_PREFIX}999992-bb"));
        let other = temp.join("bla-output-notapid");
        for d in [&dead, &live, &other] {
            std::fs::create_dir(d).unwrap();
        }
        clear_old_outputs_in(&temp, Duration::from_secs(3600), |p| p == 999992);
        assert!(dead.exists(), "too young to remove");
        clear_old_outputs_in(&temp, Duration::ZERO, |p| p == 999992);
        assert!(!dead.exists() && live.exists() && other.exists());
        let _ = std::fs::remove_dir_all(&temp);
    }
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
