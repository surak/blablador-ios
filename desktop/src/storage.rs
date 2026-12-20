//! Where files live and how they are kept: everything the app saves is encrypted with AES-GCM, with the key
//! in the system keyring (Windows Credential Manager, Secret Service on Linux, Keychain on macOS).
//! Without a keyring (a headless Linux box, say) the key is kept in a file only the user can read.
//!
//! The seal is [blablador-vault](../../shared/vault/src/lib.rs), which `bla` and the memories the app and `bla`
//! share use too: one implementation, so a file sealed by one is opened by the other.

use blablador_vault::{any_sealed, Aes256Gcm, Secret, Store};
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub use blablador_vault::write_private;

/// The keyring account of the key everything the app saves is sealed with.
const STORAGE: &str = "storageKey";
/// The keyring account of the API key.
const API: &str = "apiKey";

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

/// A secret file next to the data, for systems without a keyring.
fn secret_file(name: &str) -> PathBuf {
    data_dir().join(format!(".{name}"))
}

fn store() -> Store {
    Store::new(STORAGE, secret_file(STORAGE))
}

/// The cipher, made once. Only a working key is remembered: an error or a missing key must not stick for the
/// life of the process.
fn cipher() -> Option<&'static Aes256Gcm> {
    static CIPHER: OnceLock<Aes256Gcm> = OnceLock::new();
    if let Some(cipher) = CIPHER.get() {
        return Some(cipher);
    }
    let cipher = store().cipher(any_sealed(&data_dir()))?;
    let _ = CIPHER.set(cipher);
    CIPHER.get()
}

fn encrypt(plain: &[u8]) -> Vec<u8> {
    cipher().and_then(|cipher| blablador_vault::seal_with(cipher, plain)).unwrap_or_default()
}

fn decrypt(data: &[u8]) -> Option<Vec<u8>> {
    cipher().and_then(|cipher| blablador_vault::unseal_with(cipher, data))
}

/// Writes a file encrypted, in one step: a crash leaves the old file or the new one.
pub fn write(path: &Path, plain: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let sealed = encrypt(plain);
    // No key (a keyring error, or files already encrypted under a key that is gone): leave what is saved alone,
    // and say so in the window, since nothing new is being kept.
    if sealed.is_empty() {
        UNSAVED.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    let temporary = path.with_extension("tmp");
    if write_private(&temporary, &sealed).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

/// Set when something could not be saved because there is no key to seal it with.
static UNSAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Checks at start that there is a key to save with, so the warning shows before anything is lost, not after.
pub fn check_key() {
    if cipher().is_none() {
        UNSAVED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Why nothing is being saved, while that is so: the warning the window shows, in words saying what to do.
pub fn save_problem() -> Option<String> {
    if !UNSAVED.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let store = store();
    let keyring = blablador_vault::Store::keyring_name();
    let file = store.file().display().to_string();
    use blablador_vault::Why;
    Some(match store.why_no_key(any_sealed(&data_dir())) {
        Some(Why::KeyringRefused) => format!(
            "Nothing is being saved: {keyring} didn't let Blablador read its encryption key. Unlock it (or click Allow when it asks), then press Retry."
        ),
        Some(Why::EntryNotAKey) => format!(
            "Nothing is being saved: the \"storageKey\" entry for Blablador in {keyring} doesn't hold a key this app can use. If an older Blablador wrote it, update that app; it is left untouched so nothing it encrypted is lost."
        ),
        Some(Why::FileNotAKey) => format!(
            "Nothing is being saved: the key file {file} is damaged. Put back a copy of it if you have one, then press Retry. It is left untouched so nothing is lost."
        ),
        Some(Why::KeyGone) => format!(
            "Nothing is being saved: your chats here are encrypted, but their key is missing from {keyring} and from {file}. Restore the key and press Retry, or move the folder {} away to start fresh.",
            data_dir().display()
        ),
        None => "Nothing was saved a moment ago because the encryption key couldn't be read. Press Retry.".to_string(),
    })
}

/// Looks for the key again after the user fixed it.
pub fn retry_key() {
    UNSAVED.store(false, std::sync::atomic::Ordering::Relaxed);
    check_key();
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

/// The API key: BLABLADOR_API_KEY when set, otherwise the one saved in Settings.
pub fn api_key() -> String {
    std::env::var("BLABLADOR_API_KEY")
        .ok()
        .filter(|k| !k.is_empty())
        .or_else(|| Secret::new(API, secret_file(API)).read())
        .unwrap_or_default()
}

pub fn set_api_key(key: &str) {
    let secret = Secret::new(API, secret_file(API));
    if key.trim().is_empty() {
        secret.delete();
    } else {
        let _ = secret.write(key.trim());
    }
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
    fn a_save_without_a_key_is_reported() {
        let _guard = super::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        super::UNSAVED.store(false, std::sync::atomic::Ordering::Relaxed);
        assert!(super::save_problem().is_none());
        // A key file that is not a key: nothing can be sealed, and nothing is written.
        let dir = std::env::temp_dir().join(format!("blablador-nokey-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".storageKey"), "not a key").unwrap();
        let store = blablador_vault::Store::new("storageKey", dir.join(".storageKey")).no_keyring();
        assert!(store.cipher(false).is_none());
        super::UNSAVED.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(super::save_problem().unwrap().starts_with("Nothing is being saved"));
        super::UNSAVED.store(false, std::sync::atomic::Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(dir);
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
