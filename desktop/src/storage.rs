//! Where files live and how they are kept: everything the app saves is encrypted with AES-GCM, with the key
//! in the system keyring (Windows Credential Manager, Secret Service on Linux, Keychain on macOS).
//! Without a keyring (a headless Linux box, say) the key is kept in a file only the user can read.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use rand::RngCore;
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const SERVICE: &str = "de.fz-juelich.blablador";
const MAGIC: &[u8] = b"BLA1";

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("BLABLADOR_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let dir = directories::ProjectDirs::from("de", "fz-juelich", "Blablador")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".blablador"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn path(name: &str) -> PathBuf {
    data_dir().join(name)
}

fn keyring_entry(name: &str) -> Option<keyring::Entry> {
    // BLABLADOR_NO_KEYRING keeps secrets in files, for tests and machines whose keyring misbehaves.
    if std::env::var_os("BLABLADOR_NO_KEYRING").is_some() {
        return None;
    }
    keyring::Entry::new(SERVICE, name).ok()
}

/// A secret file next to the data, for systems without a keyring.
fn secret_file(name: &str) -> PathBuf {
    data_dir().join(format!(".{name}"))
}

/// Creates the file owner-only when it is made, so a secret is never readable by others, even briefly.
pub fn write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {

    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(contents)
}

fn read_secret(name: &str) -> Option<String> {
    if let Some(value) = keyring_entry(name).and_then(|entry| entry.get_password().ok()) {
        return Some(value);
    }
    std::fs::read_to_string(secret_file(name)).ok().map(|s| s.trim().to_string())
}

fn write_secret(name: &str, value: &str) {
    let stored = keyring_entry(name).map(|entry| entry.set_password(value).is_ok()).unwrap_or(false);
    // Read back: some keyrings accept the write and forget it.
    if stored && keyring_entry(name).and_then(|entry| entry.get_password().ok()).as_deref() == Some(value) {
        let _ = std::fs::remove_file(secret_file(name));
    } else {
        let _ = write_private(&secret_file(name), value.as_bytes());
    }
}

fn delete_secret(name: &str) {
    if let Some(entry) = keyring_entry(name) {
        let _ = entry.delete_credential();
    }
    let _ = std::fs::remove_file(secret_file(name));
}

/// The API key: BLABLADOR_API_KEY when set, otherwise the one saved in Settings.
pub fn api_key() -> String {
    std::env::var("BLABLADOR_API_KEY").ok().filter(|k| !k.is_empty()).or_else(|| read_secret("apiKey")).unwrap_or_default()
}

pub fn set_api_key(key: &str) {
    if key.trim().is_empty() {
        delete_secret("apiKey");
    } else {
        write_secret("apiKey", key.trim());
    }
}

/// What reading a secret gave: a value, nothing saved, or the store could not be read.
enum Secret {
    Found(String),
    Missing,
    Error,
}

fn read_secret_status(name: &str) -> Secret {
    if let Some(entry) = keyring_entry(name) {
        match entry.get_password() {
            Ok(value) => return Secret::Found(value),
            Err(keyring::Error::NoEntry) => {}
            Err(_) => {
                // Fall back to the file, if there is one; without it this is an error, not "no key".
                return match std::fs::read_to_string(secret_file(name)) {
                    Ok(value) => Secret::Found(value.trim().to_string()),
                    Err(_) => Secret::Error,
                };
            }
        }
    }
    match std::fs::read_to_string(secret_file(name)) {
        Ok(value) => Secret::Found(value.trim().to_string()),
        Err(_) => Secret::Missing,
    }
}

/// Whether anything in the data folder was encrypted with the storage key (`BLA1`). A new key must never be
/// made while that is so: the saved chats would become unreadable and overwritten.
fn has_encrypted_files() -> bool {
    fn scan(dir: &Path) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else { return false };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if scan(&path) { return true; }
                continue;
            }
            if let Ok(data) = std::fs::read(&path) {
                if data.starts_with(MAGIC) { return true; }
            }
        }
        false
    }
    scan(&data_dir())
}

fn resolve_key(existing: &Secret, files_exist: bool, make: impl FnOnce() -> Vec<u8>) -> Option<Vec<u8>> {
    let engine = base64::engine::general_purpose::STANDARD;
    match existing {
        Secret::Found(value) => engine.decode(value).ok().filter(|k| k.len() == 32),
        Secret::Error => None,
        Secret::Missing if files_exist => None,
        Secret::Missing => Some(make()),
    }
}

fn cipher() -> Option<&'static Aes256Gcm> {
    // Only a working key is remembered: an error or missing key must not stick for the life of the process.
    static CIPHER: OnceLock<Aes256Gcm> = OnceLock::new();
    if let Some(cipher) = CIPHER.get() {
        return Some(cipher);
    }
    let engine = base64::engine::general_purpose::STANDARD;
    let key = resolve_key(&read_secret_status("storageKey"), has_encrypted_files(), || {
        let mut key = vec![0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        write_secret("storageKey", &engine.encode(&key));
        key
    })?;
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    let _ = CIPHER.set(cipher);
    CIPHER.get()
}

pub fn encrypt(plain: &[u8]) -> Vec<u8> {
    let Some(cipher) = cipher() else { return Vec::new() };
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain).expect("encryption");
    [MAGIC, &nonce, &sealed].concat()
}

pub fn decrypt(data: &[u8]) -> Option<Vec<u8>> {
    let cipher = cipher()?;
    let rest = data.strip_prefix(MAGIC)?;
    if rest.len() < 12 {
        return None;
    }
    cipher.decrypt(Nonce::from_slice(&rest[..12]), &rest[12..]).ok()
}

/// Writes atomically, so a crash never leaves half a file.
pub fn write(path: &Path, plain: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let sealed = encrypt(plain);
    // No key (a keyring error, or files already encrypted under a key that is gone): leave what is saved alone.
    if sealed.is_empty() {
        return;
    }
    let temporary = path.with_extension("tmp");
    if write_private(&temporary, &sealed).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

pub fn read(path: &Path) -> Option<Vec<u8>> {
    decrypt(&std::fs::read(path).ok()?)
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) {
    if let Ok(data) = serde_json::to_vec(value) {
        write(path, &data);
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&read(path)?).ok()
}

/// Tests that change BLABLADOR_DATA_DIR hold this so they don't run over each other.
#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let _env = super::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("blablador-test-{}", uuid::Uuid::new_v4()));
        std::env::set_var("BLABLADOR_DATA_DIR", &dir);
        std::env::set_var("BLABLADOR_NO_KEYRING", "1");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("x.json");
        super::write_json(&file, &vec!["hello"]);
        assert!(!std::fs::read(&file).unwrap().windows(5).any(|w| w == b"hello"));
        assert_eq!(super::read_json::<Vec<String>>(&file).unwrap(), vec!["hello"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_keyring_error_or_saved_files_never_make_a_new_key() {
        use super::{resolve_key, Secret};
        use base64::Engine;
        let saved = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        assert!(resolve_key(&Secret::Found(saved), false, || panic!("made a key")).is_some());
        assert!(resolve_key(&Secret::Error, false, || panic!("made a key")).is_none());
        assert!(resolve_key(&Secret::Missing, true, || panic!("made a key")).is_none());
        assert_eq!(resolve_key(&Secret::Missing, false, || vec![1u8; 32]), Some(vec![1u8; 32]));
    }

    #[cfg(unix)]
    #[test]
    fn secret_files_are_owner_only_from_creation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("blablador-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".apiKey");
        super::write_private(&file, b"k").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // A file that already existed with wider permissions is narrowed too.
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_private(&file, b"k2").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }
}
