//! API keys live in the operating system's credential store (Windows Credential Manager,
//! the macOS Keychain, or the Secret Service on Linux), never in the settings file or the
//! logs. When the store cannot be used (some Linux desktops and confined packages have
//! none), a key is kept in memory for this session only and the person is told so.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

const SERVICE: &str = "ThermalPrint AI";

static SESSION: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

fn session() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(test))]
fn entry(provider_id: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, provider_id).ok()
}

/// Where a saved key ended up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// In the operating system's credential store.
    Keychain,
    /// Only in memory until ThermalPrint quits: the credential store is unavailable.
    SessionOnly,
}

/// Save (or with an empty key, remove) the key for a provider.
pub fn save(provider_id: &str, key: &str) -> Stored {
    let key = key.trim();
    if key.is_empty() {
        remove(provider_id);
        return Stored::Keychain;
    }
    session().insert(provider_id.to_owned(), key.to_owned());
    #[cfg(not(test))]
    if let Some(entry) = entry(provider_id) {
        match entry.set_password(key) {
            Ok(()) => return Stored::Keychain,
            Err(error) => tracing::warn!(%error, "The credential store refused the AI key"),
        }
    }
    #[cfg(test)]
    let _ = SERVICE;
    Stored::SessionOnly
}

/// Hold a key in memory only, without touching the credential store (documentation
/// screenshots use a made-up key).
pub fn remember_for_session(provider_id: &str, key: &str) {
    session().insert(provider_id.to_owned(), key.to_owned());
}

/// The key for a provider, if one was saved.
pub fn load(provider_id: &str) -> Option<String> {
    if let Some(key) = session().get(provider_id) {
        return Some(key.clone());
    }
    #[cfg(not(test))]
    if let Some(key) = entry(provider_id).and_then(|e| e.get_password().ok()) {
        session().insert(provider_id.to_owned(), key.clone());
        return Some(key);
    }
    None
}

pub fn remove(provider_id: &str) {
    session().remove(provider_id);
    #[cfg(not(test))]
    if let Some(entry) = entry(provider_id) {
        let _ = entry.delete_credential();
    }
}

/// The key shortened for display, such as `sk-a…9f2c`, so it can be recognised but not read.
pub fn masked(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() <= 8 {
        return "•".repeat(chars.len());
    }
    let start: String = chars[..4].iter().collect();
    let end: String = chars[chars.len() - 4..].iter().collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_saved_read_masked_and_removed() {
        assert_eq!(
            save("test-provider", " sk-ant-1234567890abcd "),
            Stored::SessionOnly
        );
        assert_eq!(
            load("test-provider").as_deref(),
            Some("sk-ant-1234567890abcd")
        );
        assert_eq!(masked("sk-ant-1234567890abcd"), "sk-a…abcd");
        assert_eq!(masked("short"), "•••••");
        save("test-provider", "");
        assert_eq!(load("test-provider"), None);
    }
}
