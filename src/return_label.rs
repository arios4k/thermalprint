//! A label for returning an item: the shop's QR code, with the return number and the product
//! name beside or below it, at any label size.
use crate::design::{Element, LabelDocument, QrCopy, TextAlign};

/// Amazon's stores: the name people know, and the address of "Your Orders" there.
/// ThermalPrint only opens the page in the browser; it never reads it or signs in.
pub const AMAZON_SITES: &[&str] = &[
    "amazon.com",
    "amazon.ca",
    "amazon.com.mx",
    "amazon.com.br",
    "amazon.co.uk",
    "amazon.de",
    "amazon.fr",
    "amazon.it",
    "amazon.es",
    "amazon.nl",
    "amazon.se",
    "amazon.pl",
    "amazon.com.be",
    "amazon.ie",
    "amazon.com.tr",
    "amazon.ae",
    "amazon.sa",
    "amazon.eg",
    "amazon.in",
    "amazon.sg",
    "amazon.com.au",
    "amazon.co.jp",
];

/// The store to start with: the one chosen before, or the usual one for the language.
pub fn amazon_site(chosen: &str) -> &'static str {
    use crate::i18n::Resolved;
    if let Some(site) = AMAZON_SITES.iter().find(|site| **site == chosen) {
        return site;
    }
    match crate::i18n::active() {
        Resolved::German => "amazon.de",
        Resolved::French => "amazon.fr",
        Resolved::Italian => "amazon.it",
        Resolved::Portuguese => "amazon.com.br",
        _ => "amazon.com",
    }
}

pub fn orders_page(site: &str) -> String {
    format!("https://www.{site}/gp/css/order-history")
}

/// Space kept free between the text and the label's edges.
const MARGIN_MM: f32 = 1.5;
/// The same for the code, which already has white space of its own all around.
const QR_MARGIN_MM: f32 = 1.;
/// A larger code does not scan any better.
const MAX_QR_MM: f32 = 70.;
/// The width of an average bold letter or digit, as a share of the font size.
const LETTER: f32 = 0.74;
const LINE: f32 = 1.25;
const PT_MM: f32 = 25.4 / 72.;

/// Lay out the label. The return number and product name may be empty.
pub fn build(
    copy: &QrCopy,
    number: &str,
    product: &str,
    width_mm: f32,
    height_mm: f32,
) -> LabelDocument {
    let (number, product) = (number.trim(), product.trim());
    let mut doc = LabelDocument::blank(width_mm, height_mm);
    doc.title = crate::i18n::tr("Amazon return").into();
    let (inner_w, inner_h) = (width_mm - 2. * QR_MARGIN_MM, height_mm - 2. * QR_MARGIN_MM);
    let has_text = !(number.is_empty() && product.is_empty());
    // Office printers cannot print near the edge, and a large label has room to stay clear of it.
    let side_margin = if width_mm.min(height_mm) >= 70. {
        5.
    } else {
        MARGIN_MM
    };
    let beside = width_mm >= height_mm * 1.4;
    let side = if !has_text {
        inner_w.min(inner_h)
    } else if beside {
        inner_h.min(inner_w * 0.55)
    } else {
        inner_w.min(inner_h * 0.68)
    }
    .min(MAX_QR_MM);
    // Below the code, the text stays near it, and both sit in the middle of a long label.
    let text_h = (inner_h - side).min(side * 0.7);
    let (qr_x, qr_y) = if has_text && beside {
        (QR_MARGIN_MM, (height_mm - side) / 2.)
    } else if has_text {
        ((width_mm - side) / 2., (height_mm - side - text_h) / 2.)
    } else {
        ((width_mm - side) / 2., (height_mm - side) / 2.)
    };
    let id = doc.add(
        Element::Qr {
            data: copy.text.clone(),
        },
        qr_x,
        qr_y,
        side,
        side,
    );
    if let Some(object) = doc.objects.iter_mut().find(|object| object.id == id) {
        object.options.qr_copy = Some(copy.clone());
    }
    if !has_text {
        return doc;
    }
    // The white space around the code separates it from the text.
    let (x, y, w, h) = if beside {
        // On larger labels, line the text up with the code's own edges.
        let quiet = 4. / (4. * copy.version as f32 + 25.) * side;
        let inset = if side > 35. { quiet } else { 0.5 };
        let x = qr_x + side;
        (
            x,
            qr_y + inset,
            width_mm - side_margin - x,
            side - 2. * inset,
        )
    } else {
        (
            side_margin,
            qr_y + side,
            width_mm - 2. * side_margin,
            text_h - (MARGIN_MM - QR_MARGIN_MM),
        )
    };
    let align = if beside {
        TextAlign::Left
    } else {
        TextAlign::Center
    };
    let (number_text, lines) = if beside {
        (format!("RMA\n{number}"), 2.)
    } else {
        (format!("RMA {number}"), 1.)
    };
    // The number takes the height its width allows, up to about a third, and the product
    // name gets the rest.
    let (number_pt, number_h) = if number.is_empty() {
        (0., 0.)
    } else {
        let longest = number_text
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(1) as f32;
        let share = if product.is_empty() { 1. } else { 0.36 };
        let pt = text_size(h * share, lines)
            .min(w / (longest * LETTER) / PT_MM)
            .max(4.);
        (pt, (pt * PT_MM * LINE * lines + 0.4).min(h * share))
    };
    if !product.is_empty() {
        // A little air between the two texts.
        let product_h = h - number_h - if number_h > 0. { h * 0.04 } else { 0. };
        add_text(
            &mut doc,
            &shortened(product, w, product_h),
            text_size(product_h, 3.),
            align,
            true,
            (x, y, w, product_h),
        );
    }
    if !number.is_empty() {
        let number_y = if product.is_empty() && beside {
            y + (h - number_h) / 2.
        } else if product.is_empty() {
            y
        } else {
            y + h - number_h
        };
        add_text(
            &mut doc,
            &number_text,
            number_pt,
            align,
            false,
            (x, number_y, w, number_h),
        );
    }
    doc
}

/// The font size at which `lines` lines fill `height_mm`, within a readable range. Text that
/// is still too wide shrinks to fit its box.
fn text_size(height_mm: f32, lines: f32) -> f32 {
    (height_mm / lines / LINE / PT_MM).clamp(5., 22.)
}

/// Shop titles can be a paragraph long. Keep as many whole words as stay readable (about
/// 6.5 pt) in the box.
fn shortened(text: &str, width_mm: f32, height_mm: f32) -> String {
    const CHAR_MM: f32 = 1.5;
    const LINE_MM: f32 = 2.9;
    let per_line = (width_mm / CHAR_MM).floor().max(4.);
    let lines = (height_mm / LINE_MM).floor().max(1.);
    let limit = ((per_line * lines * 0.85) as usize).max(12);
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(limit - 1).collect();
    if let Some((cut, _)) = short.char_indices().rev().find(|(_, c)| c.is_whitespace())
        && cut > short.len() / 2
    {
        short.truncate(cut);
    }
    format!(
        "{}…",
        short.trim_end_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation())
    )
}

fn add_text(
    doc: &mut LabelDocument,
    text: &str,
    font_pt: f32,
    align: TextAlign,
    wrap: bool,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    // `${…}` fills in values when printing; what was typed must print as it is.
    let id = doc.add(
        Element::Text {
            text: text.replace("${", "$ {"),
            font_pt,
            bold: true,
            align,
        },
        x,
        y,
        w,
        h,
    );
    if let Some(object) = doc.objects.iter_mut().find(|object| object.id == id) {
        object.options.fit = true;
        object.options.wrap = wrap;
    }
}

/// The width of one module (the smallest square) of the code as printed, in millimeters.
pub fn module_mm(doc: &LabelDocument, dpi: u32) -> Option<f32> {
    let object = doc
        .objects
        .iter()
        .find(|object| matches!(object.element, Element::Qr { .. }))?;
    let Element::Qr { data } = &object.element else {
        return None;
    };
    let modules = crate::design_render::qr_modules(data, &object.options)? + 8;
    let dots = (object.width_mm.min(object.height_mm) * dpi as f32 / 25.4).round() as u32;
    Some((dots / modules) as f32 * 25.4 / dpi as f32)
}

/// Codes with smaller modules than this are hard to scan from a thermal print.
pub const MIN_MODULE_MM: f32 = 0.33;

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str) -> (QrCopy, Vec<bool>) {
        let code = qrcode::QrCode::new(text).unwrap();
        let width = code.width() as u32;
        let side = (width + 8) * 6;
        let image = image::RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 6) as usize, (y / 6) as usize);
            let inside =
                (4..width as usize + 4).contains(&x) && (4..width as usize + 4).contains(&y);
            image::Rgb(
                [if inside && code[(x - 4, y - 4)] == qrcode::Color::Dark {
                    0
                } else {
                    255
                }; 3],
            )
        });
        (
            crate::qr_reader::read(&image).unwrap(),
            crate::qr_reader::dark(code.to_colors()),
        )
    }

    const NAME: &str = "Wireless Noise Cancelling Headphones, Over-Ear Bluetooth 5.3 with 60H \
        Playtime, Hi-Res Audio, Deep Bass, Memory Foam Ear Cups for Travel, Home, Office - Black";

    #[test]
    fn the_printed_code_is_the_same_at_every_size_and_resolution() {
        // 114 characters is denser than a typical return code.
        let payload = "https://example.com/returns/label?rma=DxR4tKq2RRMA&order=114-5551234-7654321&carrier=ups&token=9f8e7d6c5b4a39281706";
        let (copy, modules) = code(payload);
        for (w, h) in [
            (50.8, 25.4),
            (57.15, 31.75),
            (76.2, 50.8),
            (101.6, 152.4),
            (62., 100.),
            (38.1, 38.1),
            (25.4, 50.8),
        ] {
            for dpi in [203, 300] {
                for (number, product) in [("DxR4tKq2RRMA", NAME), ("", ""), ("D1", ""), ("", "Mug")]
                {
                    let doc = build(&copy, number, product, w, h);
                    doc.validate().unwrap();
                    let printed = crate::design_render::render_label(&doc, dpi)
                        .unwrap_or_else(|error| panic!("{w}x{h} at {dpi}: {error:#}"));
                    let read = crate::qr_reader::read(&printed.image)
                        .unwrap_or_else(|error| panic!("{w}x{h} at {dpi}: {error:#}"));
                    assert_eq!(read, copy);
                    assert_eq!(crate::qr_reader::modules(&read).unwrap().0, modules);
                }
            }
        }
    }

    #[test]
    fn everything_stays_on_the_label_and_nothing_overlaps() {
        let (copy, _) = code("RETURN-1");
        for (w, h) in [(50.8, 25.4), (101.6, 152.4), (25.4, 25.4), (152.4, 25.4)] {
            let doc = build(&copy, "DxR4tKq2RRMA", NAME, w, h);
            assert_eq!(doc.objects.len(), 3);
            for (i, a) in doc.objects.iter().enumerate() {
                assert!(a.x_mm >= 0.99 && a.y_mm >= 0.99);
                assert!(a.x_mm + a.width_mm <= w - 0.99);
                assert!(a.y_mm + a.height_mm <= h - 0.99);
                for b in &doc.objects[i + 1..] {
                    assert!(
                        a.x_mm + a.width_mm <= b.x_mm + 0.01
                            || b.x_mm + b.width_mm <= a.x_mm + 0.01
                            || a.y_mm + a.height_mm <= b.y_mm + 0.01
                            || b.y_mm + b.height_mm <= a.y_mm + 0.01
                    );
                }
            }
        }
    }

    #[test]
    fn long_product_names_end_at_a_word_and_short_ones_are_kept() {
        assert_eq!(shortened("Mug", 24., 14.), "Mug");
        let short = shortened(NAME, 24., 14.);
        assert!(
            short.ends_with('…') && short.chars().count() < 60,
            "{short}"
        );
        assert!(NAME.starts_with(short.trim_end_matches('…')));
        // No spaces, and letters longer than one byte.
        assert!(shortened(&"ü".repeat(300), 24., 14.).ends_with('…'));
    }

    #[test]
    fn a_saved_label_keeps_the_exact_code_and_editing_the_content_replaces_it() {
        let (copy, modules) = code("RETURN 42");
        let mut doc = build(&copy, "1", "Mug", 50.8, 25.4);
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<LabelDocument>(&json).unwrap(), doc);
        assert_eq!(module_mm(&doc, 203), Some(6. * 25.4 / 203.));
        let Element::Qr { data } = &mut doc.objects[0].element else {
            panic!("the code comes first")
        };
        *data = "SOMETHING ELSE".into();
        let printed = crate::design_render::render_label(&doc, 203).unwrap();
        let read = crate::qr_reader::read(&printed.image).unwrap();
        assert_eq!(read.text, "SOMETHING ELSE");
        assert_ne!(crate::qr_reader::modules(&read).unwrap().0, modules);
    }

    #[test]
    fn the_store_chosen_before_is_kept_and_unknown_ones_are_not_opened() {
        assert_eq!(amazon_site("amazon.co.jp"), "amazon.co.jp");
        assert!(AMAZON_SITES.contains(&amazon_site("evil.example")));
        assert_eq!(
            orders_page("amazon.de"),
            "https://www.amazon.de/gp/css/order-history"
        );
    }
}
