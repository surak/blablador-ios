//! Reading what the model asked for, forgivingly: tool names it got slightly wrong, arguments in a code fence, and
//! calls written as text when the server's tool parser missed them.

use crate::tool::Tool;
use serde_json::Value;
use std::sync::Arc;

/// The tool a model meant: open models write `Read`, `functions.read`, `default_api:read` or Claude
/// Code's names (`str_replace`, `Bash`) as often as the exact one.
pub fn find_tool(tools: &[Arc<dyn Tool>], name: &str) -> Option<Arc<dyn Tool>> {
    let bare = bare_name(name);
    let exact = |n: &str| tools.iter().find(|t| t.name() == n).cloned();
    let folded = |n: &str| tools.iter().find(|t| t.name().eq_ignore_ascii_case(n)).cloned();
    let alias = alias(bare);
    exact(name).or_else(|| exact(bare)).or_else(|| folded(bare)).or_else(|| if alias.is_empty() { None } else { exact(alias) })
}

pub fn bare_name(name: &str) -> &str {
    name.trim().rsplit(['.', ':', '/']).next().unwrap_or(name).trim()
}

/// The name of the tool `find_tool` would run, for judging a call in the history without the tools at hand.
pub fn meant_tool(name: &str) -> String {
    let bare = bare_name(name);
    match alias(bare) {
        "" => bare.to_ascii_lowercase(),
        known => known.to_string(),
    }
}

fn alias(bare: &str) -> &'static str {
    match bare.to_ascii_lowercase().as_str() {
        "str_replace" | "str_replace_editor" | "multiedit" | "edit_file" | "replace" => "edit",
        "read_file" | "view" | "cat" | "open" => "read",
        "write_file" | "create_file" | "create" => "write",
        "shell" | "run" | "run_command" | "execute" | "terminal" | "exec" => "bash",
        "search" | "rg" | "ripgrep" | "search_files" | "grep_search" => "grep",
        "find" | "find_files" | "list_files" | "ls" => "glob",
        "todowrite" | "todo_write" | "todo" => "update_plan",
        "websearch" => "web_search",
        "webfetch" | "fetch" => "read_page",
        _ => "",
    }
}

/// Tool arguments as a JSON object, forgiving what open models get wrong: an empty string, a code
/// fence around the JSON, text after it, or the object sent as a JSON string.
pub fn parse_arguments(raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    let first_err = match serde_json::from_str::<Value>(text) {
        Ok(Value::String(inner)) => return parse_arguments(&inner),
        Ok(v @ Value::Object(_)) => return Ok(v),
        Ok(other) => return Err(format!("expected an object, got {other}")),
        Err(e) => e.to_string(),
    };
    let unfenced = text.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if let Some(start) = unfenced.find('{') {
        // The first complete object: anything the model wrote after it is dropped.
        let mut stream = serde_json::Deserializer::from_str(&unfenced[start..]).into_iter::<Value>();
        if let Some(Ok(v @ Value::Object(_))) = stream.next() {
            return Ok(v);
        }
    }
    Err(first_err)
}

/// Tool calls the model wrote as text, because the server's tool parser missed them: `<tool_call>` blocks holding
/// `{"name": …, "arguments": …}` (Hermes, Qwen) or `<function=name><parameter=key>value</parameter></function>`
/// (Qwen3-Coder). Only when every block is well formed and names a tool that `known` accepts; returns the calls and
/// the text without them. Anything less is left as text: a model explaining the format must not set off a call.
pub fn calls_in_text(text: &str, known: impl Fn(&str) -> bool) -> Option<(Vec<crate::llm::ToolCall>, String)> {
    const OPEN: &str = "<tool_call>";
    const CLOSE: &str = "</tool_call>";
    let mut calls = Vec::new();
    let mut rest = String::new();
    let mut left = text;
    while let Some(start) = left.find(OPEN) {
        rest.push_str(&left[..start]);
        let after = &left[start + OPEN.len()..];
        // The last block may lack its closing tag when the reply ends with it.
        let (inside, next) = match after.find(CLOSE) {
            Some(end) => (&after[..end], &after[end + CLOSE.len()..]),
            None => (after, ""),
        };
        let (name, arguments) = text_call(inside.trim())?;
        if !known(&name) {
            return None;
        }
        calls.push(crate::llm::ToolCall { id: format!("call_{}_{}", calls.len(), crate::util::random_hex(8)), name, arguments: arguments.to_string() });
        left = next;
    }
    rest.push_str(left);
    (!calls.is_empty()).then(|| (calls, rest.trim().to_string()))
}

/// One block's tool name and arguments, in either form.
fn text_call(block: &str) -> Option<(String, Value)> {
    if let Some(body) = block.strip_prefix("<function=") {
        let (name, mut body) = body.split_once('>')?;
        let mut arguments = serde_json::Map::new();
        while let Some(at) = body.find("<parameter=") {
            let (key, after) = body[at + "<parameter=".len()..].split_once('>')?;
            let end = after.find("</parameter>")?;
            let raw = after[..end].strip_prefix('\n').unwrap_or(&after[..end]);
            let raw = raw.strip_suffix('\n').unwrap_or(raw);
            // Numbers, flags, lists and objects come as their JSON text; everything else is a string.
            let value = match serde_json::from_str::<Value>(raw.trim()) {
                Ok(v) if !v.is_string() && !v.is_null() => v,
                _ => Value::from(raw),
            };
            arguments.insert(key.trim().to_string(), value);
            body = &after[end + "</parameter>".len()..];
        }
        return Some((name.trim().to_string(), Value::Object(arguments)));
    }
    let v = parse_arguments(block).ok()?;
    let name = v["name"].as_str()?.trim().to_string();
    let arguments = match &v["arguments"] {
        Value::String(s) => parse_arguments(s).ok()?,
        Value::Null => Value::Object(Default::default()),
        o @ Value::Object(_) => o.clone(),
        _ => return None,
    };
    Some((name, arguments))
}
