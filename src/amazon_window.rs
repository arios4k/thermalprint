//! Amazon's website in a window of its own, for "Return an item to Amazon".
//!
//! The person signs in and opens the return there. Only when they press "Use this return" is
//! the open page scrolled through, a picture taken of its code, and its words read, which give
//! the product's name without the mistakes of reading letters from a picture. A PDF label they
//! download there is saved in Downloads and handed over instead. ThermalPrint never reads any
//! other page, what is typed in one, or the sign-in.
//!
//! The window is a process of its own: GTK needs a main thread to itself, and a problem in
//! a web page cannot take the open label with it. The picture, or the path of the PDF, comes
//! back through a pipe, so the picture is never a file.
use crate::return_page::Page;
use anyhow::{Context, Result};
use image::DynamicImage;
use std::path::PathBuf;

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
    system::take(site).context(crate::i18n::tr(
        "The Amazon window could not be used. Open your orders in your browser and take a screenshot instead",
    ))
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

/// The address without its query, which can hold order numbers and sign-in tokens.
#[cfg(any(target_os = "linux", test))]
fn shown_address(uri: &str) -> &str {
    uri.split(['?', '#']).next().unwrap_or_default()
}

#[cfg(target_os = "linux")]
mod system;

#[cfg(not(target_os = "linux"))]
mod system {
    use super::*;

    pub fn available() -> bool {
        false
    }
    pub fn take(_site: &str) -> Result<Option<Chosen>> {
        anyhow::bail!("not available on this system")
    }
    pub fn run(_site: &str) -> Result<()> {
        anyhow::bail!("not available on this system")
    }
}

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
}
