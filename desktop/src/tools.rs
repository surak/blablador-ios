//! Tools the model can call: web search and page reading, memory, earlier chats and shell commands.

use crate::extract;
use crate::model::{words, Conversation};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

const SEARCH_URL: &str = "https://search.blablador.fz-juelich.de/search";
const MAX_RESULTS: usize = 6;
/// Characters of page text handed to the model.
const MAX_PAGE: usize = 24_000;
const MAX_COMMAND_OUTPUT: usize = 20_000;
/// The most of a page or PDF read into memory.
const MAX_PAGE_BYTES: usize = 10_000_000;

/// The response body, streamed and stopped at `MAX_PAGE_BYTES`: a huge page is never held whole in memory.
async fn read_limited(mut response: reqwest::Response) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > MAX_PAGE_BYTES as u64) {
        return Err(anyhow!("The page is over 10 MB."));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > MAX_PAGE_BYTES {
            return Err(anyhow!("The page is over 10 MB."));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn function(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": { "name": name, "description": description, "parameters": { "type": "object", "properties": properties, "required": required } }
    })
}

pub fn web_search_tool() -> Value {
    function(
        "web_search",
        "Search the web for current information, news, facts or anything you are unsure about. Returns titles, URLs and snippets.",
        json!({
            "query": { "type": "string", "description": "The search query. Use specific keywords, not dates." },
            "category": { "type": "string", "enum": ["general", "news", "science", "it"], "description": "Use news for current events and headlines, science for papers, it for programming. Defaults to general." },
            "time_range": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "Only return results from this period, e.g. day for today's news." }
        }),
        &["query"],
    )
}

pub fn read_page_tool() -> Value {
    function(
        "read_page",
        "Read the text of a web page or online PDF. Use it for links the user gives you and to read search results in full when the snippet is not enough.",
        json!({ "url": { "type": "string", "description": "The full http(s) address." } }),
        &["url"],
    )
}

pub const WEB_PROMPT: &str = " You can use the web_search tool for current or uncertain information, and read_page to read a link the user gives you or a search result in full. Cite sources inline as [1], [2] matching the search results. When asked about a person, place or thing you don't know well, search the web first instead of saying you don't know.";

pub fn generate_image_tool() -> Value {
    function(
        "generate_image",
        "Create a new image from a text description. Use when the user asks to draw, create, generate or imagine a picture.",
        json!({ "prompt": { "type": "string", "description": "Detailed description of the image, in English." } }),
        &["prompt"],
    )
}

pub const IMAGE_PROMPT: &str = " When the user asks you to draw, create or imagine a picture, call generate_image; the picture is shown with your answer.";

pub fn remember_tool() -> Value {
    function(
        "remember",
        "Save a lasting fact about the user to long-term memory, available in future chats.",
        json!({ "fact": { "type": "string", "description": "One short fact in the third person, e.g. \"Works as a chemist in Jülich.\"" } }),
        &["fact"],
    )
}

pub fn forget_tool() -> Value {
    function(
        "forget",
        "Delete a memory that is wrong or that the user wants forgotten.",
        json!({ "number": { "type": "integer", "description": "The memory's number in the list of what you remember." } }),
        &["number"],
    )
}

pub fn search_chats_tool() -> Value {
    function(
        "search_chats",
        "Search the user's earlier chats in this app, e.g. when they refer to something discussed before (\"what did we say about…\", \"like last time\").",
        json!({ "query": { "type": "string", "description": "Keywords to look for." } }),
        &["query"],
    )
}

pub fn run_command_tool() -> Value {
    let shell = if cfg!(windows) { "cmd.exe" } else { "sh" };
    function(
        "run_command",
        &format!("Run a shell command ({shell}) in the user's chosen folder and get its output. The user is asked before some commands, such as ones that can't be undone."),
        json!({ "command": { "type": "string", "description": "The command line to run." } }),
        &["command"],
    )
}

pub async fn web_search(arguments: &Value) -> Result<String> {
    let query = arguments["query"].as_str().unwrap_or_default();
    let mut parameters = vec![("q", query.to_string()), ("format", "json".into())];
    if let Some(category) = arguments["category"].as_str().filter(|c| ["general", "news", "science", "it"].contains(c)) {
        parameters.push(("categories", category.into()));
    }
    if let Some(range) = arguments["time_range"].as_str().filter(|r| ["day", "week", "month", "year"].contains(r)) {
        parameters.push(("time_range", range.into()));
    }
    let response = reqwest::Client::new().get(SEARCH_URL).query(&parameters).timeout(Duration::from_secs(30)).send().await?;
    if !response.status().is_success() {
        return Err(anyhow!("Web search failed ({}).", response.status()));
    }
    let value: Value = response.json().await?;
    let results: Vec<String> = value["results"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_RESULTS)
        .enumerate()
        .map(|(i, r)| format!("[{}] {}\nURL: {}\n{}", i + 1, r["title"].as_str().unwrap_or(""), r["url"].as_str().unwrap_or(""), r["content"].as_str().unwrap_or("")))
        .collect();
    Ok(if results.is_empty() { format!("No results for \"{query}\".") } else { results.join("\n\n") })
}

/// Refuses local addresses, so a page or prompt can't make the app read from the user's own network. Only https:
/// plain http can be changed on the way.
pub fn is_public(url: &url::Url) -> bool {
    url.scheme() == "https" && url.host_str().is_some_and(blablador_models::public_net::is_public_host)
}

/// Looks a name up once and hands the connection only public addresses, so a name that answers differently the
/// second time (DNS rebinding) can't lead to the user's own network after the check.
struct PublicResolver;

impl reqwest::dns::Resolve for PublicResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found: Vec<std::net::SocketAddr> = tokio::task::spawn_blocking(move || std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), 0)).map(Iterator::collect))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)??;
            if found.is_empty() || found.iter().any(|a| !blablador_models::public_net::is_public_ip(a.ip())) {
                return Err("this name points to a local or private address; only public web pages can be read".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// The client for pages: every redirect checked before it is followed, every name looked up by [PublicResolver], and
/// no proxy, which would look names up itself.
fn page_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 8 || !is_public(attempt.url()) { attempt.stop() } else { attempt.follow() }
        }))
        .dns_resolver(std::sync::Arc::new(PublicResolver))
        .no_proxy()
        .user_agent("Mozilla/5.0 (compatible; Blablador)")
        .timeout(Duration::from_secs(30))
        .build()?)
}

pub async fn read_page(arguments: &Value) -> Result<String> {
    let address = arguments["url"].as_str().unwrap_or_default().trim();
    let mut url = url::Url::parse(address).map_err(|_| anyhow!("Only public http(s) pages can be read."))?;
    if url.scheme() == "http" {
        let _ = url.set_scheme("https");
    }
    if !is_public(&url) {
        return Err(anyhow!("Only public http(s) pages can be read."));
    }
    let response = page_client()?.get(url).header("Accept", "text/html,application/xhtml+xml,application/pdf,text/plain;q=0.9,*/*;q=0.5").send().await?;
    let final_url = response.url().clone();
    if !response.status().is_success() {
        return Err(anyhow!("The page could not be loaded ({}).", response.status()));
    }
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    let bytes = read_limited(response).await?;
    let cut = |text: String| text.chars().take(MAX_PAGE).collect::<String>();
    if kind.contains("application/pdf") || bytes.starts_with(b"%PDF") {
        return Ok(format!("{final_url}\n\n{}", cut(extract::pdf_text(&bytes)?)));
    }
    if !(kind.is_empty() || kind.starts_with("text/") || kind.contains("html") || kind.contains("xml") || kind.contains("json")) {
        return Err(anyhow!("This link is not a web page or PDF ({kind})."));
    }
    let html = String::from_utf8_lossy(&bytes[..bytes.len().min(3_000_000)]).into_owned();
    if !kind.contains("html") && !html.to_lowercase().contains("<html") {
        return Ok(format!("{final_url}\n\n{}", cut(html)));
    }
    let title = page_title(&html).unwrap_or_else(|| final_url.to_string());
    Ok(format!("{title}\n{final_url}\n\n{}", cut(readable_text(&html))))
}

fn page_title(html: &str) -> Option<String> {
    let title = regex::Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap().captures(html)?[1].to_string();
    let title = decode_entities(&regex::Regex::new(r"<[^>]+>").unwrap().replace_all(&title, "")).trim().to_string();
    (!title.is_empty()).then_some(title)
}

/// The page's main text, without scripts, menus and footers; headings, list items and paragraphs on their own lines.
pub fn readable_text(html: &str) -> String {
    let re = |pattern: &str| regex::Regex::new(pattern).unwrap();
    let mut body = html.to_string();
    for tag in ["article", "main"] {
        if let Some(found) = re(&format!(r"(?is)<{tag}[\s>].*</{tag}>")).find(html) {
            if found.as_str().len() > 500 {
                body = found.as_str().to_string();
                break;
            }
        }
    }
    // The regex crate has no backreferences, so each tag is removed with its own pattern.
    for tag in ["script", "style", "noscript", "svg", "nav", "footer", "header", "aside", "form", "template", "iframe"] {
        body = re(&format!(r"(?is)<{tag}[\s>].*?</{tag}>")).replace_all(&body, " ").into_owned();
    }
    for (pattern, replacement) in [
        (r"(?s)<!--.*?-->", " "),
        (r"(?i)<h[1-6][^>]*>", "\n\n## "),
        (r"(?i)<li[^>]*>", "\n- "),
        (r"(?i)<(br|/p|/div|/h[1-6]|/tr|/li|/section|/table|p|div|tr)(\s[^>]*)?/?>", "\n"),
        (r"(?i)<(td|th)[^>]*>", " | "),
        (r"<[^>]+>", ""),
    ] {
        body = re(pattern).replace_all(&body, replacement).into_owned();
    }
    let body = decode_entities(&body);
    let spaces = re(r"[ \t\u{00A0}]+");
    let mut lines: Vec<String> = Vec::new();
    for line in body.lines().map(|l| spaces.replace_all(l, " ").trim().to_string()) {
        if line.is_empty() && lines.last().map_or(true, |l| l.is_empty()) {
            continue;
        }
        // A list marker whose text ended up on a later line: join them.
        if !line.is_empty() {
            if let Some(last) = lines.len().checked_sub(1) {
                let previous = if lines[last].is_empty() && last > 0 { last - 1 } else { last };
                if lines[previous] == "-" || lines[previous] == "##" {
                    lines[previous] = format!("{} {line}", lines[previous]);
                    lines.truncate(previous + 1);
                    continue;
                }
            }
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

fn decode_entities(text: &str) -> String {
    let mut text = text.to_string();
    for (entity, character) in [
        ("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"),
        ("&mdash;", "—"), ("&ndash;", "–"), ("&hellip;", "…"), ("&rsquo;", "’"), ("&lsquo;", "‘"), ("&rdquo;", "”"), ("&ldquo;", "“"),
    ] {
        text = text.replace(entity, character);
    }
    let numeric = regex::Regex::new(r"&#(x?)([0-9a-fA-F]+);").unwrap();
    let text = numeric.replace_all(&text, |c: &regex::Captures| {
        let radix = if &c[1] == "x" { 16 } else { 10 };
        u32::from_str_radix(&c[2], radix).ok().and_then(char::from_u32).map(String::from).unwrap_or_else(|| c[0].to_string())
    });
    text.replace("&amp;", "&")
}

/// Passages of earlier chats that share words with the query.
pub fn search_chats(query: &str, chats: &[Conversation]) -> String {
    let asked = words(query);
    let mut hits: Vec<(usize, String)> = Vec::new();
    for chat in chats {
        for message in &chat.messages {
            let score = words(&message.content).intersection(&asked).count();
            if score > 0 {
                let excerpt: String = message.content.chars().take(600).collect();
                hits.push((score, format!("Chat \"{}\" ({}):\n{excerpt}", chat.title, chat.updated.format("%Y-%m-%d"))));
            }
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    if hits.is_empty() {
        return format!("No earlier chats mention \"{query}\".");
    }
    hits.into_iter().take(MAX_RESULTS).map(|(_, text)| text).collect::<Vec<_>>().join("\n\n")
}

/// Runs a command in `folder` with a two-minute limit; output and exit status go back to the model.
pub async fn run_command(command: &str, folder: &Path) -> Result<String> {
    let mut process = if cfg!(windows) {
        let mut p = tokio::process::Command::new("cmd");
        p.arg("/C").arg(command);
        p
    } else {
        let mut p = tokio::process::Command::new("sh");
        p.arg("-lc").arg(command);
        p
    };
    process.current_dir(folder).stdin(std::process::Stdio::null()).kill_on_drop(true);
    // The key and bot tokens never reach a command the model runs.
    for name in SECRET_ENV {
        process.env_remove(name);
    }
    let output = tokio::time::timeout(Duration::from_secs(120), process.output())
        .await
        .map_err(|_| anyhow!("The command didn't finish within two minutes and was stopped."))??;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    if !errors.trim().is_empty() {
        text += &format!("\n[stderr]\n{errors}");
    }
    if text.chars().count() > MAX_COMMAND_OUTPUT {
        text = shortened(&text, MAX_COMMAND_OUTPUT, save_output(&text).as_deref());
    }
    Ok(format!("Exit status: {}\n{}", output.status.code().map_or("killed".into(), |c| c.to_string()), text.trim()))
}

/// Long output keeps its start (often the first compiler error) and its end (the summary), with a note between
/// saying how much was left out and where the whole text is.
pub fn shortened(text: &str, limit: usize, saved: Option<&Path>) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit {
        return text.to_string();
    }
    let head = limit * 2 / 5;
    let tail = limit - head;
    let left_out = &chars[head..chars.len() - tail];
    let lines = left_out.iter().filter(|&&c| c == '\n').count();
    let whole = saved.map_or(String::new(), |path| format!(" The whole output is in {}; read parts of it with a command.", path.display()));
    format!(
        "{}\n\n… [{} characters ({} lines) left out.{whole}] …\n\n{}",
        chars[..head].iter().collect::<String>(),
        left_out.len(),
        lines,
        chars[chars.len() - tail..].iter().collect::<String>()
    )
}

/// The start of the name of the folders that keep whole command outputs, one per run of the app.
const OUTPUT_PREFIX: &str = "blablador-output-";

/// This run's folder for whole command outputs: a random name under the user's temp folder, so another user of the
/// machine cannot make it first, and owner-only.
fn output_folder() -> &'static Path {
    static FOLDER: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    FOLDER.get_or_init(|| std::env::temp_dir().join(format!("{OUTPUT_PREFIX}{}", uuid::Uuid::new_v4())))
}

/// Saves a command's whole output in this run's private folder, readable only by the user; returns its path.
fn save_output(text: &str) -> Option<std::path::PathBuf> {
    save_output_in(output_folder(), text)
}

fn save_output_in(folder: &Path, text: &str) -> Option<std::path::PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if let Err(error) = builder.create(folder) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return None;
        }
    }
    // Made again by someone else after a clean-up: only a real folder nobody else can write into.
    let meta = std::fs::symlink_metadata(folder).ok()?;
    if !meta.is_dir() {
        return None;
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return None;
    }
    let path = folder.join(format!("{}.txt", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&path).ok()?, text.as_bytes()).ok()?;
    Some(path)
}

/// Deletes the saved whole outputs, this run's and those an earlier run left: at start, at quit and with "Forget
/// everything". They may hold anything a command printed.
pub fn clear_outputs() {
    clear_outputs_in(&std::env::temp_dir());
}

fn clear_outputs_in(temp: &Path) {
    let Ok(entries) = std::fs::read_dir(temp) else { return };
    for entry in entries.flatten() {
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && entry.file_name().to_string_lossy().starts_with(OUTPUT_PREFIX) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Variables a child process never sees: kept in step with `cli/src/util.rs`.
pub const SECRET_ENV: &[&str] = &["BLABLADOR_API_KEY", "BLA_TELEGRAM_TOKEN", "BLA_TELEGRAM_NEW_TOKEN"];

#[cfg(test)]
mod tests {
    use super::*;

    /// Long output keeps both ends and says where the whole of it is (#194).
    #[test]
    fn long_output_keeps_its_head_and_tail() {
        let text: String = (0..5_000).map(|i| format!("line {i}\n")).collect();
        let short = shortened(&text, 1_000, Some(Path::new("/tmp/whole.txt")));
        assert!(short.starts_with("line 0\n"), "the first error stays");
        assert!(short.trim_end().ends_with("line 4999"), "the summary stays");
        assert!(short.contains("left out") && short.contains("/tmp/whole.txt"), "{short}");
        assert!(short.chars().count() < 1_200);
        assert_eq!(shortened("short", 1_000, None), "short");
    }

    /// The whole output goes in a private folder of a name nobody can guess, and is cleared away (#194).
    #[test]
    fn whole_output_is_private_and_cleared() {
        let temp = std::env::temp_dir().join(format!("blablador-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&temp).unwrap();
        let folder = temp.join(format!("{OUTPUT_PREFIX}{}", uuid::Uuid::new_v4()));
        let path = save_output_in(&folder, "everything").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "everything");
        assert_ne!(output_folder(), std::env::temp_dir().join("blablador-output"), "no fixed, shared name");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
            // A folder others can write into is not used.
            let open = temp.join(format!("{OUTPUT_PREFIX}open"));
            std::fs::create_dir(&open).unwrap();
            std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
            assert!(save_output_in(&open, "x").is_none());
        }
        let other = temp.join("kept");
        std::fs::create_dir(&other).unwrap();
        clear_outputs_in(&temp);
        assert!(!folder.exists() && other.exists());
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_long_command_output_is_saved_whole() {
        let out = run_command("seq 1 30000", &std::env::temp_dir()).await.unwrap();
        assert!(out.contains("\n1\n") && out.trim_end().ends_with("30000"), "head and tail");
        let path = out.split(" The whole output is in ").nth(1).and_then(|r| r.split(';').next()).expect("a path");
        let whole = std::fs::read_to_string(path).unwrap();
        assert_eq!(whole.lines().count(), 30_000);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn commands_do_not_see_the_secrets() {
        std::env::set_var("BLABLADOR_API_KEY", "k");
        std::env::set_var("BLA_TELEGRAM_TOKEN", "t");
        // sh reads `${VAR}`; the variables are absent, so the command echoes their brackets empty (or on cmd, the text).
        let out = run_command(r#"echo "a[${BLABLADOR_API_KEY}]b[${BLA_TELEGRAM_TOKEN}]c""#, &std::env::temp_dir()).await.unwrap();
        assert!(out.contains("a[]b[]c") || out.contains("a[${BLABLADOR_API_KEY}]b"), "{out}");
    }

    #[test]
    fn refuses_local_addresses() {
        for address in ["http://localhost/x", "https://192.168.1.1", "https://10.0.0.2", "file:///etc/passwd", "https://intranet/", "https://[::1]/"] {
            assert!(!is_public(&url::Url::parse(address).unwrap()), "{address}");
        }
        assert!(is_public(&url::Url::parse("https://fz-juelich.de/en").unwrap()));
        // Plain http can be changed on the way, and these name the user's own network in another form.
        for address in ["http://fz-juelich.de/", "https://[::ffff:7f00:1]/", "https://[64:ff9b::a00:1]/", "https://198.18.0.1/", "https://0x7f.0.0.1/"] {
            assert!(!is_public(&url::Url::parse(address).unwrap()), "{address}");
        }
    }

    #[tokio::test]
    async fn the_connection_goes_only_to_checked_addresses() {
        use std::io::{Read, Write};
        // A server on this computer, under a name: an ordinary client reaches it, the page client doesn't, even with
        // the address check (which a rebinding name passes) skipped.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().take(2).flatten() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            }
        });
        let url = format!("http://localhost:{port}/");
        assert_eq!(reqwest::Client::builder().no_proxy().build().unwrap().get(&url).send().await.unwrap().status(), 200);
        assert!(page_client().unwrap().get(&url).send().await.is_err());
    }

    #[test]
    fn reads_html() {
        let html = "<html><head><title>T &amp; U</title><script>x()</script></head><body><nav>menu</nav><h1>Hello</h1><p>One &#8212; two</p><ul><li>a</li></ul></body></html>";
        assert_eq!(page_title(html).unwrap(), "T & U");
        let text = readable_text(html);
        assert!(text.contains("## Hello") && text.contains("One — two") && text.contains("- a"), "{text}");
        assert!(!text.contains("menu") && !text.contains("x()"));
    }
}
