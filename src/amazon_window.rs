//! Amazon's website in a window of its own, for "Return an item to Amazon".
//!
//! The person signs in and opens the return there. Only when they press "Use this return" is
//! the open page scrolled through, a picture taken of its code, and its words read, which give
//! the product's name without the mistakes of reading letters from a picture. A PDF label they
//! download there is saved in Downloads and handed over instead. ThermalPrint never reads any
//! other page, what is typed in one, or the sign-in.
//!
//! The window is a process of its own: the system's web view needs a main thread to itself, and
//! a problem in a web page cannot take the open label with it. The picture, or the path of the
//! PDF, comes back through a pipe, so the picture is never a file.
use crate::return_page::Page;
use anyhow::{Context, Result};
use image::DynamicImage;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What the person chose in the window.
pub enum Chosen {
    /// The page as it was shown, and its words when they could be read.
    Picture(DynamicImage, Option<Page>),
    /// A label they downloaded.
    File(PathBuf),
}

/// Whether this system can show the window.
pub fn available() -> bool {
    system::available()
}

/// Open the window and wait for the choice. `None` when it was closed without choosing.
pub fn take(site: &str) -> Result<Option<Chosen>> {
    open(site).context(crate::i18n::tr(
        "The Amazon window could not be used. Close it and try again",
    ))
}

fn open(site: &str) -> Result<Option<Chosen>> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([OPTION, site])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut answer = Vec::new();
    let read = child
        .stdout
        .take()
        .context("no pipe")?
        .read_to_end(&mut answer);
    let status = child.wait()?;
    read?;
    if !status.success() {
        anyhow::bail!("the window ended with {status}");
    }
    if answer.is_empty() {
        return Ok(None);
    }
    if let Some(path) = answer.strip_prefix(FILE) {
        // SAFETY: the same program wrote these bytes with `as_encoded_bytes`.
        let path = unsafe { std::ffi::OsString::from_encoded_bytes_unchecked(path.to_vec()) };
        return Ok(Some(Chosen::File(path.into())));
    }
    let (page, picture) = split(&answer);
    Ok(Some(Chosen::Picture(
        image::load_from_memory(picture)?,
        page,
    )))
}

/// Handle `--amazon-window STORE` when it is what the program was started with. Returns the
/// exit code to use, or `None` for a normal start.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(OPTION) {
        return None;
    }
    crate::i18n::init();
    let site = crate::return_label::amazon_site(args.get(2).map_or("", String::as_str));
    Some(match system::run(site) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Cannot show Amazon: {error:#}");
            1
        }
    })
}

const OPTION: &str = "--amazon-window";
/// What the answer starts with when it is the path of a downloaded label.
const FILE: &[u8] = b"file:";

/// What the window sends back: the label, or the page's words and its picture. Nothing when it
/// was closed without choosing.
fn answer(file: Option<&Path>, words: &[u8], picture: &[u8]) -> Vec<u8> {
    match file {
        Some(file) => [FILE, file.as_os_str().as_encoded_bytes()].concat(),
        None if picture.is_empty() => Vec::new(),
        None => [words, picture].concat(),
    }
}

/// The page's words, one line of JSON when there are any, and the picture after them. A
/// picture never starts with a brace.
fn split(answer: &[u8]) -> (Option<Page>, &[u8]) {
    let Some(end) = answer
        .starts_with(b"{")
        .then(|| answer.iter().position(|byte| *byte == b'\n'))
        .flatten()
    else {
        return (None, answer);
    };
    let page = serde_json::from_slice(&answer[..end])
        .inspect_err(|error| tracing::warn!("Cannot read the page's words: {error}"))
        .ok();
    (page, &answer[end + 1..])
}

/// Where a downloaded label goes: a new file, never outside the folder.
fn download_path(folder: &Path, suggested: &str) -> PathBuf {
    let stem = Path::new(suggested)
        .file_stem()
        .map_or("Amazon return label".into(), |stem| stem.to_string_lossy());
    let mut path = folder.join(format!("{stem}.pdf"));
    let mut count = 1;
    while path.exists() {
        count += 1;
        path = folder.join(format!("{stem} ({count}).pdf"));
    }
    path
}

/// Where to save a label downloaded in the window.
fn new_download(suggested: &str) -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    let folder = dirs.download_dir().unwrap_or(dirs.home_dir());
    Some(download_path(folder, suggested))
}

/// The page to show first: the orders of this store.
fn start_page(site: &str) -> String {
    test_page().unwrap_or_else(|| crate::return_label::orders_page(site))
}

/// The page that tests/amazon_window.rs opens instead of Amazon. It is used as soon as it has
/// loaded, with nobody there to press the button. Released builds never look for it.
fn test_page() -> Option<String> {
    cfg!(debug_assertions)
        .then(|| std::env::var("THERMALPRINT_AMAZON_TEST").ok())
        .flatten()
}

/// The script that brings the next picture that can be the code into view and reads the page.
/// `before` is null, or the `state` it gave last time.
fn page_script(before: &serde_json::Value) -> String {
    format!(
        "const before = {before};\n{}",
        include_str!("amazon_window/page.js")
    )
}

/// What to do after a picture was taken.
enum Next {
    /// It has the code.
    Done,
    /// Another part of the page can still have it: go on from this state.
    Further(serde_json::Value),
    /// Keep the window open and say why this page cannot be used.
    Stay(&'static str),
}

fn next(words: &[u8], picture: &[u8]) -> Next {
    let Ok(picture) = image::load_from_memory(picture) else {
        return Next::Done;
    };
    let error = match crate::qr_reader::read(&crate::document::opaque(picture)) {
        Ok(_) => return Next::Done,
        Err(error) => error,
    };
    let why = if crate::qr_reader::is_several(&error) {
        crate::i18n::tr(
            "There is more than one QR code here. Scroll to show only the one you want, then try again.",
        )
    } else if let Some(page) = split(words).0.filter(|page| page.more) {
        return Next::Further(page.state);
    } else {
        crate::i18n::tr(
            "There is no QR code on this page. Open the return that shows it, then try again.",
        )
    };
    if test_page().is_some() {
        eprintln!("{why}");
        std::process::exit(1);
    }
    Next::Stay(why)
}

/// The address without its query, which can hold order numbers and sign-in tokens.
fn shown_address(uri: &str) -> &str {
    uri.split(['?', '#']).next().unwrap_or_default()
}

#[cfg(target_os = "linux")]
#[path = "amazon_window/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "amazon_window/macos.rs"]
mod system;
#[cfg(windows)]
#[path = "amazon_window/windows.rs"]
mod system;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_shows_the_site_but_no_order_details() {
        assert_eq!(
            shown_address("https://www.amazon.com/spr/returns/prep?orderId=1#x"),
            "https://www.amazon.com/spr/returns/prep"
        );
        assert_eq!(shown_address(""), "");
    }

    #[test]
    fn only_its_own_option_opens_the_window() {
        assert_eq!(run_from_args(&["thermalprint".into()]), None);
        assert_eq!(
            run_from_args(&["thermalprint".into(), "label.pdf".into()]),
            None
        );
    }

    #[test]
    fn a_label_a_picture_and_nothing_are_told_apart() {
        assert_eq!(answer(None, b"{}\n", b""), b"");
        assert_eq!(answer(None, b"{}\n", b"\x89PNG"), b"{}\n\x89PNG");
        assert_eq!(
            answer(Some(Path::new("a b.pdf")), b"", b""),
            b"file:a b.pdf"
        );
    }

    #[test]
    fn the_words_and_the_picture_are_told_apart() {
        let words = br#"{"width":2,"height":1,"texts":[],"pictures":[],"others":["a\nb"]}"#;
        let (page, picture) = split(b"\x89PNG\n{");
        assert!(page.is_none() && picture == b"\x89PNG\n{");
        let answer = [&words[..], b"\n\x89PNG\n"].concat();
        let (page, picture) = split(&answer);
        assert!(page.is_some() && picture == b"\x89PNG\n");
    }

    #[test]
    fn a_downloaded_label_is_a_new_pdf_in_its_folder() {
        let base = tempfile::tempdir().unwrap();
        let named = |suggested: &str| download_path(base.path(), suggested);
        assert_eq!(named("../../label.pdf"), base.path().join("label.pdf"));
        assert_eq!(named("print"), base.path().join("print.pdf"));
        assert_eq!(named(""), base.path().join("Amazon return label.pdf"));
        std::fs::write(named("label.pdf"), "").unwrap();
        assert_eq!(named("label.pdf"), base.path().join("label (2).pdf"));
    }
}
