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

/// The most a body is read into memory: well above any answer or release bla handles.
const LIMIT: u64 = 512 * 1024 * 1024;

/// Where every agent of bla starts: its user agent, error statuses handed back with their body, and certificates
/// checked by the system (the Keychain on macOS, the Windows store, /etc/ssl/certs on Linux), so a certificate
/// authority the system trusts, such as an institute's own, works in bla too. Distributions such as Debian ship ureq
/// without a bundled list of authorities, on purpose.
pub fn config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(concat!("bla/", env!("CARGO_PKG_VERSION")))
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
    r.into_body().into_with_config().limit(LIMIT).read_to_string().map_err(|e| e.to_string())
}

pub fn bytes(r: Response) -> Result<Vec<u8>, String> {
    r.into_body().into_with_config().limit(LIMIT).read_to_vec().map_err(|e| e.to_string())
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
