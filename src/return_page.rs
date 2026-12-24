//! Read the return number and product name from a shop's return page.
//!
//! The words come from the Amazon window or, for a picture, from Tesseract. Pages differ, so these are
//! suggestions for the user to check. Anything uncertain is left empty.
use image::{RgbImage, imageops};

/// Headings of the return number, longest first so that all of the heading is skipped.
const NUMBER_HEADINGS: [&str; 11] = [
    "RETURN MERCHANDISE AUTHORIZATION",
    "RETURN AUTHORIZATION",
    "RETURN NUMBER",
    "RETURN CODE",
    "RETURN ID",
    "RMA NUMBER",
    "RMA CODE",
    "RMA NO",
    "RMA ID",
    "RMA #",
    "RMA",
];
const PRODUCT_HEADINGS: [&str; 7] = [
    "PRODUCT NAME",
    "ITEM NAME",
    "PRODUCT",
    "ITEMS",
    "ITEM",
    "ITEM(S)",
    "RETURNING",
];
/// Words of the page around the product, not of its name.
const PAGE_WORDS: [&str; 60] = [
    "account",
    "amazon",
    "associate",
    "authorization",
    "balance",
    "bring",
    "buy",
    "cancel",
    "carrier",
    "cart",
    "code",
    "conditions",
    "confirmation",
    "confirmed",
    "credit",
    "date",
    "deals",
    "deliver",
    "delivered",
    "drop",
    "email",
    "emailed",
    "gift",
    "help",
    "initiated",
    "instructions",
    "invoice",
    "keep",
    "label",
    "location",
    "locations",
    "manufacturer",
    "needed",
    "order",
    "ordered",
    "orders",
    "please",
    "privacy",
    "qr",
    "quantity",
    "reason",
    "refund",
    "refunded",
    "refunds",
    "return",
    "returned",
    "returns",
    "rma",
    "scan",
    "shipping",
    "shopping",
    "show",
    "sold",
    "sponsored",
    "store",
    "ups",
    "visa",
    "we",
    "you",
    "your",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub number: Option<String>,
    pub product: Option<String>,
}

/// The text of a picture, line by line. `None` when Tesseract is missing or fails.
pub fn picture_lines(image: &RgbImage) -> Option<Vec<String>> {
    let longest = image.width().max(image.height()).max(1);
    // Screenshots have small letters, which read better enlarged; photos are reduced.
    let scale = if longest < 1600 {
        2.
    } else {
        (3200. / longest as f32).min(1.)
    };
    let side = |length: u32| ((length as f32 * scale).round() as u32).max(1);
    let gray = imageops::grayscale(image);
    let gray = imageops::resize(
        &gray,
        side(image.width()),
        side(image.height()),
        imageops::FilterType::Triangle,
    );
    let dir = tempfile::tempdir().ok()?;
    let path = dir.path().join("page.png");
    gray.save(&path).ok()?;
    crate::ship_to::ocr_lines(&path, "3")
}

/// Find the details in the page's lines. `code` is the text of its QR code, which is exact
/// where letters read from a picture may not be.
pub fn find(lines: &[String], code: &str) -> Details {
    let lines: Vec<&str> = lines
        .iter()
        // Icons are read as stray signs in front of the words.
        .map(|line| {
            line.trim()
                .trim_start_matches(|c: char| !c.is_alphanumeric())
        })
        .filter(|line| !line.is_empty())
        .collect();
    let in_code = code
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|word| is_amazon_number(word));
    Details {
        number: in_code.map(str::to_owned).or_else(|| number(&lines)),
        product: product(&lines),
    }
}

/// A page of Amazon's own window: its words are exact, and where they are is known. All of the
/// page is here; places count from the corner of the part in the picture.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct Page {
    width: f32,
    height: f32,
    /// Other pictures on the page can still be the QR code.
    #[serde(default)]
    pub more: bool,
    /// What the script needs to go on to the next one.
    #[serde(default)]
    pub state: serde_json::Value,
    texts: Vec<Block>,
    pictures: Vec<Block>,
    /// Text that is not shown, such as the whole of a name that was shortened.
    others: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
struct Block {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: String,
    /// A product photo, not an icon.
    #[serde(default)]
    product: bool,
}

/// Longer names are shortened; a label has little room, and Amazon's can have 200 letters.
const LONGEST_NAME: usize = 90;

/// Find the details on a page whose QR code has its middle at `at`, in fractions of the page.
pub fn find_on(page: &Page, at: (f32, f32), code: &str) -> Details {
    let lines: Vec<String> = page.texts.iter().map(|block| block.text.clone()).collect();
    let mut details = find(&lines, code);
    if let Some(name) = page.name_near((at.0 * page.width, at.1 * page.height)) {
        details.product = Some(name);
    }
    details.product = details.product.map(|name| shorten(&page.whole_name(name)));
    details
}

impl Page {
    /// The name beside or below the photo closest to the code. The same page also shows
    /// photos of other products, further away.
    fn name_near(&self, (x, y): (f32, f32)) -> Option<String> {
        let mut pictures: Vec<&Block> = self
            .pictures
            .iter()
            .filter(|p| p.w >= 24. && p.h >= 24.)
            // The code itself.
            .filter(|p| !(p.x < x && x < p.x + p.w && p.y < y && y < p.y + p.h))
            .collect();
        let distance = |p: &Block| (p.x + p.w / 2. - x).hypot(p.y + p.h / 2. - y);
        pictures
            .sort_by(|a, b| (b.product.cmp(&a.product)).then(distance(a).total_cmp(&distance(b))));
        pictures
            .into_iter()
            // The item's photo is right by its code. Further away are other products.
            .filter(|p| distance(p) < if p.product { 450. } else { 250. })
            .find_map(|picture| {
                self.name_beside(picture)
                    .or_else(|| is_title(&picture.text).then_some(picture.text.as_str()))
            })
            .map(str::to_owned)
    }

    fn name_beside(&self, picture: &Block) -> Option<&str> {
        let (right, bottom) = (picture.x + picture.w, picture.y + picture.h);
        let beside = |t: &&Block| {
            (-4. ..80.).contains(&(t.x - right)) && t.y < bottom + 8. && t.y + t.h > picture.y - 8.
        };
        let below = |t: &&Block| {
            (-4. ..40.).contains(&(t.y - bottom)) && t.x < right && t.x + t.w > picture.x
        };
        let topmost = |near: &dyn Fn(&&Block) -> bool| {
            self.texts
                .iter()
                .filter(|t| near(t) && is_title(&t.text))
                .min_by(|a, b| a.y.total_cmp(&b.y))
                .map(|t| t.text.as_str())
        };
        topmost(&beside).or_else(|| topmost(&below))
    }

    /// A name that was cut off with dots, as it is elsewhere on the page.
    fn whole_name(&self, name: String) -> String {
        if !is_cut(&name) {
            return name;
        }
        let start = name.trim_end_matches(['.', '…', ' ']);
        let texts = self.texts.iter().chain(&self.pictures).map(|b| &b.text);
        texts
            .chain(&self.others)
            .filter(|text| start.chars().count() >= 8 && text.starts_with(start))
            .max_by_key(|text| (!is_cut(text), text.chars().count()))
            .cloned()
            .unwrap_or(name)
    }
}

/// Whether text next to a product photo can be its name. The place says most of it, so the
/// words are not judged: "Gift Box Store Labels" is a product too.
fn is_title(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    letters >= 4 && (letters >= 25 || !text.contains([':', '$', '€', '£']))
}

fn shorten(name: &str) -> String {
    let name = whole_words(name);
    let Some((end, _)) = name.char_indices().nth(LONGEST_NAME) else {
        return name;
    };
    let start = &name[..end];
    // Names are lists of features: end after one when that keeps enough, else after a word.
    let kept = start
        .rfind([',', '|', '(', ';'])
        .filter(|at| *at >= end / 2)
        .or_else(|| start.rfind(' '))
        .unwrap_or(end);
    start[..kept]
        .trim_end_matches(|c: char| !c.is_alphanumeric() && c != ')')
        .to_owned()
}

/// Amazon's own return numbers look like "DxR4tKq2RRMA".
fn is_amazon_number(word: &str) -> bool {
    (10..=16).contains(&word.len())
        && word.starts_with('D')
        && word.ends_with("RMA")
        && word.chars().all(|c| c.is_ascii_alphanumeric())
}

fn number(lines: &[&str]) -> Option<String> {
    let words = |line: &str| -> Vec<String> {
        line.split_whitespace()
            .map(|word| {
                word.trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .to_owned()
            })
            .filter(|word| !word.is_empty())
            .collect()
    };
    if let Some(found) = lines
        .iter()
        .flat_map(|line| words(line))
        .find(|word| is_amazon_number(word))
    {
        return Some(found);
    }
    let is_number = |word: &str| {
        (6..=30).contains(&word.len())
            && word.chars().filter(char::is_ascii_digit).count() >= 2
            && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    lines.iter().enumerate().find_map(|(index, line)| {
        let rest = after_heading(line, &NUMBER_HEADINGS)?;
        let text = if rest.is_empty() {
            lines.get(index + 1)?
        } else {
            rest
        };
        // The number itself follows the heading; further on is the rest of a sentence.
        words(text).into_iter().take(2).find(|word| is_number(word))
    })
}

fn product(lines: &[&str]) -> Option<String> {
    for (index, line) in lines.iter().enumerate() {
        if let Some(rest) = after_heading(line, &PRODUCT_HEADINGS) {
            let at = if rest.is_empty() { index + 1 } else { index };
            let first = if rest.is_empty() {
                lines.get(at).copied().unwrap_or_default()
            } else {
                rest
            };
            if is_name(first, 1) {
                return Some(whole_words(&with_next_line(first, lines.get(at + 1))));
            }
        }
    }
    // Without a heading, the product is the longest line that is not about the return. Only
    // English pages are known well enough to tell the two apart.
    if !lines
        .iter()
        .any(|line| line.to_lowercase().contains("return"))
    {
        return None;
    }
    (0..lines.len())
        .filter_map(|index| {
            let name = narrow_name(&lines[index..]).or_else(|| {
                is_name(lines[index], 3).then(|| with_next_line(lines[index], lines.get(index + 1)))
            })?;
            Some((index, name))
        })
        .max_by_key(|(index, name)| (name.chars().count(), std::cmp::Reverse(*index)))
        .map(|(_, name)| whole_words(&name))
}

/// A name in a narrow column: two or three short lines, the last one cut off with dots.
fn narrow_name(lines: &[&str]) -> Option<String> {
    let count = lines.iter().take(3).position(|line| is_cut(line))? + 1;
    let lines = &lines[..count];
    (count > 1
        && lines
            .iter()
            .all(|line| line.chars().count() <= 40 && is_name(line, 1)))
    .then(|| lines.join(" "))
}

fn is_cut(line: &str) -> bool {
    line.ends_with("...") || line.ends_with('…')
}

/// A name the page cut off with dots, without the dots and the half word before them.
fn whole_words(name: &str) -> String {
    if !is_cut(name) {
        return name.to_owned();
    }
    let kept = name.rsplit_once(' ').map_or(name, |(kept, _)| kept);
    kept.trim_end_matches(|c: char| !c.is_alphanumeric() && c != ')')
        .to_owned()
}

/// The text after a heading at the start of `line`, which ends there or has a colon or dash.
fn after_heading<'a>(line: &'a str, headings: &[&str]) -> Option<&'a str> {
    headings.iter().find_map(|heading| {
        let start = line.get(..heading.len())?;
        if !start.eq_ignore_ascii_case(heading) {
            return None;
        }
        let rest = line.get(heading.len()..)?;
        let text = rest.trim_start_matches([' ', ':', '#', '-', '.', '(', ')']);
        let sign = rest[..rest.len() - text.len()].contains([':', '#', '-']);
        // "RMA DxR4…" needs no sign, but "Return code at the store" is not a heading.
        (rest.trim().is_empty() || sign || heading.starts_with("RMA")).then_some(text.trim())
    })
}

/// Whether a line can be a product name: words, not page text, a price or an address.
fn is_name(line: &str, least_words: usize) -> bool {
    let words: Vec<String> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let letters = line.chars().filter(|c| c.is_alphabetic()).count();
    let long = words
        .iter()
        .filter(|word| word.chars().count() >= 3)
        .count();
    long >= least_words
        && letters >= 4
        && letters * 2 > line.chars().filter(|c| !c.is_whitespace()).count()
        && !line.contains(['$', '€', '£', '@'])
        && !line.contains("://")
        // A sentence of the instructions.
        && (!line.ends_with('.') || is_cut(line))
        && !words.iter().any(|w| PAGE_WORDS.contains(&w.as_str()))
}

/// Long names continue on a second line, which is cut mid-phrase.
fn with_next_line(line: &str, next: Option<&&str>) -> String {
    let line = line.trim();
    let Some(next) = next.filter(|next| {
        line.chars().count() >= 30
            && is_name(next, 1)
            && !next.contains(':')
            && (line.ends_with([',', '-', '&', '(', '/'])
                || next.chars().count() < line.chars().count())
    }) else {
        return line.to_owned();
    };
    if line.ends_with('-') {
        format!("{line}{next}")
    } else {
        format!("{line} {next}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(page: &str, code: &str) -> (Option<String>, Option<String>) {
        let lines: Vec<String> = page.lines().map(str::to_owned).collect();
        let details = find(&lines, code);
        (details.number, details.product)
    }
    fn some(number: &str, product: &str) -> (Option<String>, Option<String>) {
        (Some(number.into()), Some(product.into()))
    }

    #[test]
    fn the_amazon_window_gives_the_name_next_to_the_code() {
        let whole = "ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step Install | Auto Dust Removal, Full Coverage, Case Friendly, Gift Box";
        // Laid out like Amazon's page: the item twice, instructions with icons, the code, and
        // other products at the side.
        let page: Page = serde_json::from_value(serde_json::json!({
            "width": 1300, "height": 1200,
            "texts": [
                {"x": 390, "y": 400, "w": 640, "h": 20, "text": "ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step Install | Auto Dust Removal, Full Coverag…"},
                {"x": 390, "y": 425, "w": 80, "h": 20, "text": "Quantity: 1"},
                {"x": 390, "y": 768, "w": 170, "h": 20, "text": "No shipping box required"},
                {"x": 882, "y": 755, "w": 140, "h": 60, "text": "ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step…"},
                {"x": 875, "y": 855, "w": 80, "h": 20, "text": "Return code"},
                {"x": 1202, "y": 278, "w": 100, "h": 20, "text": "Some Other Phone 16 for sale"}
            ],
            "pictures": [
                {"x": 295, "y": 384, "w": 80, "h": 75, "text": "", "product": true},
                {"x": 326, "y": 768, "w": 36, "h": 36, "text": ""},
                {"x": 812, "y": 752, "w": 44, "h": 44, "text": "", "product": true},
                {"x": 846, "y": 885, "w": 135, "h": 135, "text": "QR code"},
                {"x": 1096, "y": 276, "w": 80, "h": 100, "text": "Some Other Phone", "product": true}
            ],
            "others": [whole]
        }))
        .unwrap();
        let at = (913. / 1300., 952. / 1200.);
        let short =
            "ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step Install | Auto Dust Removal";
        let details = find_on(&page, at, "x|DxR4tKq2RRMA|1");
        assert_eq!(details.number.as_deref(), Some("DxR4tKq2RRMA"));
        assert_eq!(details.product.as_deref(), Some(short));

        // Without the hidden whole name, the longest one shown is used.
        let mut shown = page.clone();
        shown.others.clear();
        let product = find_on(&shown, at, "").product.unwrap();
        assert_eq!(product, format!("{short}, Full"));

        // Without texts, the photo's own description is.
        shown.texts.clear();
        shown.pictures[2].text = "Gift Label Store Tape".into();
        assert_eq!(
            find_on(&shown, at, "").product.as_deref(),
            Some("Gift Label Store Tape")
        );
        // Another product is never taken for the item.
        shown.pictures.remove(2);
        assert_eq!(find_on(&shown, at, "").product, None);
        assert_eq!(find_on(&Page::default(), at, ""), Details::default());
    }

    #[test]
    fn a_return_page_gives_its_number_and_product() {
        let page = "Your return is confirmed\nWe've also emailed this to you\n\
            Drop off by Jan 24, 2027\nOO} [=] No box or label needed. Bring the item in its original packaging.\n\
            I Return code: DxR4tKq2RRMA.\nRefund of $89.99 to your Visa ending in 1234\n\
            Wireless Noise Cancelling Headphones, Over-\nEar, 40 Hour Battery, Black\n\
            Show this QR code at the UPS Store Quantity: 1\nReason: No longer needed\nConditions of Use Privacy Notice";
        let product = "Wireless Noise Cancelling Headphones, Over-Ear, 40 Hour Battery, Black";
        assert_eq!(found(page, "opaque"), some("DxR4tKq2RRMA", product));
        // The code's own data wins over letters read from the picture.
        assert_eq!(
            found(
                &page.replace("DxR4tKq2RRMA", "DxRatkq2RRMA"),
                "x|DxR4tKq2RRMA|1"
            ),
            some("DxR4tKq2RRMA", product)
        );
    }

    /// The words of Amazon's own page (2026), as Tesseract reads them.
    #[test]
    fn amazons_return_page_gives_the_product_not_its_instructions() {
        let steps = "Whole Foods return instructions\nNo shipping box required\n(SH)\n\
            = Keep the item in its original manufacturer packaging.\n\
            Poyys? Show QR code to the store associate\naa Any store associate can help you to ship your return.\n\
            i~ Bring your return to any Whole Foods location\nSee full instructions\n@\n\
            ACME 2 Pack for Phone\n16 Plus Screen\nProtector, 1-Step...\nReturn code\nDownload";
        let code = "a|b|DxR4tKq2RRMA|c";
        assert_eq!(
            found(steps, code),
            some(
                "DxR4tKq2RRMA",
                "ACME 2 Pack for Phone 16 Plus Screen Protector"
            )
        );
        let page = format!(
            "@ We've credited your refund\nYou're all set Continue shoppin\nAdd to cart B\n\
            Products related to your re\nOther Phone 16\nKKKKI 2,97\n\
            ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step Install | Auto Dust Removal, Full Coverag...\n\
            Quantity: 1\nTotal refund $10.89 v\n{steps}"
        );
        assert_eq!(
            found(&page, code),
            some(
                "DxR4tKq2RRMA",
                "ACME 2 Pack for Phone 16 Plus Screen Protector, 1-Step Install | Auto Dust Removal, Full"
            )
        );
    }

    #[test]
    fn headings_on_their_own_line_and_other_numbers_are_understood() {
        assert_eq!(
            found(
                "Return summary\nRMA number\n1140-55512\nItem\nSteel Water Bottle\nOrder # 114-5551234-7654321",
                ""
            ),
            some("1140-55512", "Steel Water Bottle")
        );
        assert_eq!(found("RMA: 88213377", "").0.as_deref(), Some("88213377"));
    }

    #[test]
    fn uncertain_pages_stay_empty() {
        assert_eq!(found("", "DATA"), (None, None));
        // An order number is not a return number, and page text is not a product.
        assert_eq!(
            found(
                "Your return\nOrder # 114-5551234-7654321\nReturn code at the UPS Store\nRefund of $10.00",
                ""
            ),
            (None, None)
        );
        assert_eq!(
            found(
                "Rücksendung bestätigt\nBringen Sie den Artikel zur Filiale",
                ""
            ),
            (None, None)
        );
    }

    #[test]
    #[ignore = "requires Tesseract with English language data"]
    fn a_picture_of_a_page_is_read() {
        let font = fontdue::Font::from_bytes(
            &include_bytes!("../assets/fonts/DejaVuSans-Bold.ttf")[..],
            fontdue::FontSettings::default(),
        )
        .unwrap();
        let mut image = RgbImage::from_pixel(900, 300, image::Rgb([255; 3]));
        for (y, text) in [
            (40, "Your return is confirmed"),
            (100, "RMA number: 5512-778812"),
            (160, "Stainless Steel Water Bottle with Straw Lid"),
        ] {
            let mut x = 30;
            for c in text.chars() {
                let (metrics, bitmap) = font.rasterize(c, 18.);
                let top = y - metrics.height as i32 - metrics.ymin;
                for (i, value) in bitmap.into_iter().enumerate() {
                    image.put_pixel(
                        x + (i % metrics.width) as u32,
                        (top + (i / metrics.width) as i32) as u32,
                        image::Rgb([255 - value; 3]),
                    );
                }
                x += metrics.advance_width.round() as u32;
            }
        }
        let details = find(&picture_lines(&image).unwrap(), "");
        assert_eq!(details.number.as_deref(), Some("5512-778812"));
        assert_eq!(
            details.product.as_deref(),
            Some("Stainless Steel Water Bottle with Straw Lid")
        );
    }
}
