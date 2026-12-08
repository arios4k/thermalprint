//! Ready-made label stock, found by the product number printed on the box: DYMO LabelWriter
//! and Brother DK rolls, Avery sheets, and common direct thermal sizes. Choosing one sets the
//! label size, its shape, and for sheets the layout of the labels on the page.

/// What the stock is used for, shown beside the product number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Address,
    LargeAddress,
    ReturnAddress,
    Shipping,
    MultiPurpose,
    FileFolder,
    NameBadge,
    Square,
    Round,
    Continuous,
    Barcode,
    FullSheet,
}

impl Use {
    /// The English name, which the interface translates.
    pub fn name(self) -> &'static str {
        match self {
            Use::Address => "Address",
            Use::LargeAddress => "Large address",
            Use::ReturnAddress => "Return address",
            Use::Shipping => "Shipping",
            Use::MultiPurpose => "Multi-purpose",
            Use::FileFolder => "File folder",
            Use::NameBadge => "Name badge",
            Use::Square => "Square",
            Use::Round => "Round",
            Use::Continuous => "Continuous roll",
            Use::Barcode => "Barcode and product",
            Use::FullSheet => "Full sheet",
        }
    }
}

/// How the labels come: one after another on a roll, or several on a sheet of paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// Die-cut labels on a roll. Width is across the print head, length is along the feed.
    Roll,
    /// A continuous roll: a fixed width and as long as the label needs.
    Continuous,
    /// Round die-cut labels; the width is the diameter.
    Round,
    /// A sheet of labels for office printers. The grid is centered on the page.
    Sheet {
        page: crate::sheet::Page,
        columns: u32,
        rows: u32,
        /// Space between neighbouring columns and rows, in millimeters.
        column_gap_mm: f32,
        row_gap_mm: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stock {
    pub brand: &'static str,
    /// The product number on the box, with any alternative numbers for the same stock.
    pub product: &'static str,
    pub used_for: Use,
    /// Across the print head (rolls) or across the label as it sits on the sheet.
    pub width_mm: f32,
    /// Along the feed (rolls) or down the sheet. Continuous rolls use a starting length.
    pub length_mm: f32,
    pub form: Form,
}

const IN: f32 = 25.4;

const fn roll(brand: &'static str, product: &'static str, used_for: Use, w: f32, l: f32) -> Stock {
    Stock {
        brand,
        product,
        used_for,
        width_mm: w,
        length_mm: l,
        form: Form::Roll,
    }
}

const fn continuous(brand: &'static str, product: &'static str, w: f32) -> Stock {
    Stock {
        brand,
        product,
        used_for: Use::Continuous,
        width_mm: w,
        length_mm: 100.,
        form: Form::Continuous,
    }
}

const fn round(brand: &'static str, product: &'static str, diameter: f32) -> Stock {
    Stock {
        brand,
        product,
        used_for: Use::Round,
        width_mm: diameter,
        length_mm: diameter,
        form: Form::Round,
    }
}

#[allow(clippy::too_many_arguments)]
const fn sheet(
    brand: &'static str,
    product: &'static str,
    used_for: Use,
    page: crate::sheet::Page,
    w: f32,
    l: f32,
    columns: u32,
    rows: u32,
    column_gap_mm: f32,
    row_gap_mm: f32,
) -> Stock {
    Stock {
        brand,
        product,
        used_for,
        width_mm: w,
        length_mm: l,
        form: Form::Sheet {
            page,
            columns,
            rows,
            column_gap_mm,
            row_gap_mm,
        },
    }
}

use crate::sheet::Page;

/// Every stock the library knows, grouped by brand. Sizes are the manufacturers' published
/// label sizes; sheet layouts are centered, as these sheets are.
pub const STOCK: &[Stock] = &[
    // DYMO LabelWriter rolls (US numbers, with the European S0 numbers where they differ).
    roll("DYMO", "30252 · 99010 · S0722370", Use::Address, 28., 89.),
    roll(
        "DYMO",
        "30321 · 99012 · S0722400",
        Use::LargeAddress,
        36.,
        89.,
    ),
    roll("DYMO", "30320", Use::Address, 28., 89.),
    roll(
        "DYMO",
        "30330 · 11355 · S0722550",
        Use::ReturnAddress,
        19.,
        51.,
    ),
    roll("DYMO", "30256", Use::Shipping, 59., 102.),
    roll("DYMO", "30323 · 99014 · S0722430", Use::Shipping, 54., 101.),
    roll(
        "DYMO",
        "1744907 · S0904980",
        Use::Shipping,
        4. * IN,
        6. * IN,
    ),
    roll(
        "DYMO",
        "30334 · 11354 · S0722540",
        Use::MultiPurpose,
        32.,
        57.,
    ),
    roll("DYMO", "30336", Use::MultiPurpose, 25., 54.),
    roll("DYMO", "30332", Use::Square, 25., 25.),
    roll("DYMO", "30327", Use::FileFolder, 14., 87.),
    roll("DYMO", "30364", Use::NameBadge, 59., 102.),
    roll("DYMO", "30347", Use::MultiPurpose, 25., 38.),
    // Brother DK rolls for QL printers.
    roll("Brother", "DK-1201", Use::Address, 29., 90.),
    roll("Brother", "DK-1208", Use::LargeAddress, 38., 90.),
    roll("Brother", "DK-1209", Use::Address, 29., 62.),
    roll("Brother", "DK-1202", Use::Shipping, 62., 100.),
    roll("Brother", "DK-1241", Use::Shipping, 102., 152.),
    roll("Brother", "DK-1247", Use::Shipping, 103., 164.),
    roll("Brother", "DK-1240", Use::MultiPurpose, 102., 51.),
    roll("Brother", "DK-1204", Use::MultiPurpose, 17., 54.),
    roll("Brother", "DK-1203", Use::FileFolder, 17., 87.),
    roll("Brother", "DK-1221", Use::Square, 23., 23.),
    round("Brother", "DK-1218", 24.),
    round("Brother", "DK-1219", 12.),
    continuous("Brother", "DK-2205 · DK-2251 · DK-2212", 62.),
    continuous("Brother", "DK-2210", 29.),
    continuous("Brother", "DK-2225", 38.),
    continuous("Brother", "DK-2243", 102.),
    continuous("Brother", "DK-2214", 12.),
    // Direct thermal rolls sold by many makers for Zebra, Rollo, MUNBYN, and similar printers.
    roll(
        "Direct thermal",
        "4 × 6 in",
        Use::Shipping,
        4. * IN,
        6. * IN,
    ),
    roll(
        "Direct thermal",
        "4 × 4 in",
        Use::Shipping,
        4. * IN,
        4. * IN,
    ),
    roll(
        "Direct thermal",
        "4 × 3 in",
        Use::Shipping,
        4. * IN,
        3. * IN,
    ),
    roll(
        "Direct thermal",
        "4 × 2 in",
        Use::MultiPurpose,
        4. * IN,
        2. * IN,
    ),
    roll(
        "Direct thermal",
        "3 × 2 in",
        Use::MultiPurpose,
        3. * IN,
        2. * IN,
    ),
    roll(
        "Direct thermal",
        "2.25 × 1.25 in",
        Use::Barcode,
        2.25 * IN,
        1.25 * IN,
    ),
    roll("Direct thermal", "2 × 1 in", Use::Barcode, 2. * IN, 1. * IN),
    roll(
        "Direct thermal",
        "1.5 × 1 in",
        Use::Barcode,
        1.5 * IN,
        1. * IN,
    ),
    roll(
        "Direct thermal",
        "1.25 × 1 in",
        Use::Barcode,
        1.25 * IN,
        1. * IN,
    ),
    round("Direct thermal", "2 in circle", 2. * IN),
    round("Direct thermal", "1.5 in circle", 1.5 * IN),
    round("Direct thermal", "1 in circle", IN),
    // Avery sheets for US Letter, with the inkjet numbers that share a layout.
    sheet(
        "Avery",
        "5160 · 8160 · 18160",
        Use::Address,
        Page::LETTER,
        2.625 * IN,
        IN,
        3,
        10,
        0.125 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5161 · 8161",
        Use::Address,
        Page::LETTER,
        4. * IN,
        IN,
        2,
        10,
        0.1875 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5162 · 8162",
        Use::Address,
        Page::LETTER,
        4. * IN,
        4. / 3. * IN,
        2,
        7,
        0.1875 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5163 · 8163 · 18163",
        Use::Shipping,
        Page::LETTER,
        4. * IN,
        2. * IN,
        2,
        5,
        0.1875 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5164 · 8164",
        Use::Shipping,
        Page::LETTER,
        4. * IN,
        10. / 3. * IN,
        2,
        3,
        0.1875 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5167 · 8167",
        Use::ReturnAddress,
        Page::LETTER,
        1.75 * IN,
        0.5 * IN,
        4,
        20,
        0.3 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5168 · 8168",
        Use::Shipping,
        Page::LETTER,
        3.5 * IN,
        5. * IN,
        2,
        2,
        0.5 * IN,
        0.,
    ),
    sheet(
        "Avery",
        "5126 · 8126",
        Use::Shipping,
        Page::LETTER,
        8.5 * IN,
        5.5 * IN,
        1,
        2,
        0.,
        0.,
    ),
    sheet(
        "Avery",
        "5165 · 8165",
        Use::FullSheet,
        Page::LETTER,
        8.5 * IN,
        11. * IN,
        1,
        1,
        0.,
        0.,
    ),
    // Avery sheets for A4 (L numbers for laser, J numbers for inkjet).
    sheet(
        "Avery",
        "L7160 · J8160",
        Use::Address,
        Page::A4,
        63.5,
        38.1,
        3,
        7,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7159 · J8159",
        Use::Address,
        Page::A4,
        63.5,
        33.9,
        3,
        8,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7163 · J8163",
        Use::Address,
        Page::A4,
        99.1,
        38.1,
        2,
        7,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7173 · J8173",
        Use::Shipping,
        Page::A4,
        99.1,
        57.,
        2,
        5,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7165 · J8165",
        Use::Shipping,
        Page::A4,
        99.1,
        67.7,
        2,
        4,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7169 · J8169",
        Use::Shipping,
        Page::A4,
        99.1,
        139.,
        2,
        2,
        2.5,
        0.,
    ),
    sheet(
        "Avery",
        "L7651 · J8651",
        Use::Barcode,
        Page::A4,
        38.1,
        21.2,
        5,
        13,
        2.5,
        0.,
    ),
];

impl Stock {
    /// The name a list shows: brand and product number.
    pub fn title(&self) -> String {
        format!("{} {}", self.brand, self.product)
    }

    /// The size as the box gives it, in millimeters and, for US stock, inches too.
    pub fn size_text(&self) -> String {
        let mm = |v: f32| {
            if (v - v.round()).abs() < 0.05 {
                format!("{v:.0}")
            } else {
                format!("{v:.1}")
            }
        };
        match self.form {
            Form::Round => format!("⌀ {} mm", mm(self.width_mm)),
            Form::Continuous => format!("{} mm", mm(self.width_mm)),
            Form::Roll | Form::Sheet { .. } => {
                format!("{} × {} mm", mm(self.width_mm), mm(self.length_mm))
            }
        }
    }

    /// How well `query` names this stock: `Some(0)` when the whole query appears in one
    /// field, `Some(1)` when each word appears somewhere, `None` otherwise. Case, spaces,
    /// dashes, and × or x between sizes are ignored, so "dk1201" finds DK-1201 and
    /// "4 x 6" finds 4 × 6 in.
    pub fn rank(&self, query: &str, translated_use: &str) -> Option<u8> {
        let squash = |text: &str| {
            text.chars()
                .filter(|c| !c.is_whitespace() && *c != '-' && *c != '·')
                .flat_map(char::to_lowercase)
                .map(|c| if c == '×' { 'x' } else { c })
                .collect::<String>()
        };
        let haystack = [
            squash(self.brand),
            squash(self.product),
            squash(self.used_for.name()),
            squash(translated_use),
            squash(&self.size_text()),
            squash(&format!("{} {}", self.brand, self.product)),
        ];
        let whole = squash(query);
        if whole.is_empty() || haystack.iter().any(|field| field.contains(&whole)) {
            return Some(0);
        }
        query
            .split_whitespace()
            .map(squash)
            .filter(|word| !word.is_empty())
            .all(|word| haystack.iter().any(|field| field.contains(&word)))
            .then_some(1)
    }

    /// The label as the designer lays it out: the size of the canvas, and whether it prints
    /// rotated 90°. Narrow address and file labels on a roll are designed on their side, so
    /// their text reads along the label, and turned when they print.
    pub fn layout(&self) -> StockLayout {
        let rotate = matches!(self.form, Form::Roll)
            && self.length_mm > self.width_mm * 1.2
            && self.width_mm <= 62.;
        StockLayout {
            paper_mm: (self.width_mm, self.length_mm),
            rotated_printing: rotate,
            round: matches!(self.form, Form::Round),
            auto_length: matches!(self.form, Form::Continuous),
        }
    }

    /// For sheets: the page layout for Print on a sheet.
    pub fn sheet_spec(&self) -> Option<crate::sheet::SheetSpec> {
        let Form::Sheet {
            page,
            columns,
            rows,
            column_gap_mm,
            row_gap_mm,
        } = self.form
        else {
            return None;
        };
        let used_w = columns as f32 * self.width_mm + (columns - 1) as f32 * column_gap_mm;
        let used_h = rows as f32 * self.length_mm + (rows - 1) as f32 * row_gap_mm;
        let margin = ((page.width_mm - used_w).min(page.height_mm - used_h) / 2.).max(0.);
        Some(crate::sheet::SheetSpec {
            page,
            columns,
            rows,
            // A hair less than the real margin, so rounding never makes the grid not fit.
            margin_mm: (margin - 0.05).max(0.),
            gap_mm: column_gap_mm,
            row_gap_mm,
        })
    }
}

/// What choosing a stock does to the design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StockLayout {
    /// Width across the print head and length along the feed, in millimeters.
    pub paper_mm: (f32, f32),
    pub rotated_printing: bool,
    pub round: bool,
    pub auto_length: bool,
}

/// The stock that matches `query`, best matches first and otherwise in library order. An
/// empty query lists everything.
pub fn search(query: &str, translate: impl Fn(&str) -> &str) -> Vec<&'static Stock> {
    let mut found: Vec<(u8, &'static Stock)> = STOCK
        .iter()
        .filter_map(|stock| {
            stock
                .rank(query, translate(stock.used_for.name()))
                .map(|rank| (rank, stock))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, stock)| stock).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_numbers_are_found_however_they_are_typed() {
        let find = |q: &str| {
            search(q, |t| t)
                .into_iter()
                .map(|s| s.product)
                .collect::<Vec<_>>()
        };
        assert_eq!(find("30252"), ["30252 · 99010 · S0722370"]);
        assert_eq!(find("dk1201"), ["DK-1201"]);
        assert_eq!(find("DK 1201"), ["DK-1201"]);
        assert_eq!(find("avery 5163"), ["5163 · 8163 · 18163"]);
        assert_eq!(find("l7160"), ["L7160 · J8160"]);
        assert!(find("brother shipping").contains(&"DK-1241"));
        assert_eq!(find("").len(), STOCK.len());
        assert!(find("no such stock").is_empty());
        // A translated use is searchable too.
        let spanish = search("envío", |t| if t == "Shipping" { "Envío" } else { t }).len();
        assert!(spanish > 5);
    }

    #[test]
    fn every_stock_has_a_sane_size_and_each_number_is_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for stock in STOCK {
            assert!(
                stock.width_mm >= 10. && stock.width_mm <= 216.,
                "{}",
                stock.title()
            );
            assert!(
                stock.length_mm >= 10. && stock.length_mm <= 280.,
                "{}",
                stock.title()
            );
            for number in stock.product.split(" · ") {
                assert!(
                    seen.insert((stock.brand, number)),
                    "{} {number} twice",
                    stock.brand
                );
            }
        }
    }

    #[test]
    fn every_sheet_layout_fits_its_page_and_is_centered() {
        for stock in STOCK {
            let Some(spec) = stock.sheet_spec() else {
                continue;
            };
            let cells = spec
                .positions(stock.width_mm, stock.length_mm)
                .unwrap_or_else(|e| panic!("{}: {e:#}", stock.title()));
            assert_eq!(cells.len(), spec.cells(), "{}", stock.title());
            let (x0, y0) = cells[0];
            let (xn, yn) = cells[cells.len() - 1];
            let right = spec.page.width_mm - (xn + stock.width_mm);
            let bottom = spec.page.height_mm - (yn + stock.length_mm);
            assert!(
                (x0 - right).abs() < 0.1 && (y0 - bottom).abs() < 0.1,
                "{}",
                stock.title()
            );
        }
    }

    #[test]
    fn avery_5160_matches_the_published_margins() {
        let stock = search("5160", |t| t)[0];
        let spec = stock.sheet_spec().unwrap();
        assert_eq!((spec.columns, spec.rows), (3, 10));
        let cells = spec.positions(stock.width_mm, stock.length_mm).unwrap();
        // 3/16 in side margins and 1/2 in top margin.
        assert!((cells[0].0 - 0.1875 * IN).abs() < 0.05);
        assert!((cells[0].1 - 0.5 * IN).abs() < 0.05);
        assert!((cells[1].0 - cells[0].0 - (2.625 + 0.125) * IN).abs() < 0.05);
    }

    #[test]
    fn narrow_rolls_are_designed_on_their_side_and_wide_ones_upright() {
        let layout = |q: &str| search(q, |t| t)[0].layout();
        let address = layout("30252");
        assert!(address.rotated_printing);
        assert_eq!(address.paper_mm, (28., 89.));
        assert!(!layout("dk1241").rotated_printing);
        assert!(!layout("4 × 6").rotated_printing);
        assert_eq!(search("4 x 6", |t| t)[0].product, "4 × 6 in");
        assert!(layout("dk1218").round);
        let roll = layout("dk2205");
        assert!(roll.auto_length && !roll.rotated_printing);
    }
}
