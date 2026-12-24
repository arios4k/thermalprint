//! Read a QR code from a picture and keep an exact copy of it.
//!
//! A code from a shop or carrier must scan the same after it is printed again, so the copy
//! keeps the data stored in the code itself (its codewords, size, and error correction),
//! not just the text a reader shows. The printed code is redrawn sharp from that data.
use crate::design::{QrCopy, QrLevel};
use anyhow::{Context, Result, bail};
use base64::Engine as _;
use image::{RgbImage, imageops};
use rxing::{
    Binarizer, BinaryBitmap, DecodeHints, Luma8LuminanceSource, RXingResult,
    RXingResultMetadataType as Meta, RXingResultMetadataValue as Value, Reader,
    common::{GlobalHistogramBinarizer, HybridBinarizer},
    multi::{MultipleBarcodeReader, qrcode::QRCodeMultiReader},
    qrcode::QRCodeReader,
};

/// Pictures are searched at about these sizes (longest side in pixels). Phone photos read
/// better scaled down, and small screenshots scaled up.
const SIDES: [u32; 4] = [1600, 1000, 2600, 600];
/// How far a small picture is enlarged.
const MAX_ENLARGE: f32 = 3.;
/// Codes drawn with separate dots only read once the dots run together: the longest side to
/// scale to, and how much to blur.
const DOTS: [(u32, f32); 5] = [(600, 5.), (600, 3.), (300, 4.), (300, 2.), (600, 8.)];

const SEVERAL: &str = "The picture has more than one QR code. Select only one return and try again";

/// Whether [`read`] failed because there was more than one code, not none.
pub fn is_several(error: &anyhow::Error) -> bool {
    error.to_string() == crate::i18n::tr(SEVERAL)
}

/// The one QR code in `image`.
pub fn read(image: &RgbImage) -> Result<QrCopy> {
    read_at(image).map(|(copy, _)| copy)
}

/// The one QR code in `image` and its middle, as fractions of the width and height.
pub fn read_at(image: &RgbImage) -> Result<(QrCopy, (f32, f32))> {
    let gray = imageops::grayscale(image);
    let longest = gray.width().max(gray.height()).max(1);
    // The picture as it is comes first: it is the sharpest.
    let mut sides = vec![longest.min(4000)];
    for side in SIDES {
        let side = side.min((longest as f32 * MAX_ENLARGE) as u32);
        if !sides.contains(&side) {
            sides.push(side);
        }
    }
    let tries = sides.into_iter().map(|side| (side, 0.)).chain(DOTS);
    for (side, blur) in tries {
        let scale = side as f32 / longest as f32;
        let mut scaled = if side == longest {
            gray.clone()
        } else {
            imageops::resize(
                &gray,
                ((gray.width() as f32 * scale).round() as u32).max(1),
                ((gray.height() as f32 * scale).round() as u32).max(1),
                imageops::FilterType::Triangle,
            )
        };
        if blur > 0. {
            scaled = imageops::blur(&scaled, blur);
        }
        for inverted in [false, true] {
            let mut luma = scaled.clone();
            if inverted {
                imageops::invert(&mut luma);
            }
            let mut found: Vec<(QrCopy, (f32, f32))> = Vec::new();
            for result in search(luma) {
                if let Ok(copy) = copy_of(&result)
                    && !found.iter().any(|(other, _)| *other == copy)
                {
                    found.push((copy, middle(&result, scaled.dimensions())));
                }
            }
            match found.len() {
                0 => {}
                1 => return Ok(found.remove(0)),
                _ => bail!("{}", crate::i18n::tr(SEVERAL)),
            }
        }
    }
    bail!(
        "{}",
        crate::i18n::tr(
            "No QR code could be read in this picture. Select the whole code, with the white border around it, and try again"
        )
    )
}

fn middle(result: &RXingResult, (width, height): (u32, u32)) -> (f32, f32) {
    // The first three points are the large squares: bottom left, top left and top right.
    // Halfway between the first and the third is the middle of the code.
    match result.getPoints() {
        [a, _, c, ..] => (
            (a.x + c.x) / 2. / width as f32,
            (a.y + c.y) / 2. / height as f32,
        ),
        _ => (0.5, 0.5),
    }
}

fn search(luma: image::GrayImage) -> Vec<RXingResult> {
    let (width, height) = luma.dimensions();
    let source = || Luma8LuminanceSource::new(luma.as_raw().clone(), width, height).ok();
    let mut found = source()
        .map(|s| search_with(&mut BinaryBitmap::new(HybridBinarizer::new(s))))
        .unwrap_or_default();
    if found.is_empty()
        && let Some(source) = source()
    {
        found = search_with(&mut BinaryBitmap::new(GlobalHistogramBinarizer::new(
            source,
        )));
    }
    found
}

fn search_with<B: Binarizer>(bitmap: &mut BinaryBitmap<B>) -> Vec<RXingResult> {
    let hints = DecodeHints {
        TryHarder: Some(true),
        ..Default::default()
    };
    match QRCodeMultiReader::new().decode_multiple_with_hints(bitmap, &hints) {
        Ok(found) if !found.is_empty() => found,
        _ => QRCodeReader::new()
            .decode_with_hints(bitmap, &hints)
            .into_iter()
            .collect(),
    }
}

fn copy_of(result: &RXingResult) -> Result<QrCopy> {
    let level = match result
        .getRXingResultMetadata()
        .get(&Meta::ERROR_CORRECTION_LEVEL)
    {
        Some(Value::ErrorCorrectionLevel(level)) => match level.as_str() {
            // The reader gives the two bits stored in the code, not the letter.
            "1" | "L" => QrLevel::Low,
            "0" | "M" => QrLevel::Medium,
            "3" | "Q" => QrLevel::Quartile,
            "2" | "H" => QrLevel::High,
            _ => bail!("unknown error correction level"),
        },
        _ => bail!("missing error correction level"),
    };
    let codewords = result.getRawBytes();
    // Every size holds a different number of codewords, so the count gives the size.
    let version = (1..=40)
        .find(|&version| capacity(version, level) == Some(codewords.len()))
        .context("unknown QR code size")?;
    Ok(QrCopy {
        version,
        level,
        codewords: base64::engine::general_purpose::STANDARD.encode(codewords),
        text: result.getText().to_owned(),
    })
}

/// How many data codewords a QR code of this version and level holds.
fn capacity(version: i16, level: QrLevel) -> Option<usize> {
    qrcode::bits::Bits::new(qrcode::Version::Normal(version))
        .max_len(crate::design_render::qr_ec_level(level))
        .ok()
        .map(|bits| bits / 8)
}

/// A redrawn copy: its modules row by row (true is dark), and how many are in a row.
pub fn modules(copy: &QrCopy) -> Result<(Vec<bool>, usize)> {
    let codewords = base64::engine::general_purpose::STANDARD
        .decode(&copy.codewords)
        .ok()
        .filter(|codewords| {
            (1..=40).contains(&copy.version)
                && capacity(copy.version, copy.level) == Some(codewords.len())
        })
        .context(crate::i18n::tr("The copied QR code is damaged"))?;
    let version = qrcode::Version::Normal(copy.version);
    let level = crate::design_render::qr_ec_level(copy.level);
    let (data, correction) = qrcode::ec::construct_codewords(&codewords, version, level)
        .context(crate::i18n::tr("The copied QR code is damaged"))?;
    let mut canvas = qrcode::canvas::Canvas::new(version, level);
    canvas.draw_all_functional_patterns();
    canvas.draw_data(&data, &correction);
    Ok((
        dark(canvas.apply_best_mask().into_colors()),
        version.width() as usize,
    ))
}

/// Which modules are dark.
pub(crate) fn dark(colors: Vec<qrcode::Color>) -> Vec<bool> {
    colors
        .into_iter()
        .map(|color| color == qrcode::Color::Dark)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use qrcode::{EcLevel, QrCode, Version, bits::Bits};

    fn picture(code: &QrCode, module: u32, dark: [u8; 3], light: [u8; 3]) -> RgbImage {
        let width = code.width() as u32;
        let side = (width + 8) * module;
        RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = (x / module, y / module);
            let inside = (4..width + 4).contains(&x) && (4..width + 4).contains(&y);
            Rgb(
                if inside && code[(x as usize - 4, y as usize - 4)] == qrcode::Color::Dark {
                    dark
                } else {
                    light
                },
            )
        })
    }
    fn plain(code: &QrCode, module: u32) -> RgbImage {
        picture(code, module, [0; 3], [255; 3])
    }
    fn redraw(copy: &QrCopy) -> RgbImage {
        let (dark, width) = modules(copy).unwrap();
        let side = (width as u32 + 8) * 4;
        RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 4) as usize, (y / 4) as usize);
            let inside = (4..width + 4).contains(&x) && (4..width + 4).contains(&y);
            Rgb([if inside && dark[(y - 4) * width + x - 4] {
                0
            } else {
                255
            }; 3])
        })
    }

    #[test]
    fn a_copy_is_the_same_code_module_for_module() {
        for (text, level) in [
            ("A", EcLevel::L),
            ("AMZN-RETURN-DxR4tKq2RRMA", EcLevel::M),
            ("https://example.com/r?id=1234567890&t=abcDEF", EcLevel::Q),
            ("{\"rma\":\"D1\",\"carrier\":\"UPS\"}", EcLevel::H),
        ] {
            let code = QrCode::with_error_correction_level(text, level).unwrap();
            let copy = read(&plain(&code, 5)).unwrap();
            assert_eq!(copy.text, text);
            assert_eq!(
                modules(&copy).unwrap(),
                (dark(code.to_colors()), code.width())
            );
        }
    }

    /// What a reader shows as text can hide details: raw bytes, the character set marker,
    /// and mixed segments. All of them must survive.
    #[test]
    fn binary_data_and_mixed_segments_are_kept() {
        let mut bits = Bits::new(Version::Normal(6));
        bits.push_eci_designator(26).unwrap();
        bits.push_numeric_data(b"0012345678901234").unwrap();
        bits.push_alphanumeric_data(b"RMA-77 $").unwrap();
        bits.push_byte_data(&[0, 1, 2, 0x80, 0xff, 0xfe, 0x1d, b'x'])
            .unwrap();
        bits.push_terminator(EcLevel::M).unwrap();
        let code = QrCode::with_bits(bits, EcLevel::M).unwrap();
        let copy = read(&plain(&code, 4)).unwrap();
        assert_eq!(
            modules(&copy).unwrap(),
            (dark(code.to_colors()), code.width())
        );
        assert_eq!(read(&redraw(&copy)).unwrap(), copy);
    }

    #[test]
    fn every_size_and_level_round_trips() {
        for version in [1i16, 2, 7, 10, 14, 20, 27, 40] {
            for level in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
                let code =
                    QrCode::with_version(format!("V{version}"), Version::Normal(version), level)
                        .unwrap();
                let copy = read(&plain(&code, 4)).unwrap();
                assert_eq!(
                    modules(&copy).unwrap().0,
                    dark(code.to_colors()),
                    "{version}"
                );
            }
        }
    }

    #[test]
    fn screenshots_with_other_content_dark_mode_tilt_and_blur_are_read() {
        let code = QrCode::new("https://example.com/returns/114-5551234-7654321").unwrap();
        let mut phone = RgbImage::from_pixel(1170, 2532, Rgb([255; 3]));
        for y in (200..700).step_by(40) {
            for x in 60..900 {
                if (x / 7) % 3 != 0 {
                    for row in 0..14 {
                        phone.put_pixel(x, y + row, Rgb([40, 44, 52]));
                    }
                }
            }
        }
        imageops::overlay(&mut phone, &plain(&code, 14), 300, 900);
        let expected = read(&phone).unwrap();
        assert_eq!(modules(&expected).unwrap().0, dark(code.to_colors()));

        let dark = picture(&code, 6, [240; 3], [18, 18, 20]);
        assert_eq!(read(&dark).unwrap(), expected);
        let small = plain(&code, 2);
        assert_eq!(read(&small).unwrap(), expected);
        let blurred = imageops::blur(&plain(&code, 8), 3.);
        assert_eq!(read(&blurred).unwrap(), expected);
        let tilted = crate::straighten::image(&plain(&code, 8), 11.);
        assert_eq!(read(&tilted).unwrap(), expected);
    }

    #[test]
    fn codes_drawn_with_dots_are_read() {
        for text in [
            "DxR4tKq2RRMA",
            "https://example.com/returns/114-5551234-7654321?carrier=1&code=DxR4tKq2RRMA",
        ] {
            let code = QrCode::new(text).unwrap();
            for module in [8, 14, 24] {
                let mut image = plain(&code, module);
                let middle = module as f32 / 2.;
                for (x, y, pixel) in image.enumerate_pixels_mut() {
                    let from_middle = |at: u32| (at % module) as f32 + 0.5 - middle;
                    if from_middle(x).hypot(from_middle(y)) > middle {
                        *pixel = Rgb([255; 3]);
                    }
                }
                let copy = read(&image).unwrap();
                assert_eq!(modules(&copy).unwrap().0, dark(code.to_colors()));
            }
        }
    }

    #[test]
    fn pictures_without_one_clear_code_explain_why() {
        let blank = RgbImage::from_pixel(300, 300, Rgb([255; 3]));
        assert!(read(&blank).unwrap_err().to_string().contains("No QR code"));
        let mut two = RgbImage::from_pixel(900, 420, Rgb([255; 3]));
        for (i, text) in ["FIRST CODE", "SECOND CODE"].iter().enumerate() {
            let code = QrCode::new(text).unwrap();
            imageops::overlay(&mut two, &plain(&code, 10), 20 + 440 * i as i64, 40);
        }
        let error = read(&two).unwrap_err().to_string();
        assert!(error.contains("more than one"), "{error}");
    }

    #[test]
    fn a_damaged_copy_is_refused() {
        let code = QrCode::new("ok").unwrap();
        let mut copy = read(&plain(&code, 5)).unwrap();
        copy.version = 2;
        assert!(modules(&copy).is_err());
        copy.version = 99;
        assert!(modules(&copy).is_err());
    }
}
