//! The key hand-off with the Blablador Token Generator, modelled on the OAuth device flow (RFC 8628): the app starts
//! a request, the user approves it in the browser with one click, and the app collects the key by polling.
//!
//! Only the requests and the answers live here; each program sends them with its own HTTP client (reqwest in the
//! desktop app, ureq in bla), so this crate stays free of a network dependency. The Swift apps have the same in
//! `KeyHandoff.swift`, Android in `data/KeyHandoff.kt`.

use serde_json::{json, Value};

/// `POST` here to start a request.
pub fn start_url() -> String {
    format!("{}/api/v1/key-requests", crate::TOKEN_GENERATOR)
}

/// `POST` here, at most every `interval` seconds, to collect the key.
pub fn poll_url() -> String {
    format!("{}/api/v1/key-requests/poll", crate::TOKEN_GENERATOR)
}

/// The body that starts a request: name, "API key for <name>, made <date>", the lifetime, and for phones the link
/// the approval page's "Back to the app" button opens.
pub fn start_body(name: &str, date: &str, days: u32, return_url: Option<&str>) -> String {
    let mut body = json!({"name": name, "description": crate::token_description(name, date), "days": days});
    if let Some(url) = return_url {
        body["return_url"] = json!(url);
    }
    body.to_string()
}

/// The body of a poll.
pub fn poll_body(request_id: &str) -> String {
    json!({"request_id": request_id}).to_string()
}

/// A request the token generator accepted.
#[derive(Debug, Clone, PartialEq)]
pub struct Started {
    /// The app's secret for polling; never shown.
    pub request_id: String,
    /// XXXX-XXXX, shown in the app and on the approval page so the user can check they match.
    pub user_code: String,
    pub approve_url: String,
    pub expires_in: u64,
    /// Seconds between polls, at least 1.
    pub interval: u64,
}

/// The answer to a start: `Some` for a 200/201 with everything in it. `None` means the token generator does not
/// know the hand-off (404/405 from an older one) or could not be reached — the caller opens the prefilled form.
pub fn parse_started(status: u16, body: &str) -> Option<Started> {
    if !(200..300).contains(&status) {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    let text = |k: &str| v.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let approve_url = text("approve_url")?;
    if !approve_url.starts_with("https://") && !approve_url.starts_with("http://") {
        return None;
    }
    Some(Started {
        request_id: text("request_id")?,
        user_code: format_user_code(&text("user_code")?),
        approve_url,
        expires_in: v.get("expires_in").and_then(Value::as_u64).unwrap_or(600),
        interval: v.get("interval").and_then(Value::as_u64).unwrap_or(2).clamp(1, 60),
    })
}

/// A user code as XXXX-XXXX: upper case, the dash put back where it belongs.
pub fn format_user_code(code: &str) -> String {
    let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect();
    if clean.len() == 8 {
        format!("{}-{}", &clean[..4], &clean[4..])
    } else {
        clean
    }
}

/// What a poll said.
#[derive(Debug, Clone, PartialEq)]
pub enum Poll {
    Pending,
    Approved { token: String, name: String, expires_at: String },
    Denied,
    /// Also a request already collected, or unknown.
    Expired,
    /// 429: polled too fast; wait longer.
    SlowDown,
    /// Anything else (a 5xx, a broken answer, no network): try again at the next interval.
    Failed(String),
}

/// Reads a poll's status and body.
pub fn parse_poll(status: u16, body: &str) -> Poll {
    if status == 429 {
        return Poll::SlowDown;
    }
    if status != 200 {
        return Poll::Failed(format!("HTTP {status}"));
    }
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Poll::Failed("not JSON".into()) };
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    match text("status").as_str() {
        "pending" => Poll::Pending,
        "denied" => Poll::Denied,
        "expired" => Poll::Expired,
        "approved" => {
            let token = text("token");
            if token.is_empty() {
                Poll::Failed("approved without a key".into())
            } else {
                Poll::Approved { token, name: text("name"), expires_at: text("expires_at") }
            }
        }
        other => Poll::Failed(format!("unknown status {other:?}")),
    }
}

/// Seconds to wait after a poll: the interval, doubled (up to a minute) after a 429, which also becomes the new
/// interval so the app keeps the slower pace.
pub fn next_interval(interval: u64, answer: &Poll) -> u64 {
    match answer {
        Poll::SlowDown => (interval.max(1) * 2).min(60),
        _ => interval.max(1),
    }
}

/// True once the answer settles the request (the waiting ends).
pub fn is_final(answer: &Poll) -> bool {
    matches!(answer, Poll::Approved { .. } | Poll::Denied | Poll::Expired)
}

/// What the waiting screen says after a final answer that brought no key.
pub fn final_message(answer: &Poll) -> Option<&'static str> {
    match answer {
        Poll::Denied => Some("The request was denied in the browser."),
        Poll::Expired => Some("The request expired before it was approved."),
        _ => None,
    }
}

fn with_device(prefix: &str, device: Option<&str>, joiner: &str, close: &str) -> String {
    match device.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("{prefix}{joiner}{d}{close}"),
        None => prefix.to_string(),
    }
}

/// The desktop app's key name: "Blablador desktop (<OS>, <hostname>)".
pub fn desktop_key_name(os: &str, host: Option<&str>) -> String {
    let os = match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    with_device(&format!("Blablador desktop ({os}"), host, ", ", "") + ")"
}

/// bla's key name: "bla (command line) on <hostname>".
pub fn cli_key_name(host: Option<&str>) -> String {
    with_device("bla (command line)", host, " on ", "")
}

/// The machine's name as its owner knows it: on a Mac the computer's name from Sharing settings ("Anna's MacBook
/// Air"), elsewhere the hostname without its network domain. A full hostname is often what a VPN or DHCP handed out
/// ("pool-252-52.vpn.example.de"), which nobody recognises in a token list.
pub fn hostname() -> Option<String> {
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    };
    if cfg!(target_os = "macos") {
        if let Some(name) = run("scutil", &["--get", "ComputerName"]) {
            return Some(name);
        }
    }
    let from_env = std::env::var("COMPUTERNAME").ok().or_else(|| std::env::var("HOSTNAME").ok());
    run("hostname", &[]).or(from_env).map(|h| short_host(&h)).filter(|h| !h.is_empty())
}

/// "pool-252-52.vpn.example.de" → "pool-252-52": the name before the first dot.
pub fn short_host(host: &str) -> String {
    host.trim().split('.').next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_loses_its_domain() {
        assert_eq!(short_host("pool-252-52.vpn.kfa-juelich.de\n"), "pool-252-52");
        assert_eq!(short_host("raspberrypi"), "raspberrypi");
    }

    #[test]
    fn start_body_carries_name_description_days_and_return_url() {
        let v: Value = serde_json::from_str(&start_body("Blablador for Android (Pixel 8)", "2026-12-01", 365, Some("blablador://key"))).unwrap();
        assert_eq!(v["name"], "Blablador for Android (Pixel 8)");
        assert_eq!(v["description"], "API key for Blablador for Android (Pixel 8), made 2026-12-01");
        assert_eq!(v["days"], 365);
        assert_eq!(v["return_url"], "blablador://key");
        let v: Value = serde_json::from_str(&start_body("x", "2026-12-01", 365, None)).unwrap();
        assert!(v.get("return_url").is_none());
        assert_eq!(poll_body("abc"), r#"{"request_id":"abc"}"#);
        assert_eq!(start_url(), "https://token.blablador.fz-juelich.de/api/v1/key-requests");
        assert_eq!(poll_url(), "https://token.blablador.fz-juelich.de/api/v1/key-requests/poll");
    }

    #[test]
    fn reads_a_started_request() {
        let body = r#"{"request_id":"r-123","user_code":"wdjbmjht","approve_url":"https://token.blablador.fz-juelich.de/key-requests/WDJB-MJHT","expires_in":600,"interval":2}"#;
        let s = parse_started(201, body).unwrap();
        assert_eq!(s.user_code, "WDJB-MJHT");
        assert_eq!(s.request_id, "r-123");
        assert_eq!(s.interval, 2);
        assert_eq!(s.expires_in, 600);
        // An older token generator, or a broken answer: fall back to the prefilled form.
        assert_eq!(parse_started(404, "Not Found"), None);
        assert_eq!(parse_started(405, ""), None);
        assert_eq!(parse_started(201, "{}"), None);
        assert_eq!(parse_started(201, r#"{"request_id":"r","user_code":"A","approve_url":"javascript:x"}"#), None);
    }

    #[test]
    fn user_codes_are_shown_as_two_groups() {
        assert_eq!(format_user_code("WDJB-MJHT"), "WDJB-MJHT");
        assert_eq!(format_user_code("wdjbmjht"), "WDJB-MJHT");
        assert_eq!(format_user_code("ABC"), "ABC");
    }

    #[test]
    fn reads_poll_answers() {
        assert_eq!(parse_poll(200, r#"{"status":"pending"}"#), Poll::Pending);
        assert_eq!(parse_poll(200, r#"{"status":"denied"}"#), Poll::Denied);
        assert_eq!(parse_poll(200, r#"{"status":"expired"}"#), Poll::Expired);
        assert_eq!(parse_poll(429, ""), Poll::SlowDown);
        assert_eq!(
            parse_poll(200, r#"{"status":"approved","token":"blablador-abc","name":"n","expires_at":"2027-12-01T00:00:00+00:00"}"#),
            Poll::Approved { token: "blablador-abc".into(), name: "n".into(), expires_at: "2027-12-01T00:00:00+00:00".into() }
        );
        assert!(matches!(parse_poll(200, r#"{"status":"approved"}"#), Poll::Failed(_)));
        assert!(matches!(parse_poll(502, ""), Poll::Failed(_)));
        assert!(matches!(parse_poll(200, "<html>"), Poll::Failed(_)));
    }

    #[test]
    fn the_waiting_slows_down_on_429_and_ends_on_a_final_answer() {
        assert_eq!(next_interval(2, &Poll::Pending), 2);
        assert_eq!(next_interval(2, &Poll::SlowDown), 4);
        assert_eq!(next_interval(40, &Poll::SlowDown), 60);
        assert_eq!(next_interval(0, &Poll::Failed("x".into())), 1);
        assert!(!is_final(&Poll::Pending) && !is_final(&Poll::SlowDown) && !is_final(&Poll::Failed("x".into())));
        assert!(is_final(&Poll::Denied) && is_final(&Poll::Expired));
        assert!(final_message(&Poll::Denied).is_some() && final_message(&Poll::Pending).is_none());
    }

    #[test]
    fn names_carry_the_device() {
        assert_eq!(desktop_key_name("linux", Some("raspberrypi\n")), "Blablador desktop (Linux, raspberrypi)");
        assert_eq!(desktop_key_name("windows", None), "Blablador desktop (Windows)");
        assert_eq!(cli_key_name(Some("lab-mac")), "bla (command line) on lab-mac");
        assert_eq!(cli_key_name(Some("  ")), "bla (command line)");
    }
}
