//! The file tools every agent starts with: read, write and edit, and the saving of long output.
//!
//! Files must be read before they are changed, and must not have changed on disk since: the model then
//! never overwrites work it hasn't seen. Writes go to a temporary file first and are renamed into place.

use crate::tool::{Kind, Tool, ToolCtx, ToolOutput};
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const READ_LINES: usize = 2000;
const READ_BYTES: usize = 50 * 1024;
/// What a command's output is cut to: its start and end, this many lines or bytes in all.
pub const BASH_LINES: usize = 2000;
pub const BASH_BYTES: usize = 50 * 1024;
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
    pub seen: Arc<Seen>,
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
    pub seen: Arc<Seen>,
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
    pub seen: Arc<Seen>,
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
pub fn clear_old_outputs(alive: impl Fn(u32) -> bool) {
    clear_old_outputs_in(&std::env::temp_dir(), Duration::from_secs(24 * 3600), alive);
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

/// read, write and edit, sharing one record of what was read.
pub fn file_tools(seen: Arc<Seen>) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(Read { seen: seen.clone() }), Arc::new(Write { seen: seen.clone() }), Arc::new(Edit { seen })]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_as_a_picture() {
        let png = [&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13][..], b"IHDR"].concat();
        assert!(super::picture(&png).unwrap().starts_with("data:image/png;base64,"));
        assert!(super::picture(b"plain text").is_none());
        assert!(super::picture(&[&[0xff, 0xd8, 0xff][..], &vec![0; super::MAX_PICTURE]].concat()).is_none());
    }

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
}
