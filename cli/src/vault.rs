//! What `bla` keeps on the computer is sealed with AES-256-GCM under a key in the system keyring, in the same
//! `BLA1` format and under the same key as the desktop app (service de.fz-juelich.blablador, account
//! storageKey), so a file written by one can be read by the other. The seal, the key and its fallback file are
//! [blablador-vault](../../shared/vault/src/lib.rs), which the desktop app and the memory they both read use
//! too: one implementation, so the two cannot drift apart.
//!
//! Session logs are sealed line by line, which keeps them append-only: a line half written when the computer
//! died is skipped just as a torn JSON line always was. The prompt history and the names `/rename` gives are
//! one sealed blob per file, like the desktop app's own files.
//!
//! A key is made only when there is none and nothing on the computer is sealed yet: a second key would leave
//! what the first sealed unreadable. When there is no key at all — a keyring that refuses, a home directory
//! that cannot be written — lines are written as they are rather than lost: a conversation is worth more than
//! its seal, and `Lines::problem` says so when a log turns up that this computer cannot open.

use crate::util;
use blablador_vault::{
    any_sealed, is_sealed, seal_line_with, seal_with, unseal_line_with, unseal_with, Aes256Gcm, Store,
    MAGIC, MAGIC_STR,
};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::OnceLock;

const ACCOUNT: &str = "storageKey";

/// The key's store: the keyring entry the desktop app uses, else `~/.bla/.storageKey`.
fn store() -> Store {
    let store = Store::new(ACCOUNT, util::bla_home().join(".storageKey"));
    // A test build never reads the user's own keyring: the Keychain asks the user, and the test waits on that
    // dialog.
    if cfg!(test) {
        store.no_keyring()
    } else {
        store
    }
}

/// Whether anything `bla` keeps is sealed already: then no new key may be made, or it would open nothing.
fn sealed_exists() -> bool {
    let home = util::bla_home();
    is_sealed(&home.join("history")) || any_sealed(&home.join("sessions"))
}

/// The cipher, asked for once for the life of the process. Only a working key is remembered: an error or a
/// missing key must not stick for the life of the process.
fn cipher() -> Option<&'static Aes256Gcm> {
    static CIPHER: OnceLock<Aes256Gcm> = OnceLock::new();
    if let Some(cipher) = CIPHER.get() {
        return Some(cipher);
    }
    let cipher = store().cipher(sealed_exists())?;
    let _ = CIPHER.set(cipher);
    CIPHER.get()
}

/// A line for a log, sealed. Without a key the line goes in as it is rather than not at all.
pub fn seal_line(line: &str) -> String {
    cipher().and_then(|cipher| seal_line_with(cipher, line)).unwrap_or_else(|| line.to_string())
}

/// The lines of a file, opened where they are sealed. A line that cannot be read — torn by a crash, or sealed
/// under a key this computer does not have — is left out, as a torn JSON line always was. When none of the
/// sealed lines could be opened, the file is not this computer's to read, and `problem` says so, so that a
/// session can refuse to open rather than come up empty.
pub struct Lines {
    reader: BufReader<std::fs::File>,
    cipher: Option<&'static Aes256Gcm>,
    sealed: usize,
    opened: usize,
}

impl Lines {
    pub fn problem(&self) -> Option<String> {
        (self.sealed > 0 && self.opened == 0)
            .then(|| format!("sealed with a key this computer does not have: {}", store().describe()))
    }
}

impl Iterator for Lines {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        loop {
            let mut buf = String::new();
            match self.reader.read_line(&mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(_) => {}
            }
            let line = buf.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                continue;
            }
            let Some(body) = line.strip_prefix(MAGIC_STR) else { return Some(line.to_string()) };
            self.sealed += 1;
            let Some(cipher) = self.cipher else { continue };
            let Some(plain) = unseal_line_with(cipher, body) else { continue };
            self.opened += 1;
            return Some(plain);
        }
    }
}

pub fn lines(path: &Path) -> std::io::Result<Lines> {
    lines_with(path, cipher())
}

pub(crate) fn lines_with(path: &Path, cipher: Option<&'static Aes256Gcm>) -> std::io::Result<Lines> {
    Ok(Lines { reader: BufReader::new(std::fs::File::open(path)?), cipher, sealed: 0, opened: 0 })
}

/// Seals the plain lines of a log written before `bla` sealed them, and leaves sealed lines alone, so nothing
/// is lost either way. The file is replaced in one step: a crash leaves the old log or the sealed one.
pub fn seal_log(path: &Path) {
    if is_sealed(path) {
        return;
    }
    let Ok(raw) = std::fs::read(path) else { return };
    let Some(cipher) = cipher() else { return };
    let mut out = String::with_capacity(raw.len() + 128);
    for line in raw.split(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        out.push_str(&seal_line_with(cipher, line).unwrap_or_else(|| line.to_string()));
        out.push('\n');
    }
    if out.is_empty() {
        return;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}-{}.tmp", util::random_hex(8)));
    if util::write_private(&tmp, out.as_bytes()).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The bytes of a file that may be sealed, opened if it is. A file written before `bla` sealed anything is
/// read as it is.
pub fn read(path: &Path) -> Option<Vec<u8>> {
    let data = std::fs::read(path).ok()?;
    if !data.starts_with(MAGIC) {
        return Some(data);
    }
    cipher().and_then(|cipher| unseal_with(cipher, &data))
}

/// Writes a file sealed, or as it is when this computer has no key.
pub fn write(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    match cipher().and_then(|cipher| seal_with(cipher, contents)) {
        Some(sealed) => util::write_private(path, sealed),
        None => util::write_private(path, contents),
    }
}
