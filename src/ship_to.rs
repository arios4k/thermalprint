//! Find who a shipping label is addressed to, so a printed label can be filed under a name
//! you recognise: `2026-12-14_Jane_Doe.pdf`.
use std::path::Path;

/// The most characters kept from a name in a file name.
const MAX_NAME_CHARS: usize = 60;

/// The ship-to name on a label file, if one can be read. PDFs and ZPL files are read from
/// their text; pictures are read with Tesseract when it is installed. Never fails: a label
/// whose name cannot be read gives `None`.
pub fn name_in_file(path: &Path) -> Option<String> {
    let lines = text_lines(path)?;
    find_name(&lines)
}

fn text_lines(path: &Path) -> Option<Vec<String>> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if crate::zpl_import::is_zpl_path(path) {
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() as u64 > crate::zpl_import::MAX_BYTES {
            return None;
        }
        return Some(crate::zpl_import::field_text(&bytes));
    }
    if extension == "pdf" {
        return crate::document::pdf_text(path, 4)
            .inspect_err(|error| tracing::debug!(error=%error, "cannot read PDF text"))
            .ok();
    }
    ocr_lines(path)
}

/// Read a picture's text with Tesseract. `None` when Tesseract is not installed or fails.
fn ocr_lines(path: &Path) -> Option<Vec<String>> {
    let mut command = std::process::Command::new("tesseract");
    command
        .arg(path)
        .args(["stdout", "-l", "eng", "--psm", "4"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output =
        crate::process::output_within(&mut command, std::time::Duration::from_secs(20)).ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    })
}

/// Find the recipient's name in a label's text: the words after "SHIP TO" (or "DELIVER TO",
/// or a lone "TO" as on some carriers' labels), on the same line or the next one.
pub fn find_name(lines: &[String]) -> Option<String> {
    // Stronger headings first, so a "TO" elsewhere on the label does not win over "SHIP TO".
    for headings in [
        &["SHIP TO", "SHIP-TO", "SHIPTO", "DELIVER TO"][..],
        &["TO"][..],
    ] {
        for (index, line) in lines.iter().enumerate() {
            let upper = line.to_uppercase();
            // "SHIP" and "TO:" are sometimes separate lines.
            let split_heading = headings.contains(&"SHIP TO")
                && upper.trim() == "SHIP"
                && lines.get(index + 1).is_some_and(|next| {
                    heading_rest(&next.to_uppercase(), next, &["TO"]).is_some()
                });
            let rest = if split_heading {
                lines.get(index + 1).and_then(|next| {
                    heading_rest(&next.to_uppercase(), next, &["TO"]).map(|rest| (rest, index + 2))
                })
            } else {
                heading_rest(&upper, line, headings).map(|rest| (rest, index + 1))
            };
            let Some((rest, next)) = rest else {
                continue;
            };
            let candidates = std::iter::once(rest).chain(lines.iter().skip(next).take(2).cloned());
            if let Some(name) = candidates.filter_map(|text| clean_name(&text)).next() {
                return Some(name);
            }
        }
    }
    None
}

/// The text after one of `headings` at the start of a line, past any ':' or '-'.
fn heading_rest(upper: &str, line: &str, headings: &[&str]) -> Option<String> {
    let trimmed_upper = upper.trim_start();
    let offset = upper.len() - trimmed_upper.len();
    headings.iter().find_map(|heading| {
        let after = trimmed_upper.strip_prefix(heading)?;
        // A whole word: "TO" must not match "TOTAL" or "TORONTO".
        if after.starts_with(|c: char| c.is_alphanumeric()) {
            return None;
        }
        // Upper-casing can change lengths for a few letters; fall back to the upper-case text.
        let start = offset + heading.len();
        let rest = line.get(start..).unwrap_or(after);
        Some(
            rest.trim_start_matches([' ', '\t', ':', '-', '.'])
                .trim()
                .to_owned(),
        )
    })
}

/// Whether `text` looks like a person's or company's name, and the name tidied up.
fn clean_name(text: &str) -> Option<String> {
    let text = text.trim();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
    // An address line or a tracking number, not a name.
    if letters < 2 || digits * 2 >= letters {
        return None;
    }
    Some(text.to_owned())
}

/// The file name stem for a processed label: `<date>_<name>`, with every run of whitespace
/// in the name made one underscore and characters that files cannot hold left out.
pub fn file_stem(date: &str, name: &str) -> Option<String> {
    let mut cleaned = String::new();
    let mut pending_space = false;
    for c in name.chars() {
        if c.is_whitespace() || c == '_' {
            pending_space = !cleaned.is_empty();
            continue;
        }
        if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            continue;
        }
        if pending_space {
            cleaned.push('_');
            pending_space = false;
        }
        cleaned.push(c);
    }
    let cleaned: String = cleaned.chars().take(MAX_NAME_CHARS).collect();
    // Windows does not allow a file name to end with a dot.
    let cleaned = cleaned.trim_end_matches(['.', '_']);
    (!cleaned.is_empty()).then(|| format!("{date}_{cleaned}"))
}

/// Today's date as it starts a processed label's name.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn finds_the_name_after_ship_to() {
        for (text, expected) in [
            (
                "FROM:\nACME STORE\nSHIP TO:\nJane Doe\n123 Main St",
                "Jane Doe",
            ),
            ("SHIP TO: John  Q. Public\n1 Elm Rd", "John  Q. Public"),
            ("SHIP\nTO:\nMaría López\n55 Calle Sol", "María López"),
            ("Deliver to - Ada Lovelace", "Ada Lovelace"),
            ("Total 3\nTO\nBob Smith\n4 Oak Ave", "Bob Smith"),
            // A heading followed by an address keeps looking only at the next lines.
            ("SHIP TO:\n\nRita Moreno", "Rita Moreno"),
        ] {
            assert_eq!(find_name(&lines(text)).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn prefers_ship_to_and_skips_numbers() {
        let text = "TO: 12345\nSHIP TO:\n1Z 999 AA1 0123 4567 84\nCarla Diaz";
        assert_eq!(find_name(&lines(text)).as_deref(), Some("Carla Diaz"));
        assert_eq!(find_name(&lines("TOTAL: 4\nTORONTO")), None);
        assert_eq!(find_name(&lines("No heading here")), None);
    }

    #[test]
    fn names_become_safe_file_names() {
        assert_eq!(
            file_stem("2026-12-14", "Jane  Doe").as_deref(),
            Some("2026-12-14_Jane_Doe")
        );
        assert_eq!(
            file_stem("2026-12-14", " A/B: C*D\tE. ").as_deref(),
            Some("2026-12-14_AB_CD_E")
        );
        assert_eq!(file_stem("2026-12-14", "?*/"), None);
        let long = "x".repeat(200);
        assert_eq!(
            file_stem("2026-12-14", &long).unwrap().len(),
            "2026-12-14_".len() + MAX_NAME_CHARS
        );
    }

    #[test]
    fn reads_zpl_field_text() {
        let zpl = b"^XA^FO10,10^FDSHIP TO:^FS^FO10,40^FDJane Doe^FS^FO10,70^FD1 Main St^FS^XZ";
        let lines = crate::zpl_import::field_text(zpl);
        assert_eq!(find_name(&lines).as_deref(), Some("Jane Doe"));
    }
}
