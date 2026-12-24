//! Import at print resolution; textures are derived separately by the UI.
use anyhow::{Context, Result, bail};
use image::{DynamicImage, RgbImage};
use pdfium_render::prelude::*;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;

pub const RENDER_DPI: u32 = 300;
const MAX_PIXELS: u64 = 45_000_000;
#[derive(Clone)]
pub struct Page {
    pub image: RgbImage,
    pub width_mm: f32,
    pub height_mm: f32,
    pub index: usize,
    pub count: usize,
    pub path: PathBuf,
}
pub(crate) fn opaque(image: DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u16;
        image::Rgb(std::array::from_fn(|i| {
            ((p[i] as u16 * a + 255 * (255 - a) + 127) / 255) as u8
        }))
    })
}
pub fn load(path: &Path, index: usize) -> Result<Page> {
    if std::fs::metadata(path)?.len() > 256 * 1024 * 1024 {
        bail!(
            "{}",
            crate::i18n::tr("Document exceeds the 256 MB import limit")
        );
    }
    if crate::zpl_import::is_zpl_path(path) {
        if std::fs::metadata(path)?.len() > crate::zpl_import::MAX_BYTES {
            bail!("{}", crate::i18n::tr("The ZPL file is larger than 16 MB"));
        }
        let label = crate::zpl_import::render(&std::fs::read(path)?, index)?;
        return Ok(Page {
            image: label.image,
            width_mm: label.width_mm,
            height_mm: label.height_mm,
            index,
            count: label.count,
            path: path.into(),
        });
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        #[cfg(windows)]
        return load_pdfium(path, index).context(crate::i18n::tr(
            "Cannot render PDF. Encrypted or damaged PDFs may need to be re-exported",
        ));
        #[cfg(unix)]
        {
            match load_pdfium(path, index) {
                Ok(page) => return Ok(page),
                Err(e) => {
                    tracing::debug!(error=%e,"PDFium unavailable or import failed; trying Poppler");
                }
            }
            return load_poppler(path,index).context(crate::i18n::tr("Cannot render PDF. Install libpdfium.so or Poppler utilities (pdfinfo and pdftoppm). Encrypted or damaged PDFs may need to be re-exported."));
        }
    }
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    limits.max_image_width = Some(20000);
    limits.max_image_height = Some(20000);
    reader.limits(limits);
    let img = reader
        .decode()
        .context(crate::i18n::tr("Unsupported or damaged image"))?;
    if img.width() as u64 * img.height() as u64 > MAX_PIXELS {
        bail!(
            "{}",
            crate::i18n::tr("Image exceeds the 45 megapixel limit")
        );
    }
    // Raster physical size is ambiguous; use 300 DPI and surface this in the UI.
    Ok(Page {
        width_mm: img.width() as f32 / 300. * 25.4,
        height_mm: img.height() as f32 / 300. * 25.4,
        image: opaque(img),
        index: 0,
        count: 1,
        path: path.into(),
    })
}
#[cfg(unix)]
fn load_pdfium(path: &Path, index: usize) -> Result<Page> {
    with_pdfium(|pdfium| render_pdf_page(pdfium, path, index))
}

/// Run `f` with a PDFium instance, bound from `THERMALPRINT_PDFIUM_DIR`, the Mac app bundle
/// or the system library.
#[cfg(unix)]
fn with_pdfium<T>(f: impl FnOnce(&Pdfium) -> Result<T>) -> Result<T> {
    let bindings = if let Some(dir) = std::env::var_os("THERMALPRINT_PDFIUM_DIR") {
        Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir))?
    } else if let Some(dir) = bundled_pdfium_dir() {
        Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&dir))?
    } else {
        Pdfium::bind_to_system_library()?
    };
    let pdfium = Pdfium::new(bindings);
    f(&pdfium)
}

/// The Mac app carries `libpdfium.dylib` in `ThermalPrint.app/Contents/Frameworks`, next to
/// the `MacOS` folder that holds the program.
#[cfg(unix)]
fn bundled_pdfium_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let dir = std::env::current_exe()
        .ok()?
        .parent()?
        .parent()?
        .join("Frameworks");
    dir.join(Pdfium::pdfium_platform_library_name())
        .is_file()
        .then_some(dir)
}

#[cfg(windows)]
fn load_pdfium(path: &Path, index: usize) -> Result<Page> {
    with_pdfium(|pdfium| render_pdf_page(pdfium, path, index))
}

/// Run `f` with the PDFium library that ships next to the program.
#[cfg(windows)]
fn with_pdfium<T>(f: impl FnOnce(&Pdfium) -> Result<T>) -> Result<T> {
    use std::sync::LazyLock;

    // pdfium-render installs process-wide bindings once. Its thread-safe feature
    // lets the import and automatic printing workers share the same instance.
    static PDFIUM: LazyLock<Result<Pdfium>> = LazyLock::new(|| {
        let directory = match std::env::var_os("THERMALPRINT_PDFIUM_DIR") {
            Some(directory) => PathBuf::from(directory),
            None => std::env::current_exe()?
                .parent()
                .context(crate::i18n::tr("Missing application directory"))?
                .to_path_buf(),
        };
        let bindings =
            Pdfium::bind_to_library(Pdfium::pdfium_platform_library_name_at_path(&directory))
                .context(crate::i18n::tr("Could not load PDFium"))?;
        Ok(Pdfium::new(bindings))
    });
    let pdfium = PDFIUM
        .as_ref()
        .map_err(|error| anyhow::anyhow!("{error:#}"))?;
    f(pdfium)
}

/// The text of the first `max_pages` pages of a PDF, line by line. Empty when the PDF holds
/// only pictures. Uses PDFium, or Poppler's `pdftotext` where PDFium is missing.
pub fn pdf_text(path: &Path, max_pages: usize) -> Result<Vec<String>> {
    let text = with_pdfium(|pdfium| {
        let doc = pdfium.load_pdf_from_file(path, None)?;
        let mut text = String::new();
        for page in doc.pages().iter().take(max_pages) {
            text.push_str(&page.text()?.all());
            text.push('\n');
        }
        Ok(text)
    });
    #[cfg(unix)]
    let text = text.or_else(|error| {
        tracing::debug!(error=%error, "PDFium unavailable; reading text with Poppler");
        let output = crate::process::output_within(
            Command::new("pdftotext")
                .args(["-f", "1", "-l", &max_pages.max(1).to_string()])
                .arg(path)
                .arg("-"),
            crate::process::QUERY_TIMEOUT,
        )?;
        anyhow::ensure!(
            output.status.success(),
            "pdftotext: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    });
    Ok(text?
        .lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect())
}

fn render_pdf_page(pdfium: &Pdfium, path: &Path, index: usize) -> Result<Page> {
    let doc = pdfium.load_pdf_from_file(path, None)?;
    let count = doc.pages().len() as usize;
    if index >= count {
        bail!("{}", crate::i18n::tr("Page is outside the document"));
    }
    let page = doc.pages().get(index.try_into()?)?;
    let width_mm = page.width().value / 72. * 25.4;
    let height_mm = page.height().value / 72. * 25.4;
    let w = (width_mm / 25.4 * RENDER_DPI as f32).ceil() as i32;
    let h = (height_mm / 25.4 * RENDER_DPI as f32).ceil() as i32;
    if w <= 0 || h <= 0 || w as u64 * h as u64 > MAX_PIXELS {
        bail!(
            "{}",
            crate::i18n::tr("PDF page exceeds the 45 megapixel render limit")
        );
    }
    let image = opaque(
        page.render_with_config(
            &PdfRenderConfig::new()
                .set_target_width(w)
                .set_target_height(h),
        )?
        .as_image()?,
    );
    Ok(Page {
        image,
        width_mm,
        height_mm,
        index,
        count,
        path: path.into(),
    })
}
#[cfg(unix)]
fn load_poppler(path: &Path, index: usize) -> Result<Page> {
    let path = std::fs::canonicalize(path)?;
    let info = crate::process::output_within(
        Command::new("pdfinfo").arg(&path).env("LC_ALL", "C"),
        crate::process::QUERY_TIMEOUT,
    )?;
    if !info.status.success() {
        bail!("pdfinfo: {}", String::from_utf8_lossy(&info.stderr));
    }
    let info = String::from_utf8_lossy(&info.stdout);
    let count = info
        .lines()
        .find_map(|l| l.strip_prefix("Pages:"))
        .context(crate::i18n::tr("PDF has no page count"))?
        .trim()
        .parse::<usize>()?;
    if index >= count {
        bail!("{}", crate::i18n::tr("Page is outside the document"));
    }
    // Query this page: mixed-size documents must not inherit page one's dimensions.
    let n = (index + 1).to_string();
    let info = crate::process::output_within(
        Command::new("pdfinfo")
            .args(["-f", &n, "-l", &n])
            .arg(&path)
            .env("LC_ALL", "C"),
        crate::process::QUERY_TIMEOUT,
    )?;
    let text = String::from_utf8_lossy(&info.stdout);
    let size = text
        .lines()
        .find(|l| l.contains(" size:") || l.starts_with("Page size:"))
        .context(crate::i18n::tr("Missing PDF page dimensions"))?;
    let dims = size
        .split_once("size:")
        .unwrap()
        .1
        .split_whitespace()
        .collect::<Vec<_>>();
    let mut width_mm = dims[0].parse::<f32>()? / 72. * 25.4;
    let mut height_mm = dims[2].parse::<f32>()? / 72. * 25.4;
    let rotation = text
        .lines()
        .find(|l| l.contains(" rot:"))
        .and_then(|l| l.split_whitespace().last())
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    if rotation.rem_euclid(180) == 90 {
        std::mem::swap(&mut width_mm, &mut height_mm);
    }
    if !width_mm.is_finite()
        || !height_mm.is_finite()
        || width_mm <= 0.
        || height_mm <= 0.
        || width_mm * height_mm / 25.4f32.powi(2) * (RENDER_DPI as f32).powi(2) > MAX_PIXELS as f32
    {
        bail!("{}", crate::i18n::tr("PDF page exceeds the render limit"));
    }
    let dir = tempfile::tempdir()?;
    let prefix = dir.path().join("page");
    let result = crate::process::output_within(
        Command::new("pdftoppm")
            .args(["-f", &n, "-l", &n, "-singlefile", "-r", "300", "-png"])
            .arg(&path)
            .arg(&prefix),
        crate::process::RENDER_TIMEOUT,
    )?;
    if !result.status.success() {
        bail!(
            "{}",
            crate::i18n::trf!(
                "PDF render failed: {value}",
                value = String::from_utf8_lossy(&result.stderr)
            )
        );
    }
    let image = image::open(prefix.with_extension("png"))?.to_rgb8();
    Ok(Page {
        image,
        width_mm,
        height_mm,
        index,
        count,
        path,
    })
}
