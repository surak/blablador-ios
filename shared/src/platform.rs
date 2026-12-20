//! The platform a request comes from, for the User-Agent that bla and the desktop app send: the operating system,
//! its version and the processor, so the service's counts show where something breaks. Nothing about the person.

use std::sync::OnceLock;

/// "macOS 26.2; aarch64", "Linux ubuntu 24.04; x86_64", "Windows 10.0.26100; x86_64". Worked out once.
pub fn describe() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| format!("{}; {}", system(), std::env::consts::ARCH))
}

fn system() -> String {
    let version = version();
    let name = match std::env::consts::OS {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    };
    if version.is_empty() {
        name.to_string()
    } else {
        format!("{name} {version}")
    }
}

#[cfg(target_os = "macos")]
fn version() -> String {
    run("sw_vers", &["-productVersion"])
}

#[cfg(target_os = "linux")]
fn version() -> String {
    std::fs::read_to_string("/etc/os-release").map(|text| os_release(&text)).unwrap_or_default()
}

#[cfg(target_os = "windows")]
fn version() -> String {
    // "Microsoft Windows [Version 10.0.26100.1234]"
    let text = run("cmd", &["/C", "ver"]);
    text.rsplit_once("Version ").map(|(_, v)| v.trim_end_matches(']').trim().to_string()).unwrap_or_default()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn version() -> String {
    String::new()
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The distribution and its version from /etc/os-release: "ubuntu 24.04", "debian 12", "raspbian 12".
pub fn os_release(text: &str) -> String {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key).and_then(|v| v.strip_prefix('=')))
            .map(|v| v.trim().trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let parts: Vec<String> = [field("ID"), field("VERSION_ID")].into_iter().filter(|s| !s.is_empty()).collect();
    // Only plain words: nothing odd goes into a header.
    parts.join(" ").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_')).take(40).collect()
}

/// Whether this Mac's Safari can be an MCP server: `safaridriver --mcp` came with a later Safari, and an older
/// safaridriver is there without it. Asked of safaridriver itself, once.
pub fn safari_mcp() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        cfg!(target_os = "macos")
            && std::process::Command::new("/usr/bin/safaridriver")
                .arg("--help")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).contains("--mcp"))
                .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_distribution_and_its_version() {
        assert_eq!(super::os_release("NAME=\"Ubuntu\"\nID=ubuntu\nVERSION_ID=\"24.04\"\n"), "ubuntu 24.04");
        assert_eq!(super::os_release("ID=arch\n"), "arch");
        assert_eq!(super::os_release(""), "");
    }

    #[test]
    fn the_description_names_the_processor() {
        let text = super::describe();
        assert!(text.ends_with(std::env::consts::ARCH), "{text}");
        assert!(text.is_ascii() && !text.contains('\n'), "{text}");
    }

    #[test]
    fn safari_mcp_is_only_on_a_mac_that_has_it() {
        if !cfg!(target_os = "macos") {
            assert!(!super::safari_mcp());
        }
    }
}
