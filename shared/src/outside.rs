//! What a chat has read from outside, shared so `bla` and the desktop app ask at the same moments. A web page, an MCP
//! server's answer or a download may be steering the model: from then on a command that does more than look asks, and
//! so does a web address that appears nowhere in the chat, which the model put together and may have filled with what
//! it knows.

use crate::shell::simple_commands;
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

    /// Takes in what the user wrote or a tool returned. Never what the model wrote: it could launder an address.
    pub fn text(&mut self, text: &str, from_user: bool) {
        self.addresses.extend(addresses(text, from_user));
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
            .is_some_and(|parts| parts.iter().any(|p| p.split_whitespace().next().and_then(|w| w.rsplit('/').next()).is_some_and(|w| FETCHING.contains(&w)))),
        // An MCP server's tool.
        _ => tool.contains("__"),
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
        seen.text("see example.org, (https://a.org/x).", true);
        seen.text("[w](https://b.org/p_(q)), b.net", false);
        for known in ["https://example.org/", "https://a.org/x#top", "https://b.org/p_(q)"] {
            assert!(seen.knows(known), "{known}");
        }
        for new in ["https://a.org/x?q=1", "https://a.org", "https://b.net"] {
            assert!(!seen.knows(new), "{new}");
        }
        assert!(!seen.read);
        seen.call("run_command", r#"{"command":"ls; /usr/bin/curl https://a.org"}"#);
        assert!(seen.read);
    }
}
