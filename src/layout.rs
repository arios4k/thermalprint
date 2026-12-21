use crate::{
    detection::Crop,
    document::Page,
    settings::{Scale, Settings},
};
use anyhow::{Result, bail, ensure};
use image::{
    RgbImage,
    imageops::{self, FilterType},
};
#[derive(Clone)]
pub struct Output {
    pub image: RgbImage,
    pub warnings: Vec<String>,
    pub clipped: bool,
    pub width_mm: f32,
    pub height_mm: f32,
    pub dpi: u32,
}
const CLIPPED_WARNING: &str = "Content is {exceeds} for the printable area. Printing is blocked. Use Fit, rotate, reduce scale, or choose larger paper.";

impl Output {
    pub fn clipping_message(&self) -> Option<&str> {
        // The clipping warning ends the same way whatever it measured, in every language.
        let ending = crate::i18n::tr(CLIPPED_WARNING)
            .split("{exceeds}")
            .last()
            .unwrap_or_default();
        self.warnings
            .iter()
            .find(|warning| warning.ends_with(ending))
            .map(String::as_str)
    }

    pub fn mm_to_pixels(mm: f32, dpi: u32) -> i64 {
        (f64::from(mm) * f64::from(dpi) / 25.4).round() as i64
    }

    /// Scale a complete page to the selected media without cropping or stretching its content.
    pub fn fit_to_media(&self, width_mm: f32, height_mm: f32) -> Result<Output> {
        ensure!(
            width_mm.is_finite()
                && height_mm.is_finite()
                && (10.0..=500.0).contains(&width_mm)
                && (10.0..=500.0).contains(&height_mm),
            "{}",
            crate::i18n::tr("Printer media dimensions are invalid")
        );
        if self.width_mm == width_mm && self.height_mm == height_mm {
            return Ok(self.clone());
        }
        let width = Self::mm_to_pixels(width_mm, self.dpi).max(1) as u32;
        let height = Self::mm_to_pixels(height_mm, self.dpi).max(1) as u32;
        ensure!(
            width as u64 * height as u64 <= MAX_OUTPUT_PIXELS,
            "{}",
            crate::i18n::trf!(
                "The output is too large at {dpi} DPI. Choose a lower resolution",
                dpi = self.dpi
            )
        );
        let factor = (width as f32 / self.image.width() as f32)
            .min(height as f32 / self.image.height() as f32);
        let fitted_width = (self.image.width() as f32 * factor)
            .round()
            .max(1.0)
            .min(width as f32) as u32;
        let fitted_height = (self.image.height() as f32 * factor)
            .round()
            .max(1.0)
            .min(height as f32) as u32;
        let fitted = imageops::resize(
            &self.image,
            fitted_width,
            fitted_height,
            FilterType::Lanczos3,
        );
        let mut image = RgbImage::from_pixel(width, height, image::Rgb([255; 3]));
        imageops::overlay(
            &mut image,
            &fitted,
            ((width - fitted_width) / 2) as i64,
            ((height - fitted_height) / 2) as i64,
        );
        Ok(Output {
            image,
            width_mm,
            height_mm,
            ..self.clone()
        })
    }

    /// Move the content by a printer-alignment offset (millimeters), keeping the page size.
    /// Content pushed past an edge is cut off; the vacated strip stays white.
    pub fn shifted(&self, dx_mm: f32, dy_mm: f32) -> Output {
        let to_dots = |mm: f32| Self::mm_to_pixels(mm, self.dpi);
        let (dx, dy) = (to_dots(dx_mm), to_dots(dy_mm));
        if dx == 0 && dy == 0 {
            return self.clone();
        }
        let mut image = RgbImage::from_pixel(
            self.image.width(),
            self.image.height(),
            image::Rgb([255; 3]),
        );
        imageops::overlay(&mut image, &self.image, dx, dy);
        Output {
            image,
            ..self.clone()
        }
    }
}
/// The most pixels one printed page may have: enough for US Legal paper at 600 DPI.
pub const MAX_OUTPUT_PIXELS: u64 = 45_000_000;
pub fn render(page: &Page, crop: Crop, s: &Settings) -> Result<Output> {
    if ![s.width_mm, s.height_mm, s.margin_mm, s.scale_percent]
        .iter()
        .all(|v| v.is_finite())
        || !(10.0..=500.0).contains(&s.width_mm)
        || !(10.0..=500.0).contains(&s.height_mm)
        || ![203, 300, 600].contains(&s.dpi)
        || s.margin_mm < 0.
        || s.scale_percent <= 0.
    {
        bail!("{}", crate::i18n::tr("Invalid paper or scaling settings"));
    }
    let width = (s.width_mm / 25.4 * s.dpi as f32).round() as u32;
    let height = (s.height_mm / 25.4 * s.dpi as f32).round() as u32;
    if width as u64 * height as u64 > MAX_OUTPUT_PIXELS {
        bail!(
            "{}",
            crate::i18n::trf!(
                "The output is too large at {dpi} DPI. Choose a lower resolution",
                dpi = s.dpi
            )
        );
    }
    let margin = (s.margin_mm / 25.4 * s.dpi as f32).round() as u32;
    if margin * 2 >= width || margin * 2 >= height {
        bail!("{}", crate::i18n::tr("Margins leave no printable area"));
    }
    let turned;
    let page = if crate::straighten::normalized(crop.angle) == 0. {
        page
    } else {
        turned = crate::straighten::page(page, crop.angle);
        &turned
    };
    let (x, y, w, h) = crop.pixels(page.image.width(), page.image.height());
    let source = imageops::crop_imm(&page.image, x, y, w, h).to_image();
    let mut mm_w = page.width_mm * w as f32 / page.image.width() as f32;
    let mut mm_h = page.height_mm * h as f32 / page.image.height() as f32;
    let source = match s.rotation {
        90 => {
            std::mem::swap(&mut mm_w, &mut mm_h);
            imageops::rotate90(&source)
        }
        180 => imageops::rotate180(&source),
        270 => {
            std::mem::swap(&mut mm_w, &mut mm_h);
            imageops::rotate270(&source)
        }
        _ => source,
    };
    let available_w = width - margin * 2;
    let available_h = height - margin * 2;
    let fit = (available_w as f32 / source.width() as f32)
        .min(available_h as f32 / source.height() as f32);
    let factor = match s.scale {
        Scale::Fit => fit,
        Scale::Actual => mm_w / 25.4 * s.dpi as f32 / source.width() as f32,
        Scale::Custom => {
            mm_w / 25.4 * s.dpi as f32 / source.width() as f32 * s.scale_percent / 100.
        }
    };
    let target_w = (source.width() as f32 * factor).round().max(1.) as u32;
    let target_h = (source.height() as f32 * factor).round().max(1.) as u32;
    let overflow_w = target_w.saturating_sub(available_w);
    let overflow_h = target_h.saturating_sub(available_h);
    let clipped = overflow_w > 0 || overflow_h > 0;
    let mut warnings = vec![];
    if clipped {
        let width_mm = overflow_w as f32 * 25.4 / s.dpi as f32;
        let height_mm = overflow_h as f32 * 25.4 / s.dpi as f32;
        let exceeds = match (overflow_w > 0, overflow_h > 0) {
            (true, true) => crate::i18n::trf!(
                "{width_mm} mm too wide and {height_mm} mm too tall",
                width_mm = format!("{:.1}", width_mm),
                height_mm = format!("{:.1}", height_mm)
            ),
            (true, false) => crate::i18n::trf!(
                "{width_mm} mm too wide",
                width_mm = format!("{:.1}", width_mm)
            ),
            (false, true) => crate::i18n::trf!(
                "{height_mm} mm too tall",
                height_mm = format!("{:.1}", height_mm)
            ),
            (false, false) => unreachable!(),
        };
        warnings.push(crate::i18n::fill(CLIPPED_WARNING, &[("exceeds", &exceeds)]));
    }
    let physical_scale = (target_w as f32 / s.dpi as f32 * 25.4) / mm_w;
    if physical_scale < 0.8 {
        warnings.push(crate::i18n::trf!("Content is reduced to {value}% of its source size. Small text and barcode modules may become unreadable.", value = format!("{:.0}", physical_scale*100.)));
    }
    if factor > 1.05 {
        warnings.push(crate::i18n::tr("Source pixels are enlarged. Increasing resolution cannot recover missing barcode detail.").into());
    }
    if !page
        .path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        warnings.push(crate::i18n::tr("Image physical size is estimated at 300 DPI. Verify dimensions when using Actual size.").into());
    }
    let mut canvas = RgbImage::from_pixel(width, height, image::Rgb([255; 3]));
    // Avoid unbounded intermediate allocations for oversized actual/custom layouts.
    if !clipped {
        let mut resized = if source.dimensions() == (target_w, target_h) {
            source
        } else {
            imageops::resize(&source, target_w, target_h, FilterType::Lanczos3)
        };
        if s.enhance {
            for p in resized.pixels_mut() {
                let l =
                    (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
                *p = image::Rgb([if l < 160 { 0 } else { 255 }; 3]);
            }
            warnings.push(
                crate::i18n::tr(
                    "Black-and-white thresholding is enabled. Inspect fine bars before printing.",
                )
                .into(),
            );
        }
        // Imported labels print exactly as laid out: the designer's optional footer is never
        // added to them.
        imageops::overlay(
            &mut canvas,
            &resized,
            ((width - target_w) / 2) as i64,
            ((height - target_h) / 2) as i64,
        );
    }
    let _ = mm_h;
    Ok(Output {
        image: canvas,
        warnings,
        clipped,
        width_mm: s.width_mm,
        height_mm: s.height_mm,
        dpi: s.dpi,
    })
}

#[cfg(test)]
mod shift_tests {
    use super::*;

    fn dot_output() -> Output {
        let mut image = RgbImage::from_pixel(203, 203, image::Rgb([255; 3]));
        image.put_pixel(100, 100, image::Rgb([0; 3]));
        Output {
            image,
            warnings: vec![],
            clipped: false,
            width_mm: 25.4,
            height_mm: 25.4,
            dpi: 203,
        }
    }

    #[test]
    fn shifting_moves_content_by_the_requested_millimeters() {
        // 1 mm at 203 DPI is about 8 dots.
        let moved = dot_output().shifted(1., -1.);
        assert_eq!(moved.image.get_pixel(108, 92).0, [0; 3]);
        assert_eq!(moved.image.get_pixel(100, 100).0, [255; 3]);
        assert_eq!(moved.image.dimensions(), (203, 203));
    }

    #[test]
    fn zero_shift_is_a_plain_copy_and_large_shifts_cut_content() {
        assert_eq!(
            dot_output().shifted(0., 0.).image.get_pixel(100, 100).0,
            [0; 3]
        );
        let gone = dot_output().shifted(100., 0.);
        assert!(gone.image.pixels().all(|p| p.0 == [255; 3]));
    }

    #[test]
    fn fitting_matches_media_size_without_stretching_page_aspect_ratio() {
        let mut output = dot_output();
        output.width_mm = 25.4;
        output.height_mm = 25.4;
        let fitted = output.fit_to_media(50.8, 25.4).unwrap();
        assert_eq!(fitted.image.dimensions(), (406, 203));
        assert_eq!(fitted.image.get_pixel(201, 100).0, [0; 3]);
        assert_eq!((fitted.width_mm, fitted.height_mm), (50.8, 25.4));
    }
}
