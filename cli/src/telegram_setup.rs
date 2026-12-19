//! `bla telegram`: bla on Telegram in one go, as easy as getting a Blablador key.
//!
//! 1. The bot: taken over from Hermes when Hermes already has one (`~/.hermes/.env`), else the token BotFather
//!    gives for `/newbot`, pasted once and checked with `getMe`.
//! 2. Who may talk to it: a QR code of `t.me/<bot>?start=<code>`; the chat that sends that code is the owner and
//!    goes on the allow list, so nobody has to look up a chat id.
//! 3. The service: `bla serve --telegram` started by launchd (macOS) or systemd (Linux) at login and restarted if
//!    it stops. It is the same Rust binary, idle in one long poll a minute, at background priority.
//!
//! Taking over from Hermes comments its TELEGRAM_* lines out (marked, so `bla telegram give-back` restores them) and
//! restarts its gateway, because Telegram gives a bot's messages to one poller only.

use crate::telegram::{Bot, TELEGRAM};
use crate::util;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const LABEL: &str = "de.fz-juelich.blablador.telegram";
const MARK: &str = "# taken over by bla: ";
/// How long the QR code waits for the owner to press Start.
const PAIR_WITHIN: Duration = Duration::from_secs(300);

pub fn run(argv: &[String]) -> Result<(), String> {
    if argv.iter().any(|a| a == "--json") {
        let words: Vec<&str> = argv.iter().map(String::as_str).filter(|a| *a != "--json").collect();
        let result = match words.first().copied() {
            Some("detect") => detect().map(|v| println!("{v}")),
            Some("setup") | None => setup_json(words.contains(&"--from-hermes")),
            Some("off" | "uninstall") => {
                let _ = service_stop();
                let _ = std::fs::remove_file(service_file());
                Ok(println!("{}", json!({"event": "done"})))
            }
            Some("give-back") => {
                let _ = service_stop();
                let _ = std::fs::remove_file(service_file());
                give_back_to_hermes().map(|_| println!("{}", json!({"event": "done"})))
            }
            Some(other) => Err(format!("bla telegram {other} has no JSON mode.")),
        };
        if let Err(e) = &result {
            println!("{}", json!({"event": "error", "message": e}));
        }
        return result;
    }
    match argv.first().map(String::as_str) {
        None | Some("setup") => setup(argv.iter().any(|a| a == "--from-hermes")),
        Some("--from-hermes") => setup(true),
        Some("status") => status(),
        Some("stop") => service_stop(),
        Some("start") => service_start(),
        Some("off" | "uninstall") => {
            service_stop()?;
            let _ = std::fs::remove_file(service_file());
            println!("The Telegram service is removed; ~/.bla/telegram.json is kept.");
            Ok(())
        }
        Some("give-back") => {
            service_stop()?;
            let _ = std::fs::remove_file(service_file());
            give_back_to_hermes()
        }
        Some(other) => Err(format!("bla telegram {other}? It knows: setup (the default), --from-hermes, status, start, stop, off, give-back.")),
    }
}

fn config_path() -> PathBuf {
    util::bla_home().join("telegram.json")
}

fn ask(question: &str) -> String {
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

fn yes(question: &str) -> bool {
    !matches!(ask(&format!("{question} [Y/n] ")).to_lowercase().as_str(), "n" | "no")
}

/// The token and allowed users in Hermes's `.env`, when Hermes is set up for Telegram.
pub(crate) fn hermes_telegram(env: &str) -> Option<(String, Vec<i64>)> {
    let mut token = None;
    let mut allowed = Vec::new();
    for line in env.lines() {
        let Some((name, value)) = line.trim().split_once('=') else { continue };
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'');
        match name.trim() {
            "TELEGRAM_BOT_TOKEN" if !value.is_empty() => token = Some(value.to_string()),
            "TELEGRAM_ALLOWED_USERS" => allowed = value.split(',').filter_map(|v| v.trim().parse().ok()).collect(),
            _ => {}
        }
    }
    token.map(|t| (t, allowed))
}

fn hermes_env() -> PathBuf {
    util::home().join(".hermes/.env")
}

fn setup(from_hermes: bool) -> Result<(), String> {
    let saved: Value = std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut allowed: Vec<i64> = saved.get("allow").and_then(|a| a.as_array()).map(|l| l.iter().filter_map(|c| c.as_i64()).collect()).unwrap_or_default();
    let mut token = saved.get("token").and_then(|t| t.as_str()).map(String::from);
    let mut took_over = false;

    let hermes = std::fs::read_to_string(hermes_env()).ok().and_then(|e| hermes_telegram(&e));
    if let Some((hermes_token, hermes_allowed)) = hermes {
        let name = Bot::new(&hermes_token, TELEGRAM)
            .call("getMe", &json!({}))
            .ok()
            .and_then(|m| m.get("username").and_then(|u| u.as_str()).map(String::from))
            .unwrap_or_else(|| "its bot".into());
        if from_hermes || yes(&format!("Hermes is on Telegram as @{name}. Take it over for bla?")) {
            token = Some(hermes_token);
            allowed.extend(hermes_allowed);
            took_over = true;
        }
    } else if from_hermes {
        return Err("Hermes has no Telegram bot in ~/.hermes/.env to take over.".into());
    }

    if token.as_ref().is_some_and(|_| !took_over) && !yes("bla already has a Telegram bot. Keep it?") {
        token = None;
        allowed.clear();
    }

    let (token, name) = loop {
        let candidate = match token.take() {
            Some(t) => t,
            None => {
                println!("\nA bot of your own, made by Telegram's BotFather (it takes a minute):");
                println!("  1. In BotFather, send /newbot and pick a name and a username ending in \"bot\".");
                println!("  2. Paste the token it gives you here.\n");
                if !util::open_url("https://t.me/BotFather") {
                    println!("  Open https://t.me/BotFather");
                }
                let t = ask("Bot token: ");
                if t.is_empty() {
                    return Err("No token, no bot. Run `bla telegram` again when you have one.".into());
                }
                t
            }
        };
        match Bot::new(&candidate, TELEGRAM).call("getMe", &json!({})) {
            Ok(me) => break (candidate, me.get("username").and_then(|u| u.as_str()).unwrap_or("bot").to_string()),
            Err(e) => println!("Telegram doesn't take that token ({e}). Try again."),
        }
    };

    // Hermes must let go before anyone else can read the bot's messages, pairing included.
    if took_over {
        hand_over_from_hermes()?;
    }

    if allowed.is_empty() || !yes(&format!("Allowed chats: {}. Keep them?", list(&allowed))) {
        allowed = vec![pair(&token, &name)?];
    }
    allowed.sort_unstable();
    allowed.dedup();

    write_private(&config_path(), &serde_json::to_string_pretty(&json!({"token": token, "allow": allowed})).unwrap())?;
    println!("Saved in {}.", config_path().display());

    install_service()?;
    println!("\nbla is on Telegram as @{name}. Say hello: https://t.me/{name}");
    println!("It works in your home folder. `bla telegram status`, `stop`, `off`{}.", if took_over { ", `give-back` (to Hermes)" } else { "" });
    Ok(())
}

/// What the apps need to draw their Telegram section: Hermes's bot if there is one to take over, ours, and
/// whether the service runs.
fn detect() -> Result<Value, String> {
    let name_of =
        |token: &str| Bot::new(token, TELEGRAM).call("getMe", &json!({})).ok().and_then(|m| m.get("username").and_then(|u| u.as_str()).map(String::from));
    let hermes = std::fs::read_to_string(hermes_env()).ok().and_then(|e| hermes_telegram(&e)).map(|(t, _)| name_of(&t).unwrap_or_else(|| "bot".into()));
    let saved: Value = std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let bot = saved.get("token").and_then(|t| t.as_str()).map(|t| name_of(t).unwrap_or_else(|| "bot".into()));
    let given_back = std::fs::read_to_string(hermes_env()).is_ok_and(|e| e.contains(MARK));
    Ok(json!({"hermes_bot": hermes, "bot": bot, "running": running(), "taken_from_hermes": given_back}))
}

/// `setup --json`: no questions. The token is Hermes's (`--from-hermes`), a new one from `BLA_TELEGRAM_NEW_TOKEN`
/// (never on the command line, where `ps` shows it), or the one already saved; the owner is paired by a link the
/// app shows as a QR code when nobody is allowed yet.
fn setup_json(from_hermes: bool) -> Result<(), String> {
    let saved: Value = std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut allowed: Vec<i64> = Vec::new();
    let token = if from_hermes {
        let (t, a) = std::fs::read_to_string(hermes_env()).ok().and_then(|e| hermes_telegram(&e)).ok_or("Hermes has no Telegram bot to take over.")?;
        allowed = a;
        t
    } else if let Some(t) = std::env::var("BLA_TELEGRAM_NEW_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        t
    } else {
        allowed = saved.get("allow").and_then(|a| a.as_array()).map(|l| l.iter().filter_map(|c| c.as_i64()).collect()).unwrap_or_default();
        saved.get("token").and_then(|t| t.as_str()).map(String::from).ok_or("No bot token given.")?
    };
    let me = Bot::new(&token, TELEGRAM).call("getMe", &json!({})).map_err(|e| format!("Telegram doesn't take that token ({e})."))?;
    let name = me.get("username").and_then(|u| u.as_str()).unwrap_or("bot").to_string();
    if from_hermes {
        hand_over_from_hermes_quietly()?;
    }
    if allowed.is_empty() {
        allowed = vec![pair_with(&token, &name, true)?];
    }
    write_private(&config_path(), &serde_json::to_string_pretty(&json!({"token": token, "allow": allowed})).unwrap())?;
    install_service_quietly()?;
    println!("{}", json!({"event": "done", "bot": name, "link": format!("https://t.me/{name}")}));
    Ok(())
}

fn list(ids: &[i64]) -> String {
    ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ")
}

/// Shows a QR code for `t.me/<bot>?start=<code>` and waits for the chat that sends that code.
fn pair(token: &str, name: &str) -> Result<i64, String> {
    pair_with(token, name, false)
}

fn pair_with(token: &str, name: &str, json_lines: bool) -> Result<i64, String> {
    let code = util::random_hex(12);
    let link = format!("https://t.me/{name}?start={code}");
    if json_lines {
        println!("{}", json!({"event": "pair", "bot": name, "link": link}));
    } else {
        println!("\nScan this with your phone, or open the link, and press Start:\n");
        println!("{}", qr(&link));
        println!("  {link}\n");
    }
    let bot = Bot::new(token, TELEGRAM);
    // Old messages are not the owner pressing Start now.
    let mut offset = bot
        .call("getUpdates", &json!({"offset": -1, "timeout": 0}))
        .ok()
        .and_then(|u| u.as_array().and_then(|l| l.last()).and_then(|u| u.get("update_id")).and_then(|i| i.as_i64()))
        .map_or(0, |i| i + 1);
    let started = Instant::now();
    while started.elapsed() < PAIR_WITHIN {
        if !json_lines {
            print!("\r  Waiting for Start… {}s ", (PAIR_WITHIN - started.elapsed()).as_secs());
        }
        let _ = std::io::stdout().flush();
        let updates = bot.call("getUpdates", &json!({"offset": offset, "timeout": 10, "allowed_updates": ["message"]}))?;
        for update in updates.as_array().into_iter().flatten() {
            offset = offset.max(update.get("update_id").and_then(|i| i.as_i64()).unwrap_or(0) + 1);
            let text = update.pointer("/message/text").and_then(|t| t.as_str()).unwrap_or("");
            let Some(chat) = update.pointer("/message/chat/id").and_then(|c| c.as_i64()) else { continue };
            if text.trim() == format!("/start {code}") {
                // Mark it read, so the service doesn't answer the /start too.
                let _ = bot.call("getUpdates", &json!({"offset": offset, "timeout": 0}));
                let _ = bot.send(chat, "Connected. This chat now talks to bla on your computer.");
                if !json_lines {
                    println!("\r  Connected: chat {chat}.            ");
                }
                return Ok(chat);
            }
        }
    }
    Err("Nobody pressed Start in time. Run `bla telegram` again.".into())
}

/// A QR code in half-block characters, two modules per character row, with a quiet zone.
fn qr(text: &str) -> String {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return String::new() };
    let width = code.width();
    let dark = |x: isize, y: isize| x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < width && code[(x as usize, y as usize)] == qrcode::Color::Dark;
    let mut out = String::new();
    let q = 2isize;
    let mut y = -q;
    while y < width as isize + q {
        out.push_str("  ");
        for x in -q..width as isize + q {
            // Light on dark terminals and dark on light ones both scan when light modules are drawn.
            out.push(match (!dark(x, y), !dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
        y += 2;
    }
    out
}

fn write_private(path: &PathBuf, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::secret::write_private(path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

/// Comments out Hermes's TELEGRAM_* lines and restarts its gateway, so its other platforms keep running.
pub(crate) fn comment_out(env: &str) -> String {
    env.lines().map(|l| if l.trim_start().starts_with("TELEGRAM_") { format!("{MARK}{l}") } else { l.to_string() }).collect::<Vec<_>>().join("\n") + "\n"
}

pub(crate) fn uncomment(env: &str) -> String {
    env.lines().map(|l| l.strip_prefix(MARK).unwrap_or(l).to_string()).collect::<Vec<_>>().join("\n") + "\n"
}

fn hand_over_from_hermes_quietly() -> Result<(), String> {
    let path = hermes_env();
    let env = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    write_private(&path.with_extension("env.before-bla"), &env)?;
    write_private(&path, &comment_out(&env))?;
    restart_hermes();
    Ok(())
}

fn hand_over_from_hermes() -> Result<(), String> {
    let path = hermes_env();
    let env = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    write_private(&path.with_extension("env.before-bla"), &env)?;
    write_private(&path, &comment_out(&env))?;
    restart_hermes();
    println!("Hermes let go of Telegram (its other platforms keep running).");
    Ok(())
}

fn give_back_to_hermes() -> Result<(), String> {
    let path = hermes_env();
    let env = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !env.contains(MARK) {
        return Err("Hermes's Telegram lines were not taken over by bla; nothing to give back.".into());
    }
    write_private(&path, &uncomment(&env))?;
    // The copy kept while bla held the bot holds the token; Hermes has its file back now, so it goes.
    let _ = std::fs::remove_file(path.with_extension("env.before-bla"));
    restart_hermes();
    println!("Telegram is Hermes's again, and bla's service is off.");
    Ok(())
}

fn restart_hermes() {
    if cfg!(target_os = "macos") {
        let target = format!("gui/{}/ai.hermes.gateway", uid());
        let _ = Command::new("launchctl").args(["kickstart", "-k", &target]).status();
    } else {
        let _ = Command::new("hermes").args(["gateway", "restart"]).status();
    }
}

fn uid() -> String {
    Command::new("id").arg("-u").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// The `bla` the service starts: the one on PATH (a Homebrew link survives upgrades), else this one.
fn bla_path() -> Result<PathBuf, String> {
    let on_path = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("bla")).find(|c| c.is_file()));
    on_path.or_else(util::own_exe).ok_or_else(|| "Can't find the bla program to start.".into())
}

fn service_file() -> PathBuf {
    if cfg!(target_os = "macos") {
        util::home().join(format!("Library/LaunchAgents/{LABEL}.plist"))
    } else if cfg!(windows) {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Microsoft/Windows/Start Menu/Programs/Startup/bla-telegram.cmd")
    } else {
        util::home().join(".config/systemd/user/bla-telegram.service")
    }
}

fn install_service() -> Result<(), String> {
    install_service_saying(true)
}

/// `say` is off for `--json`, whose stdout is only JSON lines.
fn install_service_saying(say: bool) -> Result<(), String> {
    let bla = bla_path()?;
    let home = util::home();
    let log = util::bla_home().join("telegram.log");
    let text = if cfg!(target_os = "macos") {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>serve</string><string>--telegram</string><string>--mode</string><string>careful</string></array>
  <key>WorkingDirectory</key><string>{}</string>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>30</integer>
  <key>ProcessType</key><string>Background</string>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>{}</string>
  <key>StandardErrorPath</key><string>{}</string>
</dict></plist>
"#,
            bla.display(),
            home.display(),
            log.display(),
            log.display()
        )
    } else if cfg!(unix) {
        format!(
            "[Unit]\nDescription=bla on Telegram\nAfter=network-online.target\n\n[Service]\nExecStart={} serve --telegram --mode careful\nWorkingDirectory={}\nRestart=always\nRestartSec=30\nNice=10\nIOSchedulingClass=idle\n\n[Install]\nWantedBy=default.target\n",
            bla.display(), home.display()
        )
    } else {
        return windows_startup(&bla, say);
    };
    service_stop()?;
    write_private(&service_file(), &text)?;
    start(say)
}

/// Windows: a hidden PowerShell start in the user's Startup folder, and started now.
fn windows_startup(bla: &std::path::Path, say: bool) -> Result<(), String> {
    let line = format!(
        "powershell -WindowStyle Hidden -Command \"Start-Process -WindowStyle Hidden -FilePath '{}' -ArgumentList 'serve','--telegram','--mode','careful' -WorkingDirectory '{}'\"\r\n",
        bla.display(),
        util::home().display()
    );
    write_private(&service_file(), &line)?;
    Command::new("cmd").args(["/C"]).arg(service_file()).status().map_err(|e| e.to_string())?;
    if say {
        println!("The Telegram service is running (it starts again at login).");
    }
    Ok(())
}

fn install_service_quietly() -> Result<(), String> {
    install_service_saying(false)
}

fn service_start() -> Result<(), String> {
    start(true)
}

fn start(say: bool) -> Result<(), String> {
    if cfg!(windows) {
        return Command::new("cmd").args(["/C"]).arg(service_file()).status().map(|_| ()).map_err(|e| e.to_string());
    }
    let ok = if cfg!(target_os = "macos") {
        Command::new("launchctl").args(["bootstrap", &format!("gui/{}", uid())]).arg(service_file()).status()
    } else {
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        Command::new("systemctl").args(["--user", "enable", "--now", "bla-telegram.service"]).status()
    }
    .is_ok_and(|s| s.success());
    if !ok {
        return Err(format!("The service didn't start; {} has it.", service_file().display()));
    }
    if say {
        println!("The Telegram service is running (it starts again at login).");
    }
    Ok(())
}

fn service_stop() -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let _ = Command::new("launchctl").args(["bootout", &format!("gui/{}/{LABEL}", uid())]).stderr(std::process::Stdio::null()).status();
    } else if cfg!(windows) {
        let _ = Command::new("taskkill").args(["/F", "/FI", "WINDOWTITLE eq bla*", "/IM", "bla.exe"]).stderr(std::process::Stdio::null()).status();
    } else if cfg!(unix) {
        let _ = Command::new("systemctl").args(["--user", "disable", "--now", "bla-telegram.service"]).stderr(std::process::Stdio::null()).status();
    }
    Ok(())
}

fn status() -> Result<(), String> {
    let saved: Value = std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let Some(token) = saved.get("token").and_then(|t| t.as_str()) else {
        println!("Not set up. Run `bla telegram`.");
        return Ok(());
    };
    let name = Bot::new(token, TELEGRAM).call("getMe", &json!({})).ok().and_then(|m| m.get("username").and_then(|u| u.as_str()).map(String::from));
    println!("Bot: @{}", name.unwrap_or_else(|| "? (Telegram didn't answer)".into()));
    let allowed: Vec<i64> = saved.get("allow").and_then(|a| a.as_array()).map(|l| l.iter().filter_map(|c| c.as_i64()).collect()).unwrap_or_default();
    println!("Allowed chats: {}", list(&allowed));
    let running = running();
    println!(
        "Service: {}",
        if running {
            "running"
        } else if service_file().exists() {
            "installed, not running"
        } else {
            "not installed"
        }
    );
    Ok(())
}

fn running() -> bool {
    if cfg!(target_os = "macos") {
        Command::new("launchctl")
            .args(["print", &format!("gui/{}/{LABEL}", uid())])
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("state = running"))
    } else if cfg!(windows) {
        Command::new("tasklist").args(["/FI", "IMAGENAME eq bla.exe"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("bla.exe"))
    } else {
        Command::new("systemctl").args(["--user", "is-active", "--quiet", "bla-telegram.service"]).status().is_ok_and(|s| s.success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_settings_are_read_and_handed_back_unchanged() {
        let env = "OPENAI_KEY=x\nTELEGRAM_BOT_TOKEN=\"123:abc\"\nTELEGRAM_ALLOWED_USERS=11, 22\nTELEGRAM_HOME_CHANNEL=11";
        let (token, allowed) = hermes_telegram(env).unwrap();
        assert_eq!(token, "123:abc");
        assert_eq!(allowed, vec![11, 22]);
        let off = comment_out(env);
        assert!(hermes_telegram(&off).is_none(), "Hermes must not see the token any more");
        assert!(off.contains("OPENAI_KEY=x\n"));
        assert_eq!(uncomment(&off), format!("{env}\n"));
    }

    #[cfg(unix)]
    #[test]
    fn secrets_are_owner_only_from_creation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("bla-tg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("telegram.json");
        write_private(&file, "{}").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&file, "{}").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_qr_code_is_drawn() {
        let q = qr("https://t.me/some_bot?start=abc");
        assert!(q.lines().count() > 10 && q.contains('▀'));
    }
}
