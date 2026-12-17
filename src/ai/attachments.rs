//! Files the person attaches to a chat message: pictures (a logo, a photo of a label),
//! PDFs, text, CSV and spreadsheets, and ZPL or TSPL label code. Each is sent the way the
//! provider reads it best: pictures as pictures, PDFs as documents to Claude and as text
//! plus a picture of the first page to the others, and everything else as text.
use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use std::path::{Path, PathBuf};

/// The largest file that can be attached.
pub const MAX_BYTES: u64 = 20_000_000;
/// The longest text sent from one file, in characters.
const MAX_TEXT: usize = 100_000;
/// Pictures are reduced to at most this many pixels on the longer side.
const MAX_PIXELS: u32 = 1568;
/// The most files on one message.
pub const MAX_FILES: usize = 10;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// A picture as PNG or JPEG data in base64.
    Image { media_type: String, base64: String },
    /// A PDF: the file itself in base64, its text, and a picture of its first page.
    Pdf {
        base64: String,
        text: String,
        first_page_png: Option<String>,
    },
    /// Text, CSV, a spreadsheet turned into CSV, or label code.
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub name: String,
    /// Where the file is on this computer, for AI command line tools.
    pub path: PathBuf,
    pub content: Content,
}

impl Attachment {
    /// A short type name for the chip shown before sending.
    pub fn kind(&self) -> &'static str {
        match self.content {
            Content::Image { .. } => "Picture",
            Content::Pdf { .. } => "PDF",
            Content::Text(_) => "Text",
        }
    }
}

const TEXT_EXTENSIONS: &[&str] = &[
    "txt",
    "md",
    "csv",
    "tsv",
    "json",
    "xml",
    "zpl",
    "zpl2",
    "prn",
    "tspl",
    "epl",
    "html",
    "log",
    "thermalprint",
];
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];

/// File types that can be attached, for the file chooser.
pub fn extensions() -> Vec<&'static str> {
    let mut all = vec!["pdf", "xlsx", "xls", "ods"];
    all.extend(IMAGE_EXTENSIONS);
    all.extend(TEXT_EXTENSIONS);
    all
}

fn shorten(mut text: String) -> String {
    if text.chars().count() > MAX_TEXT {
        text = text.chars().take(MAX_TEXT).collect();
        text.push_str("\n[…the rest of the file was left out]");
    }
    text
}

fn picture(image: image::DynamicImage) -> Result<String> {
    let image = if image.width().max(image.height()) > MAX_PIXELS {
        image.thumbnail(MAX_PIXELS, MAX_PIXELS)
    } else {
        image
    };
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png))
}

/// Read a file to attach. Files that cannot be sent are refused with a plain reason.
pub fn read(path: &Path) -> Result<Attachment> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let size = std::fs::metadata(path)
        .with_context(|| format!("Cannot open {name}"))?
        .len();
    ensure!(size <= MAX_BYTES, "{name} is larger than 20 MB");
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let content = if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
        let image = image::open(path)
            .with_context(|| format!("{name} is not a picture ThermalPrint can read"))?;
        Content::Image {
            media_type: "image/png".into(),
            base64: picture(image)?,
        }
    } else if extension == "pdf" {
        let bytes = std::fs::read(path)?;
        let text = crate::document::pdf_text(path, 20)
            .map(|lines| lines.join("\n"))
            .unwrap_or_default();
        let first_page_png = crate::document::load(path, 0)
            .ok()
            .and_then(|page| picture(image::DynamicImage::ImageRgb8(page.image)).ok());
        Content::Pdf {
            base64: base64::engine::general_purpose::STANDARD.encode(bytes),
            text: shorten(text),
            first_page_png,
        }
    } else if crate::batch::is_workbook(&name) {
        let bytes = std::fs::read(path)?;
        let mut text = String::new();
        for sheet in crate::batch::workbook_sheets(&bytes)? {
            let table = crate::batch::parse_workbook(&bytes, &sheet)?;
            text.push_str(&format!("Sheet: {sheet}\n{}\n", table.headers.join(",")));
            for row in &table.rows {
                text.push_str(&row.join(","));
                text.push('\n');
            }
        }
        Content::Text(shorten(text))
    } else if TEXT_EXTENSIONS.contains(&extension.as_str()) || extension.is_empty() {
        let bytes = std::fs::read(path)?;
        let text =
            String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("{name} is not a text file"))?;
        Content::Text(shorten(text))
    } else {
        bail!(
            "{name} cannot be attached. Attach pictures, PDFs, text, CSV, spreadsheets or ZPL files"
        )
    };
    Ok(Attachment {
        name,
        path: path.to_path_buf(),
        content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_text_and_label_code_are_read_and_other_files_refused() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("logo.png");
        image::RgbImage::from_pixel(3000, 1000, image::Rgb([0, 0, 0]))
            .save(&png)
            .unwrap();
        let logo = read(&png).unwrap();
        let Content::Image { base64, .. } = &logo.content else {
            panic!()
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64)
            .unwrap();
        let shrunk = image::load_from_memory(&bytes).unwrap();
        assert_eq!(shrunk.width(), MAX_PIXELS);
        let zpl = dir.path().join("label.zpl");
        std::fs::write(&zpl, "^XA^FO50,50^FDHello^FS^XZ").unwrap();
        assert_eq!(
            read(&zpl).unwrap().content,
            Content::Text("^XA^FO50,50^FDHello^FS^XZ".into())
        );
        let doc = dir.path().join("letter.docx");
        std::fs::write(&doc, b"PK").unwrap();
        assert!(
            read(&doc)
                .unwrap_err()
                .to_string()
                .contains("cannot be attached")
        );
    }
}
