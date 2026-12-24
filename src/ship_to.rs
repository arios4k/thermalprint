//! Find who a shipping label is addressed to, so a printed label can be filed under a name
//! you recognise: `2026-12-14_Jane_Doe.pdf`.
use std::path::Path;

/// The most characters kept from a name in a file name.
const MAX_NAME_CHARS: usize = 60;

/// The ship-to name on a label file, if one can be read. PDFs and ZPL files are read from
/// their text; pictures, and PDFs that hold only a picture, are read with Tesseract when it
/// is installed. Never fails: a label whose name cannot be read gives `None`.
pub fn name_in_file(path: &Path) -> Option<String> {
    if let Some(name) = text_lines(path).and_then(|lines| find_name(&lines)) {
        return Some(name);
    }
    // Many carrier PDFs (EasyPost, Vinted and others) hold only a picture of the label: read
    // their first page with OCR, as for a picture file.
    if is_pdf(path) {
        let page = crate::document::load(path, 0).ok()?;
        let dir = tempfile::tempdir().ok()?;
        let image = dir.path().join("page.png");
        page.image.save(&image).ok()?;
        return find_name(&ocr_lines(&image, "4")?);
    }
    None
}

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

fn text_lines(path: &Path) -> Option<Vec<String>> {
    if crate::zpl_import::is_zpl_path(path) {
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() as u64 > crate::zpl_import::MAX_BYTES {
            return None;
        }
        return Some(crate::zpl_import::field_text(&bytes));
    }
    if is_pdf(path) {
        return crate::document::pdf_text(path, 4)
            .inspect_err(|error| tracing::debug!(error=%error, "cannot read PDF text"))
            .ok();
    }
    ocr_lines(path, "4")
}

/// Read a picture's text with Tesseract, in its page layout mode `layout`. `None` when Tesseract is not installed or fails.
pub(crate) fn ocr_lines(path: &Path, layout: &str) -> Option<Vec<String>> {
    let mut command = std::process::Command::new("tesseract");
    command
        .arg(path)
        .args(["stdout", "-l", "eng", "--psm", layout]);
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

    /// Carrier PDFs that hold only a picture of the label are read with OCR.
    #[test]
    #[ignore = "requires Tesseract with English language data and PDFium or Poppler"]
    fn reads_a_picture_only_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let font = fontdue::Font::from_bytes(
            &include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf")[..],
            fontdue::FontSettings::default(),
        )
        .unwrap();
        let mut image = image::RgbImage::from_pixel(1200, 1800, image::Rgb([255; 3]));
        for (y, text) in [
            (400, "SHIP TO: BRIGIDA SANTANA"),
            (460, "3694 BROADWAY APT 3A"),
        ] {
            let mut x = 60;
            for c in text.chars() {
                let (metrics, bitmap) = font.rasterize(c, 40.0);
                for (index, value) in bitmap.into_iter().enumerate() {
                    image.put_pixel(
                        x + (index % metrics.width) as u32,
                        y + (index / metrics.width) as u32,
                        image::Rgb([255 - value; 3]),
                    );
                }
                x += metrics.advance_width.round() as u32;
            }
        }
        let pdf = dir.path().join("label.pdf");
        std::fs::write(
            &pdf,
            picture_pdf(&image::DynamicImage::from(image).to_luma8()),
        )
        .unwrap();
        assert_eq!(name_in_file(&pdf).as_deref(), Some("BRIGIDA SANTANA"));
    }

    /// A one-page 4 × 6 inch PDF that holds only `image`, like EasyPost's labels.
    fn picture_pdf(image: &image::GrayImage) -> Vec<u8> {
        use std::io::Write;
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(image.as_raw()).unwrap();
        let data = encoder.finish().unwrap();
        let content = b"q 288 0 0 432 0 0 cm /Im0 Do Q";
        let mut objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 432] /Contents 4 0 R /Resources << /XObject << /Im0 5 0 R >> >> >>".to_vec(),
        ];
        let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        stream.extend_from_slice(content);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
        let mut picture = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            image.width(),
            image.height(),
            data.len()
        )
        .into_bytes();
        picture.extend_from_slice(&data);
        picture.extend_from_slice(b"\nendstream");
        objects.push(picture);
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
        );
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn reads_zpl_field_text() {
        let zpl = b"^XA^FO10,10^FDSHIP TO:^FS^FO10,40^FDJane Doe^FS^FO10,70^FD1 Main St^FS^XZ";
        let lines = crate::zpl_import::field_text(zpl);
        assert_eq!(find_name(&lines).as_deref(), Some("Jane Doe"));
    }
}
