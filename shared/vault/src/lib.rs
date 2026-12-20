//! The seal on what Blablador keeps on the computer: AES-256-GCM under a key in the system keyring
//! (Keychain on macOS, Windows Credential Manager, Secret Service on Linux), in the desktop app's `BLA1`
//! format — magic, 12-byte nonce, ciphertext. The desktop app, `bla` and the memory they both read use this
//! one implementation, so a file sealed by one is opened by the other.
//!
//! Without a keyring (a headless Linux box, a test build) the key is a file only the user can read. A key is
//! made only when there is none and nothing is sealed yet: a second key would leave what the first sealed
//! unreadable.
#![forbid(unsafe_code)]

use aes_gcm::aead::Aead;
use aes_gcm::Nonce;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngCore;
use std::path::{Path, PathBuf};
pub use aes_gcm::aead::KeyInit;
pub use aes_gcm::Aes256Gcm;

/// The keyring service every Blablador client uses.
pub const SERVICE: &str = "de.fz-juelich.blablador";
/// A sealed file starts with this, then the nonce, then the ciphertext.
pub const MAGIC: &[u8] = b"BLA1";
/// A sealed line of a log starts with this, then the nonce and ciphertext in base64, so that no byte of a
/// ciphertext can be taken for the end of the line.
pub const MAGIC_STR: &str = "BLA1";
/// The nonce AES-GCM uses.
const NONCE: usize = 12;

/// Creates the file owner-only when it is made, and narrows an existing one before writing, so a secret is
/// never readable by others, even briefly.
pub fn write_private(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(contents.as_ref())
}

fn decode_key(text: &str) -> Option<[u8; 32]> {
    B64.decode(text.trim()).ok()?.try_into().ok()
}

/// Whether a file starts with the seal.
pub fn is_sealed(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let mut head = [0u8; 4];
    file.read_exact(&mut head).is_ok() && head == MAGIC
}

/// Whether anything in a folder, at any depth, is sealed. A new key must never be made while that is so.
pub fn any_sealed(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if any_sealed(&path) {
                return true;
            }
        } else if is_sealed(&path) {
            return true;
        }
    }
    false
}

/// Seals bytes: `BLA1`, the nonce, the ciphertext.
pub fn seal_with(cipher: &Aes256Gcm, plain: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    rand::thread_rng().fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).ok()?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Some(out)
}

/// What a sealed file holds, or `None` when it is not sealed or this key cannot open it.
pub fn unseal_with(cipher: &Aes256Gcm, data: &[u8]) -> Option<Vec<u8>> {
    let rest = data.strip_prefix(MAGIC).filter(|rest| rest.len() >= NONCE)?;
    cipher.decrypt(Nonce::from_slice(&rest[..NONCE]), &rest[NONCE..]).ok()
}

/// One line of a log, sealed: `BLA1`, then the nonce and ciphertext in base64.
pub fn seal_line_with(cipher: &Aes256Gcm, line: &str) -> Option<String> {
    let mut nonce = [0u8; NONCE];
    rand::thread_rng().fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), line.as_bytes()).ok()?;
    let mut packed = nonce.to_vec();
    packed.extend_from_slice(&sealed);
    Some(format!("{MAGIC_STR}{}", B64.encode(packed)))
}

/// The line a sealed line of a log holds, or `None` if this key cannot open it.
pub fn unseal_line_with(cipher: &Aes256Gcm, line: &str) -> Option<String> {
    let packed = B64.decode(line).ok()?;
    let (nonce, sealed) = packed.split_at_checked(NONCE)?;
    String::from_utf8(cipher.decrypt(Nonce::from_slice(nonce), sealed).ok()?).ok()
}

/// Whether a keyring entry is asked for at all: a build told to keep secrets in files does not ask.
fn keyring_allowed(keyring: bool) -> bool {
    // BLABLADOR_NO_KEYRING keeps secrets in files, for tests and machines whose keyring misbehaves.
    keyring && std::env::var_os("BLABLADOR_NO_KEYRING").is_none()
}

enum Found {
    Key([u8; 32]),
    Unusable(Why),
    Nothing,
}

/// Why no key can be had, in words a person can act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The keyring is locked or refused to answer.
    KeyringRefused,
    /// The keyring entry holds something that is not a key (another program's, or an older app's).
    EntryNotAKey,
    /// The key file holds something that is not a key.
    FileNotAKey,
    /// Things are encrypted, but their key is gone from both places.
    KeyGone,
}

/// Where a key is kept: the keyring entry `account`, else a file only the user can read.
#[derive(Clone, Debug)]
pub struct Store {
    account: &'static str,
    file: PathBuf,
    keyring: bool,
}

impl Store {
    pub fn new(account: &'static str, file: impl Into<PathBuf>) -> Store {
        Store { account, file: file.into(), keyring: true }
    }

    /// Never ask the keyring: a test build (the Keychain asks the user, and the test waits on that dialog),
    /// or a machine whose keyring asks.
    pub fn no_keyring(mut self) -> Store {
        self.keyring = false;
        self
    }

    /// Where the key should be, for an error message.
    pub fn describe(&self) -> String {
        format!("keyring entry {SERVICE}/{}, or {}", self.account, self.file.display())
    }

    /// Why [`Store::key`] has nothing to give, or `None` when it has a key (or may make one).
    pub fn why_no_key(&self, sealed_exists: bool) -> Option<Why> {
        match self.existing() {
            Found::Key(_) => None,
            Found::Unusable(why) => Some(why),
            Found::Nothing if sealed_exists => Some(Why::KeyGone),
            Found::Nothing => None,
        }
    }

    /// Where the key is looked for, said plainly: the keyring's name on this system and the file.
    pub fn keyring_name() -> &'static str {
        if cfg!(target_os = "macos") {
            "the Keychain"
        } else if cfg!(windows) {
            "Windows Credential Manager"
        } else {
            "the system keyring"
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    fn entry(&self) -> Option<keyring::Entry> {
        if !keyring_allowed(self.keyring) {
            return None;
        }
        keyring::Entry::new(SERVICE, self.account).ok()
    }

    /// The key: the keyring's, else the file's, else a new one when `may_create` and nothing is sealed yet.
    /// `None` when there is none to use — a keyring that refuses is not a keyring with no key.
    ///
    /// An entry that holds something other than a key is never written over: older versions of the Mac app kept
    /// their own key, as raw bytes, under this very account, and replacing it would leave every chat it saved
    /// unreadable. The desktop app and `bla` (any number of them) can start at once, so a key is made under a
    /// lock next to the key file, and whatever another one made meanwhile is taken instead.
    pub fn key(&self, may_create: bool, sealed_exists: bool) -> Option<[u8; 32]> {
        match self.existing() {
            Found::Key(key) => return Some(key),
            Found::Unusable(_) => return None,
            Found::Nothing => {}
        }
        if !may_create || sealed_exists {
            return None;
        }
        if let Some(parent) = self.file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.file.with_extension("lock")).ok()?;
        lock.lock().ok()?;
        // Another one may have made it while this one waited.
        match self.existing() {
            Found::Key(key) => return Some(key),
            Found::Unusable(_) => return None,
            Found::Nothing => {}
        }
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let text = B64.encode(key);
        if let Some(entry) = self.entry() {
            // Read back: some keyrings accept the write and forget it.
            if entry.set_password(&text).is_ok() {
                match entry.get_password() {
                    Ok(back) if back == text => return Some(key),
                    // Something else is there now: never a second key.
                    Ok(back) => return decode_key(&back),
                    Err(keyring::Error::NoEntry) => {}
                    Err(_) => return None,
                }
            }
        }
        // Whole or not at all: one that reads the file while this one writes must never see half a key.
        let temporary = self.file.with_extension(format!("tmp{}", std::process::id()));
        write_private(&temporary, text.as_bytes()).ok()?;
        std::fs::rename(&temporary, &self.file).ok()?;
        Some(key)
    }

    /// What is saved: a key, nothing at all, or something that must be left alone (an entry that is not a key, or
    /// a keyring that refuses to answer).
    fn existing(&self) -> Found {
        let mut unusable = None;
        if let Some(entry) = self.entry() {
            match entry.get_password() {
                Ok(text) => match decode_key(&text) {
                    Some(key) => return Found::Key(key),
                    None => unusable = Some(Why::EntryNotAKey),
                },
                Err(keyring::Error::NoEntry) => {}
                Err(_) => unusable = Some(Why::KeyringRefused),
            }
        }
        if let Ok(text) = std::fs::read_to_string(&self.file) {
            match decode_key(&text) {
                Some(key) => return Found::Key(key),
                None => unusable = unusable.or(Some(Why::FileNotAKey)),
            }
        }
        match unusable {
            Some(why) => Found::Unusable(why),
            None => Found::Nothing,
        }
    }

    /// The cipher of the key, making one as [`Store::key`] does.
    pub fn cipher(&self, sealed_exists: bool) -> Option<Aes256Gcm> {
        self.cipher_when(true, sealed_exists)
    }

    /// The cipher of the key, making one only when `may_create` and nothing is sealed yet.
    pub fn cipher_when(&self, may_create: bool, sealed_exists: bool) -> Option<Aes256Gcm> {
        Aes256Gcm::new_from_slice(&self.key(may_create, sealed_exists)?).ok()
    }
}

/// Where a secret was stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stored {
    Keyring,
    File(PathBuf),
}

/// A secret in the keyring under `account`, else in a file only the user can read.
#[derive(Clone, Debug)]
pub struct Secret {
    account: &'static str,
    file: PathBuf,
    keyring: bool,
}

impl Secret {
    pub fn new(account: &'static str, file: impl Into<PathBuf>) -> Secret {
        Secret { account, file: file.into(), keyring: true }
    }

    pub fn no_keyring(mut self) -> Secret {
        self.keyring = false;
        self
    }

    fn entry(&self) -> Option<keyring::Entry> {
        if !keyring_allowed(self.keyring) {
            return None;
        }
        keyring::Entry::new(SERVICE, self.account).ok()
    }

    /// The secret as it is saved: the keyring's, else the file's.
    pub fn read(&self) -> Option<String> {
        if let Some(value) = self.entry().and_then(|entry| entry.get_password().ok()) {
            return Some(value);
        }
        std::fs::read_to_string(&self.file).ok().map(|text| text.trim().to_string())
    }

    /// Saves the secret: in the keyring if it holds it, else in the file. Read back, because some keyrings
    /// accept a write and forget it.
    pub fn write(&self, value: &str) -> Result<Stored, String> {
        if let Some(entry) = self.entry() {
            if entry.set_password(value).is_ok() && entry.get_password().ok().as_deref() == Some(value) {
                let _ = std::fs::remove_file(&self.file);
                return Ok(Stored::Keyring);
            }
        }
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write_private(&self.file, value.as_bytes()).map_err(|e| format!("{}: {e}", self.file.display()))?;
        Ok(Stored::File(self.file.clone()))
    }

    pub fn delete(&self) {
        if let Some(entry) = self.entry() {
            let _ = entry.delete_credential();
        }
        let _ = std::fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher() -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&[7u8; 32]).unwrap()
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("blablador-vault-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_round_trips() {
        let cipher = cipher();
        let sealed = seal_with(&cipher, b"hello").unwrap();
        assert!(sealed.starts_with(MAGIC));
        assert_eq!(unseal_with(&cipher, &sealed).unwrap(), b"hello");
    }

    #[test]
    fn another_key_opens_nothing() {
        let sealed = seal_with(&cipher(), b"hello").unwrap();
        let other = Aes256Gcm::new_from_slice(&[9u8; 32]).unwrap();
        assert!(unseal_with(&other, &sealed).is_none());
        assert!(unseal_with(&cipher(), b"not sealed").is_none());
    }

    #[test]
    fn a_line_round_trips_and_has_no_newline() {
        let cipher = cipher();
        let line = seal_line_with(&cipher, "a line").unwrap();
        assert!(line.starts_with(MAGIC_STR));
        assert!(!line.contains('\n'));
        assert_eq!(unseal_line_with(&cipher, &line[4..]).unwrap(), "a line");
        assert!(unseal_line_with(&cipher, "not base64!").is_none());
    }

    #[test]
    fn a_store_keeps_its_key_in_a_file_without_a_keyring() {
        let dir = dir("store");
        let store = Store::new("storageKey", dir.join(".storageKey")).no_keyring();
        let key = store.key(true, false).unwrap();
        assert_eq!(store.key(false, false).unwrap(), key);
        assert!(store.describe().contains("storageKey"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(".storageKey")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn no_key_is_made_when_something_is_sealed() {
        let dir = dir("sealed");
        let store = Store::new("storageKey", dir.join(".storageKey")).no_keyring();
        assert!(store.key(true, true).is_none());
        assert!(store.key(false, false).is_none());
    }

    #[test]
    fn a_key_file_that_is_not_a_key_is_never_replaced() {
        let dir = dir("unusable");
        let file = dir.join(".storageKey");
        std::fs::write(&file, "not a key").unwrap();
        let store = Store::new("storageKey", &file).no_keyring();
        assert!(store.key(true, false).is_none());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not a key");
        assert_eq!(store.why_no_key(false), Some(Why::FileNotAKey));
    }

    #[test]
    fn processes_starting_at_once_get_one_key() {
        let dir = dir("race");
        let file = dir.join(".storageKey");
        let keys: Vec<[u8; 32]> = (0..16)
            .map(|_| {
                let file = file.clone();
                std::thread::spawn(move || Store::new("storageKey", file).no_keyring().key(true, false).unwrap())
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        assert!(keys.iter().all(|k| *k == keys[0]), "every one uses the key that was saved");
        assert_eq!(decode_key(&std::fs::read_to_string(&file).unwrap()).unwrap(), keys[0]);
    }

    #[test]
    fn a_sealed_file_is_found_in_a_folder() {
        let dir = dir("any");
        let cipher = cipher();
        std::fs::write(dir.join("plain.txt"), b"plain").unwrap();
        assert!(!any_sealed(&dir));
        std::fs::create_dir_all(dir.join("chats")).unwrap();
        std::fs::write(dir.join("chats/one.json"), seal_with(&cipher, b"{}").unwrap()).unwrap();
        assert!(any_sealed(&dir));
        assert!(is_sealed(&dir.join("chats/one.json")));
    }

    #[test]
    fn a_secret_round_trips_in_a_file() {
        let dir = dir("secret");
        let secret = Secret::new("apiKey", dir.join(".apiKey")).no_keyring();
        assert!(secret.read().is_none());
        assert_eq!(secret.write("k-1").unwrap(), Stored::File(dir.join(".apiKey")));
        assert_eq!(secret.read().unwrap(), "k-1");
        secret.delete();
        assert!(secret.read().is_none());
    }
}
