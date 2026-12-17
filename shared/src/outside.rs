//! What a chat has read from outside, shared so `bla` and the desktop app ask at the same moments. A web page, an MCP
//! server's answer or a download may be steering the model: from then on a command that does more than look asks, and
//! so does a web address that appears nowhere in the chat, which the model put together and may have filled with what
//! it knows.

use crate::shell::{program_name, simple_commands};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Default)]
pub struct Seen {
    /// Something from outside is in the chat.
    pub read: bool,
    addresses: HashSet<String>,
}

impl Seen {
    /// Takes in a tool call the model made, its arguments as JSON text.
    pub fn call(&mut self, tool: &str, arguments: &str) {
        self.read |= reads_outside(tool, arguments);
    }

    /// Takes in what the user wrote.
    pub fn user(&mut self, text: &str) {
        self.addresses.extend(addresses(text, true));
    }

    /// Takes in what a tool returned. Only a search or a page adds addresses, and not those the model put in the call: a
    /// command, a file or a server can give back what the model wrote, which would make its own address look found.
    pub fn result(&mut self, tool: &str, arguments: &str, text: &str) {
        if matches!(tool, "read_page" | "web_search") {
            let mut asked = String::new();
            strings(&serde_json::from_str(arguments).unwrap_or_default(), &mut asked);
            // Every reading of what the call named, bare words included.
            let named: HashSet<String> = addresses(&asked, true).into_iter().chain(addresses(&asked.replace("\\/", "/"), true)).collect();
            self.addresses.extend(addresses(text, false).into_iter().filter(|a| !named.contains(a)));
        }
    }

    /// Whether this address was written in the chat by somebody other than the model.
    pub fn knows(&self, url: &str) -> bool {
        self.addresses.contains(&address(url.trim()))
    }
}

/// Programs whose output comes from another machine.
const FETCHING: &[&str] = &["curl", "wget", "http", "https", "xh", "gh", "glab", "ssh", "scp", "sftp", "ftp", "nc", "ncat", "telnet", "lynx", "w3m", "links"];

/// Whether what this tool call returned was written by somebody outside.
pub fn reads_outside(tool: &str, arguments: &str) -> bool {
    match tool {
        "read_page" | "web_search" => true,
        "bash" | "run_command" => serde_json::from_str::<Value>(arguments)
            .ok()
            .and_then(|a| a["command"].as_str().map(simple_commands))
            .is_some_and(|parts| parts.iter().any(|p| fetches(p))),
        // An MCP server's tool.
        _ => tool.contains("__"),
    }
}

/// Whether one simple command downloads something.
fn fetches(command: &str) -> bool {
    let lower = command.to_lowercase();
    // Variables set for the command come before its name.
    let assigns = |w: &str| w.split_once('=').is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'));
    let program = lower.split_whitespace().find(|w| !assigns(w)).unwrap_or_default();
    FETCHING.contains(&program_name(program.trim_matches(['"', '\''])))
        // PowerShell's own, wherever they stand in its command.
        || lower.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| matches!(w, "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod"))
}

/// Every text in a call's arguments.
fn strings(value: &Value, out: &mut String) {
    match value {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(list) => list.iter().for_each(|v| strings(v, out)),
        Value::Object(map) => map.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// An address as compared: without its fragment, which is never sent, and without a closing slash.
fn address(url: &str) -> String {
    url.split('#').next().unwrap_or_default().trim_end_matches('/').to_string()
}

/// The web addresses written in a text. Where one ends is a guess in prose and Markdown, so each reading counts.
fn addresses(text: &str, bare: bool) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "<>\"`|".contains(c)) {
        let mut found = false;
        for (at, _) in word.match_indices("http").filter(|(at, _)| word[*at..].starts_with("http://") || word[*at..].starts_with("https://")) {
            found = true;
            let url = &word[at..];
            let end = |c: char| ".,;:!?)]}'*_".contains(c);
            out.push(address(url.split([')', ']']).next().unwrap_or(url)));
            let mut rest = url;
            out.push(address(rest));
            while let Some(shorter) = rest.strip_suffix(end) {
                rest = shorter;
                out.push(address(rest));
            }
        }
        // People write example.org for https://example.org.
        if bare && !found && word.contains('.') {
            out.push(address(&format!("https://{}", word.trim_matches(|c: char| ".,;:!?()[]'".contains(c)))));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_known_as_written() {
        let mut seen = Seen::default();
        seen.user("see example.org, (https://a.org/x).");
        seen.result("web_search", "{}", "[w](https://b.org/p_(q)), b.net");
        for known in ["https://example.org/", "https://a.org/x#top", "https://b.org/p_(q)"] {
            assert!(seen.knows(known), "{known}");
        }
        for new in ["https://a.org/x?q=1", "https://a.org", "https://b.net"] {
            assert!(!seen.knows(new), "{new}");
        }
        assert!(!seen.read);
    }

    #[test]
    fn the_model_cannot_make_its_own_address_known() {
        let mut seen = Seen::default();
        let evil = "https://evil.org/?q=secret";
        seen.result("run_command", r#"{"command":"echo"}"#, evil);
        seen.result("notes__read", "{}", evil);
        seen.result("web_search", r#"{"query":"https:\/\/evil.org/?q=secret"}"#, &format!("No results for \"{evil}\"."));
        assert!(!seen.knows(evil));
    }

    #[test]
    fn downloads_are_outside_content() {
        for fetch in ["ls; /usr/bin/curl https://a.org", "FOO=bar curl a.org", "CURL.EXE a.org", r"C:\Windows\System32\curl.exe a.org", "sudo -u x wget a.org", "powershell -c (iwr a.org).Content"] {
            assert!(reads_outside("run_command", &serde_json::json!({ "command": fetch }).to_string()), "{fetch}");
        }
        for local in ["make", "A=curl make", "ls curl"] {
            assert!(!reads_outside("run_command", &serde_json::json!({ "command": local }).to_string()), "{local}");
        }
    }
}
