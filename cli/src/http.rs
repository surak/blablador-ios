//! HTTP for bla, on ureq 3, in the shapes the rest of bla relies on: an error status comes back with its body (ureq 3
//! drops it unless asked not to, and the services put their explanation there), and a body is read without ureq 3's
//! 10 MB cap (a bla release is bigger than that).

use std::time::Duration;

pub type Response = ureq::http::Response<ureq::Body>;

/// What a request can end in besides a 2xx answer.
pub enum Failure {
    /// The server answered with an error status; its body is still there to read.
    Status(u16, Response),
    /// No answer: DNS, connection, TLS, a timeout.
    Transport(ureq::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Status(code, _) => write!(f, "HTTP {code}"),
            Failure::Transport(e) => write!(f, "{e}"),
        }
    }
}

/// The most a body is read into memory: well above any API, MCP or Telegram answer bla handles.
const LIMIT: u64 = 32 * 1024 * 1024;

/// Where every agent of bla starts: its user agent, error statuses handed back with their body, and certificates
/// checked by the system (the Keychain on macOS, the Windows store, /etc/ssl/certs on Linux), so a certificate
/// authority the system trusts, such as an institute's own, works in bla too. Distributions such as Debian ship ureq
/// without a bundled list of authorities, on purpose.
pub fn config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        // Who is asking, for the service's usage counts: app, version and platform, never the person.
        .user_agent(format!("bla/{} ({})", env!("CARGO_PKG_VERSION"), blablador_models::platform::describe()))
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
}

/// An agent for bla. `read` is how long the connection may stay silent, per read, before it counts as dead; it
/// restarts with every read, so a long answer that keeps streaming is never cut.
pub fn agent(connect: Duration, read: Option<Duration>) -> ureq::Agent {
    config().timeout_connect(Some(connect)).timeout_per_read(read).build().into()
}

/// A 2xx answer, or why not.
pub fn check(result: Result<Response, ureq::Error>) -> Result<Response, Failure> {
    match result {
        Ok(r) if r.status().is_success() => Ok(r),
        Ok(r) => Err(Failure::Status(r.status().as_u16(), r)),
        Err(e) => Err(Failure::Transport(e)),
    }
}

pub fn text(r: Response) -> Result<String, String> {
    r.into_body().into_with_config().limit(LIMIT).read_to_string().map_err(|e| too_large(e))
}

pub fn bytes(r: Response) -> Result<Vec<u8>, String> {
    r.into_body().into_with_config().limit(LIMIT).read_to_vec().map_err(|e| too_large(e))
}

/// A read that passed the limit says so: ureq words it as an I/O error.
fn too_large(e: ureq::Error) -> String {
    let said = e.to_string();
    if said.to_ascii_lowercase().contains("limit") || said.contains("over 32") || said.contains("too large") {
        "The answer is over 32 MB and was not read.".to_string()
    } else {
        said
    }
}

pub fn json<T: serde::de::DeserializeOwned>(r: Response) -> Result<T, String> {
    serde_json::from_str(&text(r)?).map_err(|e| e.to_string())
}

/// The body as a stream, for answers that arrive a piece at a time.
pub fn reader(r: Response) -> impl std::io::Read {
    r.into_body().into_reader()
}

pub fn header(r: &Response, name: &str) -> Option<String> {
    r.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn body_over_the_limit_is_refused() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                let _ = reader.read_line(&mut head);
                while reader.read_line(&mut head).is_ok_and(|n| n > 2) {}
                if write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", LIMIT + 1).is_err() {
                    return;
                }
                let block = vec![b'a'; 64 * 1024];
                let mut left = LIMIT + 1;
                while left > 0 {
                    let n = left.min(block.len() as u64) as usize;
                    if stream.write_all(&block[..n]).is_err() {
                        return;
                    }
                    left -= n as u64;
                }
            }
        });
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let answer = agent.get(&format!("http://{address}/")).call().unwrap();
        let refused = text(answer).unwrap_err();
        assert!(refused.contains("over 32 MB"), "{refused}");
    }
}
