//! Straightening a crooked page: turning it by any angle onto a larger white canvas, and
//! estimating the angle that levels a tilted label's lines, bars and borders.
//!
//! Angles are degrees clockwise as seen on screen. A page turned by an angle keeps its
//! scale: one pixel of the turned page is the same size as one pixel of the original.
use image::{Rgb, RgbImage, imageops};

/// The angle written between -180 (excluded) and 180 degrees; anything not finite is 0.
pub fn normalized(degrees: f32) -> f32 {
    if !degrees.is_finite() {
        return 0.;
    }
    let mut a = degrees % 360.;
    if a <= -180. {
        a += 360.;
    } else if a > 180. {
        a -= 360.;
    }
    // Hide float noise such as 89.99999 from a turn that was meant to be a quarter turn.
    (a * 100.).round() / 100.
}

/// Splits an angle into whole quarter turns (0 to 3) and the small rest (-45 to 45).
fn split(degrees: f32) -> (u8, f32) {
    let a = normalized(degrees);
    let quarters = (a / 90.).round();
    let fine = a - quarters * 90.;
    (quarters.rem_euclid(4.) as u8, fine)
}

/// The size of the canvas that holds a `width` × `height` page turned by `degrees`.
pub fn size(width: u32, height: u32, degrees: f32) -> (u32, u32) {
    let (quarters, fine) = split(degrees);
    let (w, h) = if quarters % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    if fine == 0. {
        return (w, h);
    }
    let (sin, cos) = fine.to_radians().sin_cos();
    let (sin, cos) = (sin.abs(), cos.abs());
    (
        ((w as f32 * cos + h as f32 * sin).round() as u32).max(1),
        ((w as f32 * sin + h as f32 * cos).round() as u32).max(1),
    )
}

/// Where a point of the original page (in pixels) lands on the turned page.
pub fn forward(width: u32, height: u32, degrees: f32, point: (f32, f32)) -> (f32, f32) {
    let (quarters, fine) = split(degrees);
    let (w, h) = (width as f32, height as f32);
    let (x, y) = point;
    let ((x, y), (qw, qh)) = match quarters {
        1 => ((h - y, x), (h, w)),
        2 => ((w - x, h - y), (w, h)),
        3 => ((y, w - x), (h, w)),
        _ => ((x, y), (w, h)),
    };
    if fine == 0. {
        return (x, y);
    }
    let (out_w, out_h) = size(width, height, degrees);
    let (sin, cos) = fine.to_radians().sin_cos();
    let (dx, dy) = (x - qw / 2., y - qh / 2.);
    (
        dx * cos - dy * sin + out_w as f32 / 2.,
        dx * sin + dy * cos + out_h as f32 / 2.,
    )
}

/// The page turned by `degrees` on a white canvas that holds all of it.
pub fn image(source: &RgbImage, degrees: f32) -> RgbImage {
    let (quarters, fine) = split(degrees);
    let turned = match quarters {
        1 => imageops::rotate90(source),
        2 => imageops::rotate180(source),
        3 => imageops::rotate270(source),
        _ => source.clone(),
    };
    if fine == 0. {
        return turned;
    }
    let (w, h) = turned.dimensions();
    let (out_w, out_h) = size(w, h, fine);
    let (sin, cos) = fine.to_radians().sin_cos();
    let (cx, cy) = (w as f32 / 2., h as f32 / 2.);
    let (ox, oy) = (out_w as f32 / 2., out_h as f32 / 2.);
    let raw = turned.as_raw();
    let stride = w as usize * 3;
    let mut out = RgbImage::from_pixel(out_w, out_h, Rgb([255; 3]));
    for (row, line) in out.chunks_exact_mut(out_w as usize * 3).enumerate() {
        let dy = row as f32 + 0.5 - oy;
        for (column, pixel) in line.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let dx = column as f32 + 0.5 - ox;
            // The inverse turn finds which original point shows here.
            let sx = dx * cos + dy * sin + cx - 0.5;
            let sy = -dx * sin + dy * cos + cy - 0.5;
            if sx <= -1. || sy <= -1. || sx >= w as f32 || sy >= h as f32 {
                continue;
            }
            let (x0, y0) = (sx.floor(), sy.floor());
            let (fx, fy) = (sx - x0, sy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let sample = |x: i64, y: i64, channel: usize| -> f32 {
                if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                    255.
                } else {
                    raw[y as usize * stride + x as usize * 3 + channel] as f32
                }
            };
            for (channel, value) in pixel.iter_mut().enumerate() {
                let top = sample(x0, y0, channel) * (1. - fx) + sample(x0 + 1, y0, channel) * fx;
                let bottom =
                    sample(x0, y0 + 1, channel) * (1. - fx) + sample(x0 + 1, y0 + 1, channel) * fx;
                *value = (top * (1. - fy) + bottom * fy).round().clamp(0., 255.) as u8;
            }
        }
    }
    out
}

/// The page turned by `degrees`, with its size in millimeters to match.
pub fn page(page: &crate::document::Page, degrees: f32) -> crate::document::Page {
    let image = image(&page.image, degrees);
    let (old_w, old_h) = page.image.dimensions();
    let (quarters, fine) = split(degrees);
    let (width_mm, height_mm) = if fine != 0. {
        let per_pixel = (page.width_mm / old_w as f32 + page.height_mm / old_h as f32) / 2.;
        (
            image.width() as f32 * per_pixel,
            image.height() as f32 * per_pixel,
        )
    } else if quarters % 2 == 1 {
        (page.height_mm, page.width_mm)
    } else {
        (page.width_mm, page.height_mm)
    };
    crate::document::Page {
        image,
        width_mm,
        height_mm,
        index: page.index,
        count: page.count,
        path: page.path.clone(),
    }
}

/// Turns smaller than this are left alone: they cannot be seen in print.
pub const SMALLEST_TILT: f32 = 0.3;

/// The turn, between -45 and 45 degrees, that levels the page's lines of text, barcode
/// bars and borders; `None` when the page already looks level or shows no clear lines.
pub fn estimate(source: &RgbImage) -> Option<f32> {
    let (width, height) = source.dimensions();
    // Work on a grid of about a thousand points along the longer side: plenty to measure
    // a tilt to a tenth of a degree, and quick even for a full page at 300 DPI.
    let step = (width.max(height) / 1000).max(1);
    let mut points = vec![];
    for y in (0..height).step_by(step as usize) {
        for x in (0..width).step_by(step as usize) {
            if source
                .get_pixel(x, y)
                .0
                .iter()
                .copied()
                .min()
                .unwrap_or(255)
                < 160
            {
                points.push(((x / step) as f32, (y / step) as f32));
            }
        }
    }
    let total = (width / step) as usize * (height / step) as usize;
    // A blank page, or one so dark that nothing stands out (a photo, a grey scan), has no
    // lines to level.
    if points.len() < 200 || points.len() > total / 2 {
        return None;
    }
    if points.len() > 120_000 {
        let keep = points.len().div_ceil(120_000);
        points = points.into_iter().step_by(keep).collect();
    }
    let reach = ((width / step) as f32).hypot((height / step) as f32);
    let score = |degrees: f32, bin: f32| -> f64 {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let bins = (2. * reach / bin) as usize + 2;
        let mut rows = vec![0u32; bins];
        let mut columns = vec![0u32; bins];
        for &(x, y) in &points {
            let across = x * cos - y * sin + reach;
            let down = x * sin + y * cos + reach;
            columns[((across / bin) as usize).min(bins - 1)] += 1;
            rows[((down / bin) as usize).min(bins - 1)] += 1;
        }
        rows.iter()
            .chain(&columns)
            .map(|&count| f64::from(count) * f64::from(count))
            .sum()
    };
    let best = |from: f32, to: f32, step: f32, bin: f32| -> f32 {
        let mut best = (0., f64::MIN);
        let mut a = from;
        while a <= to + 1e-4 {
            let s = score(a, bin);
            if s > best.1 {
                best = (a, s);
            }
            a += step;
        }
        best.0
    };
    let coarse = best(-45., 45., 0.25, 3.);
    let fine = best(coarse - 0.3, coarse + 0.3, 0.05, 1.);
    let fine = (fine * 20.).round() / 20.;
    if fine.abs() < SMALLEST_TILT || score(fine, 1.) < score(0., 1.) * 1.08 {
        return None;
    }
    Some(fine)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A label-like page: a border, lines of "text" and a barcode.
    fn label(width: u32, height: u32) -> RgbImage {
        let mut im = RgbImage::from_pixel(width, height, Rgb([255; 3]));
        let (l, t, r, b) = (width / 5, height / 6, width * 4 / 5, height * 5 / 6);
        for x in l..r {
            for y in [t, t + 1, t + 2, b - 3, b - 2, b - 1] {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in t..b {
            for x in [l, l + 1, l + 2, r - 3, r - 2, r - 1] {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for line in 0..8 {
            let y = t + 30 + line * 22;
            for x in (l + 20..r - 20).filter(|x| x % 9 < 6) {
                for dy in 0..10 {
                    im.put_pixel(x, y + dy, Rgb([0; 3]));
                }
            }
        }
        for x in (l + 30..r - 30).filter(|x| (x * 7 / 5) % 3 == 0) {
            for y in b - 160..b - 40 {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        im
    }

    #[test]
    fn angles_are_normalized() {
        assert_eq!(normalized(370.), 10.);
        assert_eq!(normalized(-190.), 170.);
        assert_eq!(normalized(180.), 180.);
        assert_eq!(normalized(f32::NAN), 0.);
        assert_eq!(split(100.), (1, 10.));
        assert_eq!(split(-100.), (3, -10.));
    }

    #[test]
    fn quarter_turns_match_exact_rotation() {
        let im = label(300, 600);
        assert_eq!(image(&im, 90.), imageops::rotate90(&im));
        assert_eq!(image(&im, -90.), imageops::rotate270(&im));
        assert_eq!(size(300, 600, 90.), (600, 300));
        assert_eq!(forward(300, 600, 90., (0., 0.)), (600., 0.));
    }

    #[test]
    fn a_positive_turn_is_clockwise() {
        // The right end of a level line goes down when it turns clockwise on screen.
        let (_, left) = forward(400, 400, 10., (100., 200.));
        let (_, right) = forward(400, 400, 10., (300., 200.));
        assert!(right > left);
    }

    #[test]
    fn a_tilted_label_is_found_and_levelled() {
        let level = label(900, 1200);
        for tilt in [4.0f32, -7.5, 12.0, 1.0] {
            let crooked = image(&level, -tilt);
            let found = estimate(&crooked).expect("tilt found");
            assert!((found - tilt).abs() <= 0.2, "tilt {tilt}, found {found}");
        }
        assert_eq!(estimate(&level), None, "a level label stays as it is");
    }

    #[test]
    fn blank_and_dark_pages_are_left_alone() {
        assert_eq!(
            estimate(&RgbImage::from_pixel(500, 500, Rgb([255; 3]))),
            None
        );
        assert_eq!(
            estimate(&RgbImage::from_pixel(500, 500, Rgb([40; 3]))),
            None
        );
    }

    #[test]
    fn forward_follows_the_turned_image() {
        let mut im = RgbImage::from_pixel(300, 200, Rgb([255; 3]));
        for y in 40..50 {
            for x in 200..210 {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for degrees in [8.0f32, -20., 100., 200.] {
            let turned = image(&im, degrees);
            let (x, y) = forward(300, 200, degrees, (205., 45.));
            assert!(
                turned.get_pixel(x as u32, y as u32).0[0] < 128,
                "{degrees}: mark not at {x},{y}"
            );
        }
    }
}
