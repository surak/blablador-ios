//! The API key: `BLABLADOR_API_KEY`, else the system keyring entry the desktop app uses
//! (service de.fz-juelich.blablador, account apiKey), else a file only the user can read. Where the key is
//! kept and how it is read back is [blablador-vault](../../shared/vault/src/lib.rs), the same code the
//! desktop app and the storage key use.

use blablador_vault::{Secret, Stored};
use std::sync::Mutex;

/// The key as it is known now. Cached so that a request doesn't read the keyring every time, and updated by
/// [`save`], so that a key given after a provider was built (say `/login` in the chat) is the one requests use:
/// without this, logging in mid-chat would keep failing until bla was restarted.
static LIVE: Mutex<Option<String>> = Mutex::new(None);

const ACCOUNT: &str = "apiKey";

/// The key's store: the keyring entry the desktop app uses, else `~/.bla/.apikey`.
fn secret() -> Secret {
    let secret = Secret::new(ACCOUNT, crate::util::bla_home().join(".apikey"));
    // A test build never touches the user's keyring: the Keychain asks the user (and the test waits on that
    // dialog), and a real key must not reach a fake server.
    if cfg!(test) {
        secret.no_keyring()
    } else {
        secret
    }
}

pub fn api_key() -> Option<String> {
    if let Some(key) = LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(key);
    }
    let key = resolve()?;
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.clone());
    Some(key)
}

fn resolve() -> Option<String> {
    if let Ok(key) = std::env::var("BLABLADOR_API_KEY") {
        if !key.trim().is_empty() {
            return Some(key.trim().to_string());
        }
    }
    // The tests never read the user's own key: a real key must not reach a fake server.
    if cfg!(test) {
        return None;
    }
    secret().read().filter(|key| !key.is_empty())
}

pub fn save(key: &str) -> Result<&'static str, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("no key given".into());
    }
    // Before anything can fail: whatever is running now must use the key the user just gave.
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.to_string());
    match secret().write(key)? {
        Stored::Keyring => Ok("the system keyring"),
        Stored::File(_) => Ok("~/.bla/.apikey (readable only by you)"),
    }
}

pub fn delete() {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    secret().delete();
}

/// Writes a file only the owner can read, as the desktop app does.
pub use blablador_vault::write_private;
