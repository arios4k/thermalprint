//! Use local OCR to rank existing, padded layout candidates.
use super::{Crop, contains, keep_barcode_sections};
use crate::{i18n::tr, process};
use anyhow::{Context, Result, ensure};
use image::RgbImage;
use std::{process::Command, time::Duration};

pub(crate) fn suggest(image: &RgbImage, candidates: &[Crop]) -> Result<Option<Crop>> {
    // Bound the raster sent to OCR. Use the original raster for barcode preservation.
    let longest = image.width().max(image.height());
    let reduced = (longest > 2400).then(|| {
        let dimension =
            |pixels: u32| ((u64::from(pixels) * 2400 / u64::from(longest)) as u32).max(1);
        image::imageops::thumbnail(image, dimension(image.width()), dimension(image.height()))
    });
    let raster = reduced.as_ref().unwrap_or(image);
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("page.png");
    raster.save(&input)?;

    let mut command = Command::new("tesseract");
    command
        .arg(&input)
        .args(["stdout", "-l", "eng", "--psm", "11", "tsv"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = process::output_within(&mut command, Duration::from_secs(15)).map_err(|error| {
        if error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            error.context(tr("Install Tesseract with English language data and make it available on PATH to use Assist Crop."))
        } else {
            error
        }
    })?;
    ensure!(
        output.status.success(),
        "{}",
        tr("Tesseract could not read the page. Check that its English language data is installed.")
    );
    let tsv = std::str::from_utf8(&output.stdout).context(tr("Could not read the OCR result."))?;
    let index = choose_region(tsv, raster.dimensions(), candidates);
    Ok(index.map(|index| keep_barcode_sections(image, candidates, index)))
}

fn choose_region(tsv: &str, (width, height): (u32, u32), candidates: &[Crop]) -> Option<usize> {
    let mut signals = vec![(false, false); candidates.len()];
    let mut previous: Option<([&str; 4], usize, String)> = None;
    for row in tsv.lines().skip(1) {
        let columns: Vec<_> = row.splitn(12, '\t').collect();
        let [
            "5",
            page,
            block,
            paragraph,
            line,
            _,
            x,
            y,
            w,
            h,
            confidence,
            text,
        ] = columns.as_slice()
        else {
            previous = None;
            continue;
        };
        let (Ok(x), Ok(y), Ok(w), Ok(h), Ok(confidence)) = (
            x.parse::<u32>(),
            y.parse::<u32>(),
            w.parse::<u32>(),
            h.parse::<u32>(),
            confidence.parse::<f32>(),
        ) else {
            previous = None;
            continue;
        };
        if !(60. ..=100.).contains(&confidence) || w == 0 || h == 0 {
            previous = None;
            continue;
        }
        let word_box = Crop {
            x: x as f32 / width as f32,
            y: y as f32 / height as f32,
            w: w as f32 / width as f32,
            h: h as f32 / height as f32,
            angle: 0.,
        };
        let mut containing = candidates
            .iter()
            .enumerate()
            .filter(|(_, crop)| contains(**crop, word_box));
        let (Some((index, _)), None) = (containing.next(), containing.next()) else {
            previous = None;
            continue;
        };
        let line = [*page, *block, *paragraph, *line];
        let word = text
            .trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .to_ascii_lowercase();
        let (recipient, tracking) = &mut signals[index];
        if let Some((prior_line, prior_index, prior_word)) = &previous
            && *prior_line == line
            && *prior_index == index
        {
            *recipient |= matches!(
                (prior_word.as_str(), word.as_str()),
                ("ship" | "deliver", "to")
            );
        }
        *tracking |= word == "tracking" || word == "trk";
        previous = Some((line, index, word));
    }
    let mut matches = signals
        .iter()
        .enumerate()
        .filter(|(_, (recipient, tracking))| *recipient && *tracking);
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(block: u32, x: u32, confidence: u32) -> String {
        format!(
            "5\t1\t{block}\t1\t1\t1\t{x}\t15\t25\t10\t{confidence}\tSHIP\n\
             5\t1\t{block}\t1\t1\t2\t{}\t15\t15\t10\t{confidence}\tTO:\n\
             5\t1\t{block}\t1\t2\t1\t{x}\t40\t48\t10\t{confidence}\tTRACKING\n",
            x + 30
        )
    }

    #[test]
    fn ranks_only_a_unique_region_with_both_signals() {
        let regions = [
            Crop {
                w: 0.45,
                ..Crop::FULL
            },
            Crop {
                x: 0.55,
                w: 0.45,
                ..Crop::FULL
            },
        ];
        let left = label(1, 15, 95);
        let right = label(2, 130, 95);
        let weak = label(2, 130, 35);
        for (words, expected) in [
            (right.clone(), Some(1)),
            (format!("{left}{weak}"), Some(0)),
            (format!("{left}{right}"), None),
            (left.replace("TRACKING", "PACKAGE"), None),
            (left.replace("TO:", "FROM:"), None),
        ] {
            assert_eq!(
                choose_region(&format!("header\n{words}"), (200, 100), &regions),
                expected,
            );
        }
    }

    #[test]
    #[ignore = "requires Tesseract and English language data on PATH"]
    fn recognizes_a_shipping_label_on_a_page_with_a_packing_slip() {
        let font = fontdue::Font::from_bytes(
            &include_bytes!("../../assets/fonts/DejaVuSans-Bold.ttf")[..],
            fontdue::FontSettings::default(),
        )
        .unwrap();
        let mut image = RgbImage::from_pixel(800, 900, image::Rgb([255; 3]));
        for (y, text) in [
            (70, "SHIP TO:"),
            (107, "123 SAMPLE STREET"),
            (144, "TRACKING: 123456789"),
            (630, "PACKING SLIP"),
            (667, "ORDER DETAILS"),
            (704, "ITEM QUANTITY: TWO"),
        ] {
            let mut x = 35;
            for c in text.chars() {
                let (metrics, bitmap) = font.rasterize(c, 36.0);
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
        let detection = crate::detection::detect(&image);
        assert!(detection.needs_review);
        let crop = suggest(&image, &detection.candidates).unwrap().unwrap();
        assert!(crop.y + crop.h < 0.5);
    }
}
