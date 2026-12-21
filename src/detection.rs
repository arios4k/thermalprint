//! Conservative whitespace/layout analysis. This is a proposal, never a semantic
//! claim that a carrier label or barcode has been recognized.
pub(crate) mod ocr;

use image::RgbImage;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Degrees clockwise that the page is turned before cropping, to straighten a crooked
    /// label or turn it a quarter to fit the paper. With a turn, `x`, `y`, `w` and `h` are
    /// fractions of the turned page (see [`crate::straighten`]).
    #[serde(default, skip_serializing_if = "is_level")]
    pub angle: f32,
}
fn is_level(angle: &f32) -> bool {
    *angle == 0.
}
impl Crop {
    pub const FULL: Self = Self {
        x: 0.,
        y: 0.,
        w: 1.,
        h: 1.,
        angle: 0.,
    };
    /// The whole page, turned by `angle`.
    pub fn turned(angle: f32) -> Self {
        Self {
            angle: crate::straighten::normalized(angle),
            ..Self::FULL
        }
    }
    pub fn bounded(self) -> Self {
        if ![self.x, self.y, self.w, self.h]
            .iter()
            .all(|n| n.is_finite())
        {
            return Self::turned(self.angle);
        }
        let x = self.x.clamp(0., 0.99);
        let y = self.y.clamp(0., 0.99);
        Self {
            x,
            y,
            w: self.w.clamp(0.01, 1. - x),
            h: self.h.clamp(0.01, 1. - y),
            angle: crate::straighten::normalized(self.angle),
        }
    }
    pub fn pixels(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let c = self.bounded();
        let x = (c.x * width as f32).floor() as u32;
        let y = (c.y * height as f32).floor() as u32;
        let right = ((c.x + c.w) * width as f32).ceil().min(width as f32) as u32;
        let bottom = ((c.y + c.h) * height as f32).ceil().min(height as f32) as u32;
        (x, y, (right - x).max(1), (bottom - y).max(1))
    }
}
#[derive(Clone, Debug)]
pub struct Detection {
    pub proposed: Crop,
    pub candidates: Vec<Crop>,
    pub message: String,
    pub needs_review: bool,
}
fn ink(p: &image::Rgb<u8>) -> bool {
    p.0.iter().copied().min().unwrap_or(255) < 220
}
pub fn detect(image: &RgbImage) -> Detection {
    let (w, h) = image.dimensions();
    let mut rows = vec![false; h as usize];
    let mut cols = vec![false; w as usize];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in image.enumerate_pixels() {
        if ink(p) {
            rows[y as usize] = true;
            cols[x as usize] = true;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return Detection {
            proposed: Crop::FULL,
            candidates: vec![],
            message: crate::i18n::tr(
                "No clear content found. Full page preserved; choose a crop manually.",
            )
            .into(),
            needs_review: true,
        };
    }
    let padded = |a: u32, b: u32, c: u32, d: u32| {
        // Keep a generous quiet-zone buffer. Never tighten around individual bars.
        let pad = ((w.min(h) as f32 * 0.025).ceil() as u32).max(8);
        let left = a.saturating_sub(pad);
        let top = b.saturating_sub(pad);
        Crop {
            x: left as f32 / w as f32,
            y: top as f32 / h as f32,
            w: (c.saturating_add(pad).min(w) - left) as f32 / w as f32,
            h: (d.saturating_add(pad).min(h) - top) as f32 / h as f32,
            angle: 0.,
        }
    };
    let whole = padded(x0, y0, x1, y1);
    let mut candidates = vec![];
    for (axis, start, end, horizontal) in [(&rows, y0, y1, true), (&cols, x0, x1, false)] {
        // A gap between a bordered label and its instructions can be much
        // smaller than the whitespace around the whole document. Text line
        // spacing is normally far below this threshold at print resolution.
        let minimum = ((end - start) as f32 * 0.025).ceil().max(12.) as u32;
        let mut sections = vec![];
        let mut section = start;
        let mut i = start;
        while i < end {
            if !axis[i as usize] {
                let gap_start = i;
                while i < end && !axis[i as usize] {
                    i += 1;
                }
                if i - gap_start >= minimum && gap_start > section {
                    sections.push((section, gap_start));
                    section = i;
                }
            } else {
                i += 1;
            }
        }
        if section < end {
            sections.push((section, end));
        }
        if sections.len() > 1 && sections.len() <= 8 {
            for (a, b) in sections {
                let (mut l, mut t, mut r, mut bot) = (w, h, 0, 0);
                let mut count = 0u64;
                for (x, y, p) in image.enumerate_pixels() {
                    let v = if horizontal { y } else { x };
                    if v >= a && v < b && ink(p) {
                        l = l.min(x);
                        t = t.min(y);
                        r = r.max(x + 1);
                        bot = bot.max(y + 1);
                        count += 1;
                    }
                }
                if count > 100
                    && r > l
                    && bot > t
                    && (r - l) as f32 * (bot - t) as f32 > (w as f32 * h as f32) * 0.025
                {
                    let c = padded(l, t, r, bot);
                    if !candidates.contains(&c) {
                        candidates.push(c);
                    }
                }
            }
        }
    }
    // A separate short instruction block should not be fitted with the label.
    // Only select automatically when one plausible label region dominates;
    // two similarly sized labels or ambiguous groups remain full-page.
    let likely_label = choose_label(image, &candidates);
    // A section with its own barcode is part of the label, never separate instructions:
    // for example the USPS "Deliver to" half of a FedEx Ground Economy label.
    let label = likely_label.map(|index| keep_barcode_sections(image, &candidates, index));
    if let Some(crop) = label
        && candidates.iter().all(|c| contains(crop, *c))
    {
        // Every section belongs to the label: nothing is excluded, so this is the same as a
        // plain whitespace trim.
        return Detection {
            proposed: whole,
            candidates,
            message: crate::i18n::tr("Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.").into(),
            needs_review: false,
        };
    }
    let needs_review = !candidates.is_empty();
    Detection {
        proposed: if let Some(crop) = label {
            crop
        } else if needs_review {
            Crop::FULL
        } else {
            whole
        },
        candidates,
        message: if likely_label.is_some() {
            crate::i18n::tr("Likely shipping label selected; separate instructions are excluded from the processed preview and print. Check every edge and barcode quiet zone before confirming.").into()
        } else if needs_review {
            crate::i18n::tr("Separate content groups found. Full page preserved. Select a candidate and confirm that all shipping information and barcode quiet zones remain.").into()
        } else {
            crate::i18n::tr("Whitespace trimmed with a safety buffer. Check all edges and barcode quiet zones before printing.").into()
        },
        needs_review,
    }
}

/// How a page is straightened before its label is found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Straighten {
    /// Level a crooked page when its lines show a clear tilt.
    Auto,
    /// Leave the page as it is: no tilt and no quarter turn.
    Off,
    /// Turn the page by this many degrees clockwise.
    Angle(f32),
}

/// The paper a label is fitted to, as the label's width and height before ThermalPrint's
/// own Rotate setting turns it: `None` when there is no paper to fit.
pub fn target(settings: &crate::settings::Settings) -> Option<(f32, f32)> {
    let margin = settings.margin_mm.max(0.) * 2.;
    let (w, h) = (settings.width_mm - margin, settings.height_mm - margin);
    if !(w.is_finite() && h.is_finite()) || w <= 0. || h <= 0. {
        return None;
    }
    Some(if settings.rotation % 180 == 90 {
        (h, w)
    } else {
        (w, h)
    })
}

/// A crop on a page turned a quarter counterclockwise more: the turn that stands up a
/// label printed sideways on a Letter page, such as a USPS Click-N-Ship label.
pub fn quarter_turned_back(c: Crop) -> Crop {
    quarter_turned(quarter_turned(quarter_turned(c)))
}

/// A crop on a page turned a quarter clockwise more.
pub fn quarter_turned(c: Crop) -> Crop {
    Crop {
        x: 1. - (c.y + c.h),
        y: c.x,
        w: c.h,
        h: c.w,
        angle: crate::straighten::normalized(c.angle + 90.),
    }
}

/// [`detect`] for a whole page: straightens a crooked page first and, when the paper
/// (`target`, from [`target`]) is smaller than the page, prefers the region shaped like
/// the paper and turns a sideways label a quarter so it fills the paper. Every crop that
/// comes back carries the turn in its `angle`.
pub fn detect_page(
    page: &crate::document::Page,
    target: Option<(f32, f32)>,
    straighten: Straighten,
) -> Detection {
    use crate::straighten;
    let tilt = match straighten {
        Straighten::Auto => straighten::estimate(&page.image).unwrap_or(0.),
        Straighten::Off => 0.,
        Straighten::Angle(angle) => straighten::normalized(angle),
    };
    let turned = if tilt == 0. {
        std::borrow::Cow::Borrowed(&page.image)
    } else {
        std::borrow::Cow::Owned(straighten::image(&page.image, tilt))
    };
    let mut found = detect(&turned);
    let mut notes = vec![];
    if straighten == Straighten::Auto && tilt != 0. {
        notes.push(crate::i18n::trf!(
            "Straightened by {value}°.",
            value = format!("{tilt:.1}")
        ));
    }
    let mut angle = tilt;
    let smaller = target.filter(|&(w, h)| {
        straighten != Straighten::Off && page.width_mm * page.height_mm > w * h * 1.3
    });
    if let Some((w, h)) = smaller {
        let shape = w / h;
        if found.proposed == Crop::FULL
            && found.needs_review
            && let Some(region) = shaped_like(&turned, &found.candidates, shape)
        {
            found.proposed = region;
            found.message = crate::i18n::tr("The region shaped like your label is selected. Check every edge and barcode quiet zone before confirming.").into();
        }
        let (width, height) = turned.dimensions();
        let region = found.proposed.w * width as f32 / (found.proposed.h * height as f32);
        let sideways = (region > 1.15 && shape < 1. / 1.15) || (region < 1. / 1.15 && shape > 1.15);
        if sideways {
            found.proposed = quarter_turned_back(found.proposed);
            found.candidates = found
                .candidates
                .into_iter()
                .map(quarter_turned_back)
                .collect();
            angle = straighten::normalized(angle - 90.);
            notes.push(crate::i18n::tr("Turned a quarter to fill the label.").into());
        }
    }
    found.proposed.angle = angle;
    for candidate in &mut found.candidates {
        candidate.angle = angle;
    }
    if !notes.is_empty() {
        notes.push(found.message);
        found.message = notes.join(" ");
    }
    found
}

/// `crop` made `shape` (width / height) around its center, growing to hold what it held
/// and shrinking only to stay on a `width` × `height` pixel page.
pub fn reshaped(crop: Crop, shape: f32, width: f32, height: f32) -> Crop {
    if !(shape.is_finite() && shape > 0. && width > 0. && height > 0.) {
        return crop;
    }
    let c = crop.bounded();
    let (cx, cy) = ((c.x + c.w / 2.) * width, (c.y + c.h / 2.) * height);
    let (mut w, mut h) = (c.w * width, c.h * height);
    if w / h < shape {
        w = h * shape;
    } else {
        h = w / shape;
    }
    let fit = (width / w).min(height / h).min(1.);
    (w, h) = (w * fit, h * fit);
    let x = (cx - w / 2.).clamp(0., width - w);
    let y = (cy - h / 2.).clamp(0., height - h);
    Crop {
        x: x / width,
        y: y / height,
        w: w / width,
        h: h / height,
        angle: c.angle,
    }
}

/// A `shape` (width / height) box with one corner at `anchor`, reaching toward `pointer`
/// as far as the `width` × `height` pixel page allows. Points are fractions of the page.
pub fn shaped_box(
    anchor: (f32, f32),
    pointer: (f32, f32),
    shape: f32,
    width: f32,
    height: f32,
    angle: f32,
) -> Crop {
    let (ax, ay) = (anchor.0 * width, anchor.1 * height);
    let (dx, dy) = (pointer.0 * width - ax, pointer.1 * height - ay);
    let (mut w, mut h) = if dx.abs() < dy.abs() * shape {
        (dy.abs() * shape, dy.abs())
    } else {
        (dx.abs(), dx.abs() / shape)
    };
    let room_x = if dx >= 0. { width - ax } else { ax };
    let room_y = if dy >= 0. { height - ay } else { ay };
    let fit = (room_x / w.max(1e-3)).min(room_y / h.max(1e-3)).min(1.);
    (w, h) = (w * fit, h * fit);
    let x = if dx >= 0. { ax } else { ax - w };
    let y = if dy >= 0. { ay } else { ay - h };
    Crop {
        x: x / width,
        y: y / height,
        w: w / width,
        h: h / height,
        angle,
    }
}

/// The one region with a barcode whose shape is close to the paper's, either way up.
/// When such regions nest, as a label inside the same label with its cut line, the
/// innermost one is the label.
fn shaped_like(image: &RgbImage, candidates: &[Crop], shape: f32) -> Option<Crop> {
    let close = |ratio: f32| {
        [shape, 1. / shape]
            .iter()
            .any(|s| (ratio / s).max(s / ratio) <= 1.35)
    };
    let fitting: Vec<Crop> = candidates
        .iter()
        .filter(|c| {
            let (_, _, w, h) = c.pixels(image.width(), image.height());
            close(w as f32 / h as f32) && has_stable_bars(image, **c)
        })
        .copied()
        .collect();
    fitting
        .iter()
        .find(|inner| fitting.iter().all(|outer| contains(*outer, **inner)))
        .copied()
}

/// The chosen label, extended to take in every other section that carries a barcode.
fn keep_barcode_sections(image: &RgbImage, candidates: &[Crop], label: usize) -> Crop {
    candidates
        .iter()
        .enumerate()
        .filter(|&(i, c)| i != label && has_stable_bars(image, *c))
        .fold(candidates[label], |crop, (_, c)| union(crop, *c))
}
fn union(a: Crop, b: Crop) -> Crop {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Crop {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
        angle: a.angle,
    }
}
fn contains(outer: Crop, inner: Crop) -> bool {
    const SLACK: f32 = 1e-4;
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.w <= outer.x + outer.w + SLACK
        && inner.y + inner.h <= outer.y + outer.h + SLACK
}
/// Whether a region holds a linear barcode: many rows in a row cross the same bars, with
/// every bar edge at the same place. Text lines are too short and their letter edges move
/// from row to row, so instructions do not qualify. Columns are checked too, for a label
/// printed sideways, whose bars lie across the page.
pub fn has_stable_bars(image: &RgbImage, crop: Crop) -> bool {
    let (x, y, w, h) = crop.pixels(image.width(), image.height());
    // Bars must stand at least this tall: taller than a line of text.
    let across = stable_run(w, h, (image.height() / 80).max(12), |a, b| {
        ink(image.get_pixel(x + a, y + b))
    });
    across
        || stable_run(h, w, (image.width() / 80).max(12), |a, b| {
            ink(image.get_pixel(x + b, y + a))
        })
}

/// Whether `tall` lines in a row, each `length` long and `count` of them in all, cross
/// at least 24 ink edges at the same places. `black(along, line)` reads one pixel.
fn stable_run(length: u32, count: u32, tall: u32, black: impl Fn(u32, u32) -> bool) -> bool {
    let edges = |line: u32| -> Vec<u32> {
        let mut previous = false;
        let mut found = vec![];
        for along in 0..length {
            let ink = black(along, line);
            if along > 0 && ink != previous {
                found.push(along);
            }
            previous = ink;
        }
        found
    };
    let same = |a: &[u32], b: &[u32]| {
        a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.abs_diff(*q) <= 1)
    };
    let mut run_start = 0;
    let mut previous: Vec<u32> = vec![];
    for line in 0..count {
        let current = edges(line);
        if current.len() >= 24 && same(&current, &previous) {
            if line - run_start >= tall {
                return true;
            }
        } else {
            run_start = line;
        }
        previous = current;
    }
    false
}

fn choose_label(image: &RgbImage, candidates: &[Crop]) -> Option<usize> {
    if candidates.len() < 2 {
        return None;
    }
    let mut ranked: Vec<(usize, f32, bool, bool)> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (_, _, w, h) = c.pixels(image.width(), image.height());
            let ratio = w as f32 / h as f32;
            let plausible = (0.45..=2.3).contains(&ratio);
            let area = w as f32 * h as f32;
            (i, area, plausible, has_linear_barcode_pattern(image, *c))
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = ranked.iter().find(|item| item.2)?;
    let largest_other = ranked
        .iter()
        .filter(|item| item.0 != best.0)
        .map(|item| item.1)
        .fold(0., f32::max);
    let other_barcode = ranked.iter().any(|item| item.0 != best.0 && item.3);
    let dominant = best.1 >= largest_other * 1.8;
    let barcode_evidence = best.3 && !other_barcode && best.1 >= largest_other * 0.7;
    // Do not choose one of several overlapping proposals as if they were
    // distinct label/instruction sections.
    let disjoint = ranked.iter().filter(|item| item.0 != best.0).all(|item| {
        let a = candidates[best.0];
        let b = candidates[item.0];
        let x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
        let y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        (x.max(0.) * y.max(0.)) < (a.w * a.h).min(b.w * b.h) * 0.15
    });
    if disjoint && (dominant || barcode_evidence) {
        Some(best.0)
    } else {
        None
    }
}

fn has_linear_barcode_pattern(image: &RgbImage, crop: Crop) -> bool {
    let (x, y, w, h) = crop.pixels(image.width(), image.height());
    let stride = (h / 160).max(1);
    let mut consecutive = 0;
    for yy in (y..y + h).step_by(stride as usize) {
        let mut previous = false;
        let mut transitions = 0;
        for xx in x..x + w {
            let black = ink(image.get_pixel(xx, yy));
            if xx > x && black != previous {
                transitions += 1;
            }
            previous = black;
        }
        if transitions >= 24 {
            consecutive += 1;
        } else {
            consecutive = 0;
        }
        if consecutive >= 10 {
            return true;
        }
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    fn block(im: &mut RgbImage, x: u32, y: u32, w: u32, h: u32) {
        for yy in y..y + h {
            for xx in x..x + w {
                im.put_pixel(xx, yy, image::Rgb([0; 3]));
            }
        }
    }
    #[test]
    fn off_center_preserves_content_and_buffer() {
        let mut im = RgbImage::from_pixel(800, 1000, image::Rgb([255; 3]));
        block(&mut im, 450, 300, 200, 400);
        let d = detect(&im);
        assert!(!d.needs_review);
        let (x, y, w, h) = d.proposed.pixels(800, 1000);
        assert!(x < 450 && y < 300 && x + w > 650 && y + h > 700);
    }
    #[test]
    fn multiple_groups_require_review() {
        let mut im = RgbImage::from_pixel(800, 1000, image::Rgb([255; 3]));
        block(&mut im, 100, 50, 600, 350);
        block(&mut im, 100, 600, 600, 350);
        let d = detect(&im);
        assert!(d.needs_review);
        assert_eq!(d.proposed, Crop::FULL);
        assert_eq!(d.candidates.len(), 2);
    }
    #[test]
    fn separate_instructions_are_removed_before_layout() {
        let mut im = RgbImage::from_pixel(800, 1000, image::Rgb([255; 3]));
        // Representative label body, with a smaller, wide instruction block
        // well outside its bottom boundary.
        block(&mut im, 120, 55, 520, 620);
        block(&mut im, 100, 820, 600, 70);
        let d = detect(&im);
        assert!(d.needs_review);
        assert_eq!(d.candidates.len(), 2);
        let (x, y, w, h) = d.proposed.pixels(800, 1000);
        assert!(x < 120 && y < 55 && x + w > 640 && y + h > 675);
        assert!(y + h < 820, "instruction block entered processed crop");
    }
    fn bars(im: &mut RgbImage, x: u32, y: u32, w: u32, h: u32) {
        for xx in (x..x + w).filter(|xx| (xx * 7 / 5) % 3 == 0) {
            for yy in y..y + h {
                im.put_pixel(xx, yy, image::Rgb([0; 3]));
            }
        }
    }
    /// Lines of letter-like marks whose edges move from row to row, like printed text.
    fn text(im: &mut RgbImage, x: u32, y: u32, w: u32, lines: u32) {
        for line in 0..lines {
            let top = y + line * 26;
            for row in 0..18 {
                let mut xx = x;
                let mut glyph = 0u32;
                while xx + 12 < x + w {
                    // Each glyph's stroke shifts with the row, as curves do.
                    let shift = (row * (glyph % 5 + 1) / 4) % 6;
                    for dx in 0..3 {
                        im.put_pixel(xx + shift + dx, top + row, image::Rgb([0; 3]));
                    }
                    xx += 9 + glyph % 4;
                    glyph += 1;
                }
            }
        }
    }
    #[test]
    fn a_lower_section_with_its_own_barcode_stays_with_the_label() {
        // A FedEx Ground Economy label: the FedEx half on top and, after a gap, a smaller
        // USPS section with its own barcode. Nothing is separate instructions.
        let mut im = RgbImage::from_pixel(1200, 1800, image::Rgb([255; 3]));
        block(&mut im, 20, 10, 1160, 60);
        bars(&mut im, 60, 90, 1000, 300);
        text(&mut im, 40, 410, 1100, 4);
        bars(&mut im, 120, 540, 960, 220);
        block(&mut im, 20, 780, 1160, 8);
        // The USPS section, after a wide gap.
        text(&mut im, 40, 1300, 700, 4);
        bars(&mut im, 100, 1420, 1000, 280);
        let d = detect(&im);
        assert_eq!(d.candidates.len(), 2, "{:?}", d.candidates);
        let (_, y, _, h) = d.proposed.pixels(1200, 1800);
        assert!(
            y <= 10 && y + h >= 1700,
            "lower barcode cut off: {:?}",
            (y, h)
        );
        assert!(!d.needs_review);
    }
    #[test]
    fn instructions_with_text_are_still_removed_next_to_a_barcode_label() {
        let mut im = RgbImage::from_pixel(1200, 1800, image::Rgb([255; 3]));
        block(&mut im, 100, 60, 1000, 40);
        bars(&mut im, 150, 120, 900, 400);
        text(&mut im, 120, 540, 960, 8);
        bars(&mut im, 150, 770, 900, 200);
        // Printed instructions below the label: text only, no barcode.
        text(&mut im, 100, 1450, 1000, 10);
        let d = detect(&im);
        assert!(d.needs_review);
        let (_, y, _, h) = d.proposed.pixels(1200, 1800);
        assert!(y + h < 1450, "instructions entered the crop");
        assert!(y + h >= 970, "label barcode cut off");
    }
    #[test]
    fn text_is_not_mistaken_for_a_barcode() {
        let mut im = RgbImage::from_pixel(1200, 1800, image::Rgb([255; 3]));
        text(&mut im, 50, 50, 1100, 20);
        assert!(!has_stable_bars(&im, Crop::FULL));
        bars(&mut im, 100, 900, 900, 150);
        assert!(has_stable_bars(&im, Crop::FULL));
    }
    fn page_of(image: RgbImage) -> crate::document::Page {
        // 100 pixels per inch, so a 850 × 1100 page is US Letter.
        crate::document::Page {
            width_mm: image.width() as f32 * 0.254,
            height_mm: image.height() as f32 * 0.254,
            image,
            index: 0,
            count: 1,
            path: "label.png".into(),
        }
    }
    /// A 4 × 6 in label at 100 pixels per inch, with a border, text and barcodes.
    fn shipping_label() -> RgbImage {
        let mut im = RgbImage::from_pixel(400, 600, image::Rgb([255; 3]));
        block(&mut im, 0, 0, 400, 4);
        block(&mut im, 0, 596, 400, 4);
        block(&mut im, 0, 0, 4, 600);
        block(&mut im, 396, 0, 4, 600);
        text(&mut im, 20, 20, 360, 5);
        bars(&mut im, 30, 200, 340, 120);
        text(&mut im, 20, 350, 360, 3);
        bars(&mut im, 30, 450, 340, 110);
        im
    }
    #[test]
    fn a_crooked_label_on_a_letter_page_is_straightened() {
        let mut page = RgbImage::from_pixel(850, 1100, image::Rgb([255; 3]));
        let crooked = crate::straighten::image(&shipping_label(), -6.);
        image::imageops::replace(&mut page, &crooked, 150, 120);
        let found = detect_page(&page_of(page), Some((101.6, 152.4)), Straighten::Auto);
        assert!(
            (found.proposed.angle - 6.).abs() <= 0.2,
            "{:?}",
            found.proposed
        );
        assert!(found.message.contains("6.0"), "{}", found.message);
        // The straightened label is about 4 × 6 in: the crop is close to its shape.
        let (w, h) = crate::straighten::size(850, 1100, found.proposed.angle);
        let ratio = found.proposed.w * w as f32 / (found.proposed.h * h as f32);
        assert!((ratio - 4. / 6.).abs() < 0.08, "ratio {ratio}");
    }
    #[test]
    fn a_sideways_label_turns_a_quarter_for_smaller_portrait_paper() {
        let mut page = RgbImage::from_pixel(850, 1100, image::Rgb([255; 3]));
        // Printed with its top to the right, as on a USPS Click-N-Ship Letter page.
        let sideways = image::imageops::rotate90(&shipping_label());
        image::imageops::replace(&mut page, &sideways, 100, 100);
        let page = page_of(page);
        let found = detect_page(&page, Some((101.6, 152.4)), Straighten::Auto);
        assert_eq!(found.proposed.angle, -90.);
        let (w, h) = crate::straighten::size(850, 1100, -90.);
        assert!(
            found.proposed.w * (w as f32) < found.proposed.h * h as f32,
            "now portrait"
        );
        // Paper the same shape as the label, or no paper, leaves it alone.
        let found = detect_page(&page, Some((152.4, 101.6)), Straighten::Auto);
        assert_eq!(found.proposed.angle, 0.);
        assert_eq!(
            detect_page(&page, None, Straighten::Auto).proposed.angle,
            0.
        );
        assert_eq!(
            detect_page(&page, Some((101.6, 152.4)), Straighten::Off)
                .proposed
                .angle,
            0.
        );
    }
    #[test]
    fn sideways_bars_count_as_a_barcode() {
        let sideways = image::imageops::rotate90(&shipping_label());
        assert!(has_stable_bars(&sideways, Crop::FULL));
        let mut im = RgbImage::from_pixel(1800, 1200, image::Rgb([255; 3]));
        let words = image::imageops::rotate90(&{
            let mut t = RgbImage::from_pixel(1200, 1800, image::Rgb([255; 3]));
            text(&mut t, 50, 50, 1100, 20);
            t
        });
        image::imageops::replace(&mut im, &words, 0, 0);
        assert!(!has_stable_bars(&im, Crop::FULL));
    }
    /// A USPS Click-N-Ship style Letter page: the label sideways in the top half, and
    /// a block of instructions about the same shape below it.
    fn click_n_ship_page(cut_line: bool) -> RgbImage {
        let mut page = RgbImage::from_pixel(850, 1100, image::Rgb([255; 3]));
        let sideways = image::imageops::rotate90(&shipping_label());
        image::imageops::replace(&mut page, &sideways, 120, 40);
        if cut_line {
            // A dashed cut line just under the label, wider than it.
            for x in (40..800).step_by(30) {
                block(&mut page, x, 470, 16, 3);
            }
        } else {
            text(&mut page, 80, 560, 690, 14);
        }
        page
    }
    #[test]
    fn the_sideways_label_is_picked_over_instructions_and_stood_up() {
        for cut_line in [false, true] {
            let found = detect_page(
                &page_of(click_n_ship_page(cut_line)),
                Some((97.6, 148.4)),
                Straighten::Auto,
            );
            assert_eq!(found.proposed.angle, -90., "cut line {cut_line}");
            let back = quarter_turned(found.proposed);
            let (x, y, w, h) = back.pixels(850, 1100);
            assert!(
                x <= 120 && y <= 40 && x + w >= 720 && y + h >= 440,
                "label cut off: {back:?}, cut line {cut_line}"
            );
            assert!(y + h < 500 && x > 60, "took more than the label: {back:?}");
        }
    }
    #[test]
    fn a_level_label_is_not_turned() {
        let mut page = RgbImage::from_pixel(850, 1100, image::Rgb([255; 3]));
        image::imageops::replace(&mut page, &shipping_label(), 150, 120);
        let found = detect_page(&page_of(page), Some((101.6, 152.4)), Straighten::Auto);
        assert_eq!(found.proposed.angle, 0.);
        assert!(!found.needs_review);
    }
    #[test]
    fn quarter_turned_crops_follow_the_page() {
        let crop = Crop {
            x: 0.1,
            y: 0.2,
            w: 0.3,
            h: 0.4,
            angle: 0.,
        };
        let turned = quarter_turned(crop);
        assert_eq!(turned.angle, 90.);
        assert!((turned.x - 0.4).abs() < 1e-6 && (turned.y - 0.1).abs() < 1e-6);
        assert!((turned.w - 0.4).abs() < 1e-6 && (turned.h - 0.3).abs() < 1e-6);
        let back = quarter_turned(quarter_turned(quarter_turned(turned)));
        assert_eq!(back.angle, 0.);
        assert!((back.x - crop.x).abs() < 1e-6 && (back.y - crop.y).abs() < 1e-6);
    }
    #[test]
    fn shape_locked_boxes_keep_the_label_shape() {
        let shape = 4. / 6.;
        let (pw, ph) = (850., 1100.);
        let ratio = |c: Crop| c.w * pw / (c.h * ph);
        let wide = Crop {
            x: 0.2,
            y: 0.3,
            w: 0.5,
            h: 0.2,
            angle: 2.,
        };
        let r = reshaped(wide, shape, pw, ph);
        assert!((ratio(r) - shape).abs() < 1e-3);
        assert!(r.w >= wide.w - 1e-6, "still holds what it held");
        assert_eq!(r.angle, 2.);
        assert!(r.x >= 0. && r.y >= 0. && r.x + r.w <= 1.0001 && r.y + r.h <= 1.0001);
        // Up and to the left from the anchor, and stopped by the page edge.
        let drawn = shaped_box((0.5, 0.5), (0.1, 0.45), shape, pw, ph, 0.);
        assert!((ratio(drawn) - shape).abs() < 1e-3);
        assert!((drawn.x + drawn.w - 0.5).abs() < 1e-5 && (drawn.y + drawn.h - 0.5).abs() < 1e-5);
        let edge = shaped_box((0.9, 0.1), (1.0, 1.0), shape, pw, ph, 0.);
        assert!(edge.x + edge.w <= 1.0001 && edge.y + edge.h <= 1.0001);
        assert!((ratio(edge) - shape).abs() < 1e-3);
    }
    #[test]
    fn blank_is_not_discarded() {
        let d = detect(&RgbImage::from_pixel(100, 100, image::Rgb([255; 3])));
        assert_eq!(d.proposed, Crop::FULL);
        assert!(d.needs_review);
    }
    #[test]
    fn invalid_crop_is_safe() {
        assert_eq!(
            Crop {
                x: f32::NAN,
                ..Crop::FULL
            }
            .bounded(),
            Crop::FULL
        );
        assert_eq!(Crop::FULL.pixels(300, 400), (0, 0, 300, 400));
    }
}
