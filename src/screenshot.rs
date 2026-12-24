//! Ask the system's own screenshot tool for a picture of the part of the screen a person
//! selects. ThermalPrint never captures the screen by itself.
use anyhow::{Context, Result};
use image::DynamicImage;

/// Open the screenshot tool and wait for the picture. `None` when it was cancelled.
pub fn take() -> Result<Option<DynamicImage>> {
    system::take().context(crate::i18n::tr(
        "The screenshot tool could not be used. Take a screenshot yourself, then paste it here",
    ))
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use std::{
        collections::HashMap,
        path::{Path, PathBuf},
        time::{Duration, Instant, SystemTime},
    };
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::{OwnedObjectPath, OwnedValue, Value},
    };

    pub fn take() -> Result<Option<DynamicImage>> {
        let asked = SystemTime::now();
        let path = match ask(&Connection::session()?)? {
            Answer::Picture(path) => path,
            Answer::Cancelled => return Ok(None),
            Answer::Nothing => {
                // GNOME 46 answers this way both for Cancel and when it looks for the picture
                // a moment before it is saved, so see whether one appears.
                let folder = directories::UserDirs::new()
                    .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf));
                let Some(path) =
                    folder.and_then(|folder| appears(&folder, asked, Duration::from_secs(2)))
                else {
                    return Ok(None);
                };
                path
            }
        };
        // The desktop's tool may keep its picture, as it does for any other screenshot.
        open(&path, Duration::from_secs(5)).map(Some)
    }

    #[derive(Debug, PartialEq)]
    pub(super) enum Answer {
        Picture(PathBuf),
        Cancelled,
        /// The tool ended without naming a picture.
        Nothing,
    }

    /// The newest PNG picture saved after `since` in `folder` or a folder in it, such as
    /// Screenshots, whose name depends on the language.
    pub(super) fn appears(folder: &Path, since: SystemTime, patience: Duration) -> Option<PathBuf> {
        let start = Instant::now();
        loop {
            let entries = |folder: &Path| {
                std::fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .filter_map(|entry| Some(entry.ok()?.path()))
                    .collect::<Vec<_>>()
            };
            let mut files = entries(folder);
            let inside: Vec<_> = files
                .iter()
                .filter(|path| path.is_dir())
                .flat_map(|path| entries(path))
                .collect();
            files.extend(inside);
            let newest = files
                .into_iter()
                .filter(|path| {
                    path.extension()
                        .is_some_and(|ending| ending.eq_ignore_ascii_case("png"))
                })
                .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
                .filter(|(saved, _)| *saved >= since)
                .max();
            if let Some((_, path)) = newest {
                return Some(path);
            }
            if start.elapsed() >= patience {
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Open the picture, which the tool may still be writing when it answers.
    pub(super) fn open(path: &Path, patience: Duration) -> Result<DynamicImage> {
        let start = Instant::now();
        loop {
            let picture = image::ImageReader::open(path)
                .and_then(image::ImageReader::with_guessed_format)
                .map_err(anyhow::Error::from)
                .and_then(|reader| Ok(reader.decode()?));
            match picture {
                Err(_) if start.elapsed() < patience => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                result => return result.context("the picture could not be opened"),
            }
        }
    }

    /// The desktop portal: GNOME, KDE and others show their own tool, also on Wayland and
    /// for the Snap.
    pub(super) fn ask(connection: &Connection) -> Result<Answer> {
        const PORTAL: &str = "org.freedesktop.portal.Desktop";
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let token = format!("thermalprint_{}_{count}", std::process::id());
        let sender = connection
            .unique_name()
            .context("no name on the session bus")?
            .trim_start_matches(':')
            .replace('.', "_");
        // The answer can come before the call returns, so listen where it will be sent.
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request =
            |path: String| Proxy::new(connection, PORTAL, path, "org.freedesktop.portal.Request");
        let mut answers = request(path.clone())?.receive_signal("Response")?;
        let options = HashMap::from([
            ("handle_token", Value::from(token.as_str())),
            ("interactive", Value::from(true)),
        ]);
        let handle: OwnedObjectPath = Proxy::new(
            connection,
            PORTAL,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
        )?
        .call("Screenshot", &("", options))?;
        if handle.as_str() != path {
            answers = request(handle.to_string())?.receive_signal("Response")?;
        }
        let answer = answers.next().context("the screenshot tool closed")?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
        match code {
            0 => {
                let uri = results.get("uri").context("no picture was returned")?;
                Ok(Answer::Picture(file_path(uri.downcast_ref::<&str>()?)?))
            }
            1 => Ok(Answer::Cancelled),
            _ => {
                tracing::info!("The screenshot tool answered {code}: {results:?}");
                Ok(Answer::Nothing)
            }
        }
    }

    /// The path in a `file://` address, where spaces and other letters are written as %20.
    pub(super) fn file_path(uri: &str) -> Result<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let path = uri.strip_prefix("file://").context("not a file")?;
        let mut bytes = Vec::with_capacity(path.len());
        let mut rest = path.as_bytes();
        while let [first, tail @ ..] = rest {
            let code = (*first == b'%')
                .then(|| std::str::from_utf8(tail.get(..2)?).ok())
                .flatten()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            bytes.push(code.unwrap_or(*first));
            rest = if code.is_some() { &tail[2..] } else { tail };
        }
        Ok(std::ffi::OsString::from_vec(bytes).into())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn take() -> Result<Option<DynamicImage>> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("screenshot.png");
        // Without -x it plays the usual shutter sound; Esc leaves no file.
        std::process::Command::new("/usr/sbin/screencapture")
            .args(["-i", "-t", "png"])
            .arg(&path)
            .status()?;
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(image::open(&path)?))
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;

    /// The Snipping Tool does not say when it is cancelled, so stop waiting after a while.
    const PATIENCE: Duration = Duration::from_secs(90);

    pub fn take() -> Result<Option<DynamicImage>> {
        // SAFETY: takes no arguments and only reads a counter.
        let changes = || unsafe { GetClipboardSequenceNumber() };
        let mut seen = changes();
        std::process::Command::new("explorer.exe")
            .arg("ms-screenclip:")
            .spawn()?;
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(150));
            let now = changes();
            if now == seen {
                continue;
            }
            // The picture is put on the clipboard; it can be busy for a moment.
            let picture = arboard::Clipboard::new().and_then(|mut c| c.get_image());
            match picture {
                Ok(picture) => {
                    let (width, height) = (picture.width as u32, picture.height as u32);
                    let picture =
                        image::RgbaImage::from_raw(width, height, picture.bytes.into_owned())
                            .context("the picture is incomplete")?;
                    return Ok(Some(picture.into()));
                }
                Err(arboard::Error::ClipboardOccupied) => {}
                Err(_) => seen = now,
            }
        }
        Ok(None)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    use super::*;

    pub fn take() -> Result<Option<DynamicImage>> {
        anyhow::bail!("no screenshot tool is known for this system")
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::system::{Answer, appears, ask, file_path, open};
    use std::{
        collections::HashMap,
        io::BufRead,
        path::Path,
        process::{Child, Command, Stdio},
    };
    use zbus::{
        blocking::connection::Builder,
        zvariant::{OwnedObjectPath, OwnedValue, Value},
    };

    #[test]
    fn file_addresses_become_paths() {
        for (uri, path) in [
            ("file:///tmp/a.png", "/tmp/a.png"),
            (
                "file:///home/a/Im%C3%A1genes/Screenshot%20from%201%25.png",
                "/home/a/Imágenes/Screenshot from 1%.png",
            ),
            ("file:///tmp/odd%2", "/tmp/odd%2"),
        ] {
            assert_eq!(file_path(uri).unwrap(), Path::new(path));
        }
        assert!(file_path("https://example.com/a.png").is_err());
    }

    /// GNOME 46 says there is no picture about 0.1 seconds before it saves it.
    #[test]
    fn a_picture_saved_after_the_answer_is_found() {
        use std::time::{Duration, SystemTime};
        let folder = tempfile::tempdir().unwrap();
        let shots = folder.path().join("Capturas de pantalla");
        std::fs::create_dir(&shots).unwrap();
        std::fs::write(shots.join("old.png"), "old").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let asked = SystemTime::now();
        // Cancelled: nothing new, and older pictures are left alone.
        assert_eq!(
            appears(folder.path(), asked, Duration::from_millis(200)),
            None
        );
        let new = shots.join("Screenshot from 2026-12-24 06-53-48.png");
        let late = new.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            std::fs::write(late, "new").unwrap();
        });
        let found = appears(folder.path(), asked, Duration::from_secs(3));
        assert_eq!(found, Some(new));
        writer.join().unwrap();
    }

    #[test]
    fn a_picture_still_being_written_is_waited_for() {
        use std::time::Duration;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("page.png");
        assert!(open(&path, Duration::ZERO).is_err());
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(40, 30)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        let late = path.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::write(late, bytes).unwrap();
        });
        let picture = open(&path, Duration::from_secs(5)).unwrap();
        assert_eq!((picture.width(), picture.height()), (40, 30));
        writer.join().unwrap();
    }

    struct Bus(Child);
    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Answers like the desktop portal, before its call even returns.
    struct Portal(u32);
    #[zbus::interface(name = "org.freedesktop.portal.Screenshot")]
    impl Portal {
        async fn screenshot(
            &self,
            _parent: &str,
            options: HashMap<String, OwnedValue>,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] connection: &zbus::Connection,
        ) -> OwnedObjectPath {
            assert!(bool::try_from(&options["interactive"]).unwrap());
            let sender = header.sender().unwrap().trim_start_matches(':');
            let token: &str = options["handle_token"].downcast_ref().unwrap();
            let path = format!(
                "/org/freedesktop/portal/desktop/request/{}/{token}",
                sender.replace('.', "_")
            );
            let results = HashMap::from([("uri", Value::from("file:///tmp/my%20page.png"))]);
            connection
                .emit_signal(
                    None::<&str>,
                    path.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(self.0, results),
                )
                .await
                .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    #[test]
    fn the_portal_gives_a_picture_or_says_it_was_cancelled() {
        // Unlike with --session, no service of the computer is started on this bus, such as
        // the desktop's own portal.
        let folder = tempfile::tempdir().unwrap();
        let config = folder.path().join("bus.conf");
        std::fs::write(
            &config,
            r#"<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen>
            <policy context="default"><allow send_destination="*" eavesdrop="true"/>
            <allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"#,
        )
        .unwrap();
        let child = Command::new("dbus-daemon")
            .arg("--config-file")
            .arg(&config)
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn();
        let mut bus = match child {
            Ok(child) => Bus(child),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => panic!("Cannot start the private test bus: {error}"),
        };
        let mut address = String::new();
        std::io::BufReader::new(bus.0.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim();
        let client = Builder::address(address).unwrap().build().unwrap();
        assert!(ask(&client).is_err(), "there is no portal yet");
        for (code, expected) in [
            (0, Answer::Picture("/tmp/my page.png".into())),
            (1, Answer::Cancelled),
            (2, Answer::Nothing),
        ] {
            let portal = Builder::address(address)
                .unwrap()
                .name("org.freedesktop.portal.Desktop")
                .unwrap()
                .serve_at("/org/freedesktop/portal/desktop", Portal(code))
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(ask(&client).unwrap(), expected);
            drop(portal);
        }
    }
}
