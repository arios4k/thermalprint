//! Compare barcodes decoded from the source page and the raster prepared for printing.
use crate::detection::Crop;
use anyhow::Result;
use image::{Pixel, RgbImage};
use rxing::{
    Exceptions, RXingResult,
    helpers::{detect_in_luma_with_hints, detect_multiple_in_luma_with_hints},
};
use std::collections::HashSet;

pub(crate) struct Report {
    pub matched: usize,
    pub missing: usize,
    pub locations: Vec<Crop>,
}

pub(crate) fn compare(original: &RgbImage, prepared: &RgbImage) -> Result<Report> {
    let source = decode(original)?;
    let mut report = Report {
        matched: 0,
        missing: 0,
        locations: Vec::new(),
    };
    if source.is_empty() {
        return Ok(report);
    }
    let printed = decode(prepared)?;
    let printed: HashSet<_> = printed.iter().map(identity).collect();
    let mut seen = HashSet::new();
    for code in &source {
        let key = identity(code);
        if printed.contains(&key) {
            report.matched += usize::from(seen.insert(key));
        } else {
            report.missing += usize::from(seen.insert(key));
            if let Some(location) = location(code, original) {
                report.locations.push(location);
            }
        }
    }
    Ok(report)
}

fn identity(code: &RXingResult) -> (rxing::BarcodeFormat, &str, &[u8]) {
    (*code.getBarcodeFormat(), code.getText(), code.getRawBytes())
}

fn decode(image: &RgbImage) -> Result<Vec<RXingResult>> {
    let luma = image.pixels().map(|pixel| pixel.to_luma()[0]).collect();
    let mut hints = rxing::DecodeHints {
        AssumeGs1: Some(true),
        ..Default::default()
    };
    match detect_multiple_in_luma_with_hints(luma, image.width(), image.height(), &mut hints) {
        Ok(mut results) => {
            results.retain(|code| confirm_scanline(image, code));
            Ok(results)
        }
        Err(Exceptions::NotFoundException(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// A decoder can find an accidental 1D pattern on a row through printed text.
/// Require the same value on separate parallel rows through the same area.
fn confirm_scanline(image: &RgbImage, code: &RXingResult) -> bool {
    let [a, b] = code.getPoints() else {
        return true;
    };
    let vertical = (a.x - b.x).abs() < (a.y - b.y).abs();
    let (along_a, along_b, across, width, height) = if vertical {
        (a.y, b.y, a.x, image.height(), image.width())
    } else {
        (a.x, b.x, a.y, image.width(), image.height())
    };
    let span = (along_a - along_b).abs();
    let padding = (span * 0.25).ceil();
    let start = (along_a.min(along_b) - padding).max(0.) as u32;
    let end = ((along_a.max(along_b) + padding).ceil() as u32).min(width);
    let step = (span * 0.04).round().clamp(2., 16.) as i32;
    let mut hints = rxing::DecodeHints {
        AssumeGs1: Some(true),
        TryHarder: Some(false),
        ..Default::default()
    };
    [-1, 1, -2, 2]
        .into_iter()
        .map(|offset| across.round() as i32 + step * offset)
        .filter(|&row| (0..height as i32).contains(&row))
        .filter(|&row| {
            let row = row as u32;
            let luma = (start..end)
                .map(|column| {
                    let (x, y) = if vertical {
                        (row, column)
                    } else {
                        (column, row)
                    };
                    image.get_pixel(x, y).to_luma()[0]
                })
                .collect();
            detect_in_luma_with_hints(
                luma,
                end - start,
                1,
                Some(*code.getBarcodeFormat()),
                &mut hints,
            )
            .is_ok_and(|candidate| identity(&candidate) == identity(code))
        })
        .take(2)
        .count()
        == 2
}

fn location(code: &RXingResult, image: &RgbImage) -> Option<Crop> {
    let points = code.getPoints();
    let first = points.first()?;
    let (mut left, mut top, mut right, mut bottom) = (first.x, first.y, first.x, first.y);
    for point in points {
        left = left.min(point.x);
        top = top.min(point.y);
        right = right.max(point.x);
        bottom = bottom.max(point.y);
    }
    // Linear decoders return points on one scanline, so mark the vicinity of that line.
    let (width, height) = (image.width() as f32, image.height() as f32);
    let padding = (right - left).max(bottom - top) * 0.12 + 3.;
    left = (left - padding).max(0.);
    top = (top - padding).max(0.);
    right = (right + padding).min(width);
    bottom = (bottom + padding).min(height);
    Some(Crop {
        x: left / width,
        y: top / height,
        w: (right - left) / width,
        h: (bottom - top) / height,
        angle: 0.,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn ink(image: &mut RgbImage, x: u32, y: u32, w: u32, h: u32) {
        for row in y..y + h {
            for column in x..x + w {
                image.put_pixel(column, row, Rgb([0; 3]));
            }
        }
    }

    #[test]
    fn compares_code128_and_qr_and_locates_the_removed_code() {
        let mut label = RgbImage::from_pixel(750, 560, Rgb([255; 3]));
        let barcode = barcoders::sym::code128::Code128::new("ƁTEST-123").unwrap();
        for (x, dark) in barcode.encode().into_iter().enumerate() {
            if dark == 1 {
                ink(&mut label, 45 + x as u32 * 4, 40, 4, 100);
            }
        }
        let qr = qrcode::QrCode::new("https://example.invalid/test").unwrap();
        for y in 0..qr.width() {
            for x in 0..qr.width() {
                if qr[(x, y)] == qrcode::Color::Dark {
                    ink(&mut label, 110 + x as u32 * 5, 380 + y as u32 * 5, 5, 5);
                }
            }
        }
        let same = compare(&label, &label).unwrap();
        assert_eq!((same.matched, same.missing), (2, 0));

        let cropped = image::imageops::crop_imm(&label, 0, 0, 750, 300).to_image();
        let changed = compare(&label, &cropped).unwrap();
        assert_eq!((changed.matched, changed.missing), (1, 1));
        assert!(changed.locations.iter().all(|location| location.y > 0.5));
        assert!(!changed.locations.is_empty());

        // A pattern that appears on just one row can fool the initial decoder.
        let mut single_row = RgbImage::from_pixel(750, 81, Rgb([255; 3]));
        for x in 0..single_row.width() {
            single_row.put_pixel(x, 40, *label.get_pixel(x, 60));
        }
        let luma = single_row
            .pixels()
            .map(|pixel| pixel.to_luma()[0])
            .collect();
        let raw =
            detect_multiple_in_luma_with_hints(luma, 750, 81, &mut Default::default()).unwrap();
        assert!(raw.iter().any(|code| code.getText() == "TEST-123"));
        assert!(decode(&single_row).unwrap().is_empty());

        let blank = RgbImage::from_pixel(200, 200, Rgb([255; 3]));
        let unverifiable = compare(&blank, &label).unwrap();
        assert_eq!((unverifiable.matched, unverifiable.missing), (0, 0));
    }
}
