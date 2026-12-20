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

/// Windows Credential Manager holds at most 2,560 bytes per entry, and sign-in tokens can
/// be longer, so a long secret is split over numbered entries (`name`, `name#1`, …).
const PIECE: usize = 1000;
const MAX_PIECES: usize = 16;

/// Save a secret of any length, such as a service's sign-in tokens. Returns where it went.
pub fn save_long(name: &str, secret: &str) -> Stored {
    remove_long(name);
    if secret.is_empty() {
        return Stored::Keychain;
    }
    let chars: Vec<char> = secret.chars().collect();
    let pieces: Vec<String> = chars.chunks(PIECE).map(|c| c.iter().collect()).collect();
    let mut stored = Stored::Keychain;
    for (index, piece) in pieces.iter().enumerate().take(MAX_PIECES) {
        let value = if index == 0 {
            format!("{}:{piece}", pieces.len())
        } else {
            piece.clone()
        };
        if save(&piece_name(name, index), &value) == Stored::SessionOnly {
            stored = Stored::SessionOnly;
        }
    }
    stored
}

/// A secret saved with [`save_long`].
pub fn load_long(name: &str) -> Option<String> {
    let first = load(&piece_name(name, 0))?;
    let (count, start) = first.split_once(':')?;
    let count: usize = count.parse().ok()?;
    let mut secret = start.to_owned();
    for index in 1..count.min(MAX_PIECES) {
        secret.push_str(&load(&piece_name(name, index))?);
    }
    Some(secret)
}

pub fn remove_long(name: &str) {
    let count = load(&piece_name(name, 0))
        .and_then(|first| {
            first
                .split_once(':')
                .and_then(|(n, _)| n.parse::<usize>().ok())
        })
        .unwrap_or(1);
    for index in 0..count.clamp(1, MAX_PIECES) {
        remove(&piece_name(name, index));
    }
}

fn piece_name(name: &str, index: usize) -> String {
    if index == 0 {
        name.to_owned()
    } else {
        format!("{name}#{index}")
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

    #[test]
    fn long_secrets_are_split_and_joined_again() {
        let secret: String = (0..2600)
            .map(|i| char::from(b'a' + (i % 26) as u8))
            .collect();
        save_long("test-long", &secret);
        assert_eq!(load("test-long#2").map(|p| p.len()), Some(600));
        assert_eq!(load_long("test-long").as_deref(), Some(secret.as_str()));
        save_long("test-long", "short");
        assert_eq!(load_long("test-long").as_deref(), Some("short"));
        assert_eq!(load("test-long#1"), None);
        remove_long("test-long");
        assert_eq!(load_long("test-long"), None);
    }
}
