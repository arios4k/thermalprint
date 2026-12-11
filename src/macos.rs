//! macOS integration that has no counterpart in the window library: files opened from
//! Finder, Dock clicks on a hidden app, the system language, and start at login.
//!
//! Finder does not pass a double-clicked `.thermalprint` file as a program argument. It
//! launches the app (or finds the running one) and sends an "open documents" Apple
//! event. The handlers below queue those files, and the app picks them up each frame.
use anyhow::{Context, Result};
use objc2::{
    ClassType, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject},
    sel,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSLocale, NSNotification, NSNotificationCenter,
    NSObjectProtocol, NSString,
};
use std::{path::PathBuf, sync::Mutex};

/// Something Finder or the Dock asked the running app to do.
#[derive(Debug, PartialEq)]
pub enum Request {
    /// Show the window, for example after a Dock click while it was hidden.
    Show,
    /// Show the window and open this file.
    Open(PathBuf),
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// The requests that arrived since the last call, oldest first.
pub fn take_requests() -> Vec<Request> {
    REQUESTS
        .lock()
        .map(|mut requests| std::mem::take(&mut *requests))
        .unwrap_or_default()
}

fn push(request: Request) {
    if let Ok(mut requests) = REQUESTS.lock() {
        requests.push(request);
    }
}

/// Four-character Apple event codes, from `AE/AERegistry.h` and `AE/AppleEvents.h`.
const fn code(text: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*text)
}
const CORE_EVENT_CLASS: u32 = code(b"aevt");
const OPEN_DOCUMENTS: u32 = code(b"odoc");
const REOPEN_APPLICATION: u32 = code(b"rapp");
const DIRECT_OBJECT: u32 = code(b"----");

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ThermalPrintAppleEvents"]
    struct AppleEvents;

    unsafe impl NSObjectProtocol for AppleEvents {}

    impl AppleEvents {
        /// AppKit installs its own handlers while launching; replace them just after.
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn will_finish_launching(&self, _notification: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            for (event, selector) in [
                (OPEN_DOCUMENTS, sel!(openDocuments:withReply:)),
                (REOPEN_APPLICATION, sel!(reopen:withReply:)),
            ] {
                // SAFETY: `self` lives for the whole process (see `install`), and the
                // selector names a method of this class with the handler signature.
                unsafe {
                    let _: () = msg_send![
                        &*manager,
                        setEventHandler: self,
                        andSelector: selector,
                        forEventClass: CORE_EVENT_CLASS,
                        andEventID: event
                    ];
                }
            }
        }

        #[unsafe(method(openDocuments:withReply:))]
        fn open_documents(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let files: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            let Some(files) = files else {
                push(Request::Show);
                return;
            };
            let count = files.numberOfItems();
            let mut opened = false;
            // A list descriptor counts from 1; a single file is not a list.
            let items: Vec<_> = if count > 0 {
                (1..=count).filter_map(|i| files.descriptorAtIndex(i)).collect()
            } else {
                vec![files]
            };
            for item in items {
                if let Some(path) = item.fileURLValue().and_then(|url| url.path()) {
                    push(Request::Open(PathBuf::from(path.to_string())));
                    opened = true;
                }
            }
            if !opened {
                push(Request::Show);
            }
        }

        #[unsafe(method(reopen:withReply:))]
        fn reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            push(Request::Show);
        }
    }
);

/// Start listening for Finder and Dock requests. Call once, on the main thread, before
/// the event loop starts.
pub fn install() {
    // SAFETY: plain allocation and initialization of an NSObject subclass without ivars.
    let handler: Retained<AppleEvents> = unsafe { msg_send![AppleEvents::class(), new] };
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    // SAFETY: the observer is kept alive for the rest of the process below, and the
    // selector takes one NSNotification argument.
    unsafe {
        center.addObserver_selector_name_object(
            &handler,
            sel!(applicationWillFinishLaunching:),
            Some(&name),
            None::<&AnyObject>,
        );
    }
    // The notification center and Apple event manager do not keep their targets alive.
    std::mem::forget(handler);
}

/// The first language in System Settings → General → Language & Region, such as `es-US`.
/// Apps started from Finder get no `LANG`, so this is where macOS keeps the choice.
pub fn preferred_language() -> Option<String> {
    NSLocale::preferredLanguages()
        .firstObject()
        .map(|language| language.to_string())
}

/// Apps opened from Finder get a short `PATH` without Homebrew's folders, where Tesseract
/// (for Assist Crop) and Poppler are installed. Add them, after the folders already there.
/// Call at the start of `main`, before any other thread runs.
pub fn add_homebrew_to_path() {
    let path = with_homebrew(std::env::var_os("PATH").unwrap_or_default());
    // SAFETY: called first thing in `main`, while the process has a single thread.
    unsafe { std::env::set_var("PATH", path) };
}

fn with_homebrew(path: std::ffi::OsString) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .collect();
    for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !dirs.iter().any(|known| known == std::path::Path::new(dir)) {
            dirs.push(dir.into());
        }
    }
    std::env::join_paths(dirs).unwrap_or(path)
}

const AGENT_LABEL: &str = "org.thermalprint.ThermalPrint";

/// Start ThermalPrint in the background at login with a per-user LaunchAgent, which
/// macOS lists under System Settings → General → Login Items.
pub fn set_autostart(enabled: bool) -> Result<()> {
    let agents = directories::BaseDirs::new()
        .context(crate::i18n::tr("No desktop configuration folder"))?
        .home_dir()
        .join("Library/LaunchAgents");
    let path = agents.join(format!("{AGENT_LABEL}.plist"));
    if !enabled {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    let program = std::env::current_exe()?;
    std::fs::create_dir_all(&agents)?;
    let mut out = tempfile::NamedTempFile::new_in(&agents)?;
    use std::io::Write;
    out.write_all(launch_agent(&program.to_string_lossy()).as_bytes())?;
    out.persist(path)?;
    Ok(())
}

fn launch_agent(program: &str) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{AGENT_LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{}</string>
		<string>--background</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#,
        escape(program)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_event_codes_match_the_system_headers() {
        assert_eq!(CORE_EVENT_CLASS, 0x6165_7674);
        assert_eq!(OPEN_DOCUMENTS, 0x6F64_6F63);
        assert_eq!(DIRECT_OBJECT, 0x2D2D_2D2D);
    }

    #[test]
    fn requests_are_taken_once_in_order() {
        push(Request::Show);
        push(Request::Open("/tmp/a & b.thermalprint".into()));
        let taken = take_requests();
        assert!(taken.ends_with(&[
            Request::Show,
            Request::Open("/tmp/a & b.thermalprint".into())
        ]));
        assert!(take_requests().is_empty());
    }

    #[test]
    fn homebrew_folders_are_added_once_after_the_existing_ones() {
        assert_eq!(
            with_homebrew("/usr/bin:/bin".into()),
            std::ffi::OsString::from("/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin")
        );
        assert_eq!(
            with_homebrew("/usr/local/bin:/usr/bin".into()),
            std::ffi::OsString::from("/usr/local/bin:/usr/bin:/opt/homebrew/bin")
        );
    }

    #[test]
    fn launch_agent_escapes_the_program_path() {
        let plist = launch_agent("/Applications/A&B <test>.app/Contents/MacOS/thermalprint");
        assert!(plist.contains("A&amp;B &lt;test&gt;.app"));
        assert!(plist.contains("<string>--background</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }

    #[test]
    fn the_handler_class_registers_with_the_objective_c_runtime() {
        install();
        assert_eq!(
            AppleEvents::class().name().to_str().unwrap(),
            "ThermalPrintAppleEvents"
        );
    }
}
