//! A quiet notice when a newer ThermalPrint is published. The Mac version is downloaded
//! by hand from GitHub, so it looks up the latest release at most once a day and offers a
//! button that opens the download page. Nothing is installed by itself, and a failed check
//! (offline, rate limited) is ignored until the next day. Linux and Windows update through
//! their package managers and the Microsoft Store, so they never check.
use crate::settings::Settings;
use std::{sync::mpsc, time::Duration};

/// Whether this build looks for new versions at all.
pub const ENABLED: bool = cfg!(target_os = "macos");

/// The page that lists the newest version and its downloads.
pub const RELEASE_PAGE: &str = "https://github.com/arios4k/thermalprint/releases/latest";
const RELEASE_API: &str = "https://api.github.com/repos/arios4k/thermalprint/releases/latest";
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

/// Looks up the latest release in the background and remembers what it found.
#[derive(Default)]
pub struct Checker {
    pending: Option<mpsc::Receiver<Option<String>>>,
}

impl Checker {
    /// Start a check when one is due, and take in a finished one. Returns true when the
    /// settings changed and should be saved.
    pub fn poll(&mut self, settings: &mut Settings, now_secs: u64) -> bool {
        if !ENABLED || !settings.check_for_updates {
            return false;
        }
        if let Some(pending) = &self.pending {
            return match pending.try_recv() {
                Ok(found) => {
                    self.pending = None;
                    match found {
                        Some(version) if version != settings.latest_release => {
                            settings.latest_release = version;
                            true
                        }
                        _ => false,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    false
                }
            };
        }
        if !check_due(settings.update_checked_at, now_secs) {
            return false;
        }
        // Count the attempt even if it fails, so an offline Mac tries again tomorrow.
        settings.update_checked_at = Some(now_secs);
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let _ = sender.send(fetch_latest());
            });
        if spawned.is_ok() {
            self.pending = Some(receiver);
        }
        true
    }

    /// The newer version to offer, if there is one and it was not set aside.
    pub fn available(settings: &Settings) -> Option<&str> {
        if !ENABLED || !settings.check_for_updates {
            return None;
        }
        let latest = settings.latest_release.as_str();
        (is_newer(env!("CARGO_PKG_VERSION"), latest) && latest != settings.dismissed_release)
            .then_some(latest)
    }
}

fn check_due(last: Option<u64>, now: u64) -> bool {
    // A clock set back in time counts as due, so a wrong date cannot stop checks forever.
    last.is_none_or(|last| now < last || now - last >= CHECK_EVERY_SECS)
}

/// The version number of the latest release, such as `1.3.0`, or `None` when it cannot be
/// read. macOS ships `curl`, so no network library is needed.
fn fetch_latest() -> Option<String> {
    let output = crate::process::output_within(
        std::process::Command::new("curl").args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "12",
            "--header",
            "Accept: application/vnd.github+json",
            "--user-agent",
            concat!("ThermalPrint/", env!("CARGO_PKG_VERSION")),
            RELEASE_API,
        ]),
        Duration::from_secs(15),
    )
    .ok()?;
    if !output.status.success() {
        tracing::debug!(
            "Update check failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        return None;
    }
    release_version(&output.stdout)
}

/// The version in a GitHub release answer, from a tag such as `v1.3.0`.
fn release_version(json: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
    }
    let release: Release = serde_json::from_slice(json).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    let version = release.tag_name.strip_prefix('v')?;
    parse(version).map(|_| version.to_owned())
}

fn parse(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| part.parse::<u64>().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

/// Whether `latest` is a later version than `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    matches!((parse(current), parse(latest)), (Some(current), Some(latest)) if latest > current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(is_newer("1.2.0", "1.10.0"));
        assert!(is_newer("1.2.0", "2.0.0"));
        assert!(is_newer("1.2.0", "1.2.1"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("1.2.0", "1.1.9"));
        assert!(!is_newer("1.2.0", ""));
        assert!(!is_newer("1.2.0", "1.3"));
        assert!(!is_newer("1.2.0", "1.3.0-beta"));
    }

    #[test]
    fn the_release_tag_gives_the_version() {
        let answer = br#"{"tag_name":"v1.3.0","draft":false,"prerelease":false,"name":"x"}"#;
        assert_eq!(release_version(answer).as_deref(), Some("1.3.0"));
        assert_eq!(
            release_version(br#"{"tag_name":"v1.3.0","prerelease":true}"#),
            None
        );
        assert_eq!(release_version(br#"{"tag_name":"windows-v1.3.0"}"#), None);
        assert_eq!(release_version(br#"{"message":"rate limited"}"#), None);
        assert_eq!(release_version(b"<html>"), None);
    }

    #[test]
    fn checks_run_at_most_once_a_day() {
        assert!(check_due(None, 1_000));
        assert!(!check_due(Some(1_000), 1_000 + CHECK_EVERY_SECS - 1));
        assert!(check_due(Some(1_000), 1_000 + CHECK_EVERY_SECS));
        assert!(check_due(Some(5_000), 1_000));
    }

    #[test]
    fn a_set_aside_or_older_release_is_not_offered() {
        let mut settings = Settings {
            latest_release: "99.0.0".into(),
            ..Settings::default()
        };
        assert_eq!(Checker::available(&settings), ENABLED.then_some("99.0.0"));
        settings.dismissed_release = "99.0.0".into();
        assert_eq!(Checker::available(&settings), None);
        settings.latest_release = env!("CARGO_PKG_VERSION").into();
        settings.dismissed_release.clear();
        assert_eq!(Checker::available(&settings), None);
        settings.latest_release = "99.0.0".into();
        settings.check_for_updates = false;
        assert_eq!(Checker::available(&settings), None);
    }

    #[test]
    fn a_disabled_or_recent_check_starts_nothing() {
        let mut checker = Checker::default();
        let mut settings = Settings {
            update_checked_at: Some(10_000),
            ..Settings::default()
        };
        assert!(!checker.poll(&mut settings, 10_001));
        assert!(checker.pending.is_none());
        settings.check_for_updates = false;
        assert!(!checker.poll(&mut settings, 10_000 + CHECK_EVERY_SECS));
        assert!(checker.pending.is_none());
    }
}
