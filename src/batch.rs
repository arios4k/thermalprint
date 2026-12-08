//! Merge a CSV table into a label design: `${column}` placeholders in text,
//! barcode, and QR content are replaced row by row, and each row is one label.
use crate::design::{Element, LabelDocument};
use anyhow::{Context, Result, bail};

pub const MAX_ROWS: usize = 500;
pub const MAX_COLUMNS: usize = 64;
pub const MAX_BYTES: usize = 2_000_000;
/// Built-in variables that the renderer fills in itself.
const BUILT_IN: [&str; 2] = ["date", "serial"];

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The largest workbook accepted. Workbooks are compressed, so they hold about as many
/// rows as a much smaller text export.
pub const MAX_WORKBOOK_BYTES: usize = 20_000_000;
/// File extensions read as workbooks rather than as text.
pub const WORKBOOK_EXTENSIONS: [&str; 5] = ["xlsx", "xlsm", "xlsb", "xls", "ods"];

/// Whether a file name is an Excel or LibreOffice workbook.
pub fn is_workbook(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        WORKBOOK_EXTENSIONS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// Parse CSV, semicolon-, or tab-separated text. The first row names the columns.
pub fn parse_table(bytes: &[u8]) -> Result<Table> {
    if bytes.len() > MAX_BYTES {
        bail!(
            "{}",
            crate::i18n::trf!(
                "The file is larger than {value} MB",
                value = MAX_BYTES / 1_000_000
            )
        );
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let first_line = bytes.split(|&b| b == b'\n').next().unwrap_or_default();
    let delimiter = b",;\t"
        .iter()
        .copied()
        .max_by_key(|d| first_line.iter().filter(|b| *b == d).count())
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(false)
        .from_reader(bytes);
    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        let record = record.context(crate::i18n::tr(if index == 0 {
            "Could not read the header row"
        } else {
            "Could not read a data row"
        }))?;
        rows.push(record.iter().map(str::to_owned).collect::<Vec<_>>());
        // The header and one row past the limit are enough to report a file that is too long.
        if rows.len() > MAX_ROWS + 2 {
            break;
        }
    }
    table_from_rows(rows)
}

/// The worksheets of an Excel (.xlsx, .xlsm, .xlsb, .xls) or LibreOffice (.ods) workbook,
/// in the workbook's order. Hidden sheets and chart sheets are left out.
pub fn workbook_sheets(bytes: &[u8]) -> Result<Vec<String>> {
    use calamine::{Reader, SheetType, SheetVisible};
    let workbook = open_workbook(bytes)?;
    let sheets: Vec<String> = workbook
        .sheets_metadata()
        .iter()
        .filter(|sheet| sheet.typ == SheetType::WorkSheet && sheet.visible == SheetVisible::Visible)
        .map(|sheet| sheet.name.clone())
        .collect();
    if sheets.is_empty() {
        bail!("{}", crate::i18n::tr("The workbook has no worksheets"));
    }
    Ok(sheets)
}

/// One worksheet of a workbook as a table. The first row names the columns. Numbers are
/// written as the spreadsheet shows them without formatting, so 12345 stays 12345 rather
/// than 12345.0, and dates are written as 2026-12-31.
pub fn parse_workbook(bytes: &[u8], sheet: &str) -> Result<Table> {
    use calamine::Reader;
    let mut workbook = open_workbook(bytes)?;
    let range = workbook.worksheet_range(sheet).map_err(|error| {
        anyhow::anyhow!(
            "{}",
            crate::i18n::trf!(
                "Could not read the sheet {sheet}: {error}",
                sheet = sheet,
                error = error
            )
        )
    })?;
    let rows = range
        .rows()
        .take(MAX_ROWS + 2)
        .map(|row| row.iter().map(cell_text).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    table_from_rows(rows)
}

fn open_workbook(bytes: &[u8]) -> Result<calamine::Sheets<std::io::Cursor<&[u8]>>> {
    if bytes.len() > MAX_WORKBOOK_BYTES {
        bail!(
            "{}",
            crate::i18n::trf!(
                "The file is larger than {value} MB",
                value = MAX_WORKBOOK_BYTES / 1_000_000
            )
        );
    }
    calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes)).map_err(|_| {
        anyhow::anyhow!(
            "{}",
            crate::i18n::tr(
                "This is not an Excel or LibreOffice workbook, or it is damaged or protected with a password"
            )
        )
    })
}

/// A cell as text, the way a label should show it.
fn cell_text(cell: &calamine::Data) -> String {
    use calamine::{Data, DataType};
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(text) => text.clone(),
        Data::Int(number) => number.to_string(),
        Data::Float(number) => number_text(*number),
        Data::Bool(value) => if *value { "TRUE" } else { "FALSE" }.into(),
        Data::DateTimeIso(text) | Data::DurationIso(text) => text.clone(),
        Data::DateTime(value) => match cell.as_datetime() {
            Some(moment) if !value.is_duration() => {
                if moment.time() == chrono::NaiveTime::MIN {
                    moment.format("%Y-%m-%d").to_string()
                } else {
                    moment.format("%Y-%m-%d %H:%M").to_string()
                }
            }
            _ => number_text(value.as_f64()),
        },
    }
}

/// Whole numbers without a decimal point, and other numbers in their shortest exact form.
fn number_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

/// Check rows read from any kind of file and make a table of them. The first row names the
/// columns. Trailing columns with no name and no data, which spreadsheets often keep after
/// formatting, are dropped.
fn table_from_rows(rows: Vec<Vec<String>>) -> Result<Table> {
    let mut rows = rows.into_iter();
    let Some(header_row) = rows.next() else {
        bail!("{}", crate::i18n::tr("Could not read the header row"));
    };
    let mut headers: Vec<String> = header_row.iter().map(|h| h.trim().to_owned()).collect();
    let mut data: Vec<Vec<String>> = Vec::new();
    for row in rows {
        let row: Vec<String> = row.iter().map(|c| c.trim().to_owned()).collect();
        if row.iter().all(String::is_empty) {
            continue;
        }
        data.push(row);
        if data.len() > MAX_ROWS {
            bail!(
                "{}",
                crate::i18n::trf!(
                    "More than {MAX_ROWS} rows. Split the file into smaller batches",
                    MAX_ROWS = MAX_ROWS
                )
            );
        }
    }
    // The widest row decides how many columns there are; a named column needs no data.
    let width = data
        .iter()
        .map(|row| {
            row.iter()
                .rposition(|cell| !cell.is_empty())
                .map_or(0, |last| last + 1)
        })
        .chain(std::iter::once(
            headers
                .iter()
                .rposition(|h| !h.is_empty())
                .map_or(0, |last| last + 1),
        ))
        .max()
        .unwrap_or(0);
    headers.resize(width, String::new());
    if headers.is_empty() || headers.iter().all(String::is_empty) {
        bail!("{}", crate::i18n::tr("The first row must name the columns"));
    }
    if headers.len() > MAX_COLUMNS {
        bail!(
            "{}",
            crate::i18n::trf!("More than {MAX_COLUMNS} columns", MAX_COLUMNS = MAX_COLUMNS)
        );
    }
    if let Some(position) = headers.iter().position(String::is_empty) {
        bail!(
            "{}",
            crate::i18n::trf!("Column {value} has no name", value = position + 1)
        );
    }
    let mut seen = std::collections::HashSet::new();
    for header in &headers {
        if !seen.insert(header.to_lowercase()) {
            bail!(
                "{}",
                crate::i18n::trf!("Two columns are named \"{header}\"", header = header)
            );
        }
    }
    for row in &mut data {
        row.resize(headers.len(), String::new());
    }
    if data.is_empty() {
        bail!(
            "{}",
            crate::i18n::tr("The file has a header but no data rows")
        );
    }
    Ok(Table {
        headers,
        rows: data,
    })
}

fn contents_mut(element: &mut Element) -> Option<&mut String> {
    match element {
        Element::Text { text, .. } => Some(text),
        Element::Barcode { data, .. } | Element::Qr { data } => Some(data),
        _ => None,
    }
}

/// Names used as `${name}` in the design, in order of first use, without built-ins.
pub fn variables(doc: &LabelDocument) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for object in &doc.objects {
        let text = match &object.element {
            Element::Text { text, .. } => text,
            Element::Barcode { data, .. } | Element::Qr { data } => data,
            _ => continue,
        };
        let mut rest = text.as_str();
        while let Some(start) = rest.find("${") {
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else { break };
            let name = after[..end].trim();
            // `${date:%d/%m}` and `${serial:4}` are built-ins with a format after the colon.
            let base = name.split(':').next().unwrap_or_default().to_lowercase();
            if !name.is_empty()
                && !BUILT_IN.contains(&base.as_str())
                && !found.iter().any(|f| f.eq_ignore_ascii_case(name))
            {
                found.push(name.to_owned());
            }
            rest = &after[end + 1..];
        }
    }
    found
}

/// Replace `${column}` (case-insensitive) in one pass, so values are never re-expanded.
fn merge(text: &str, headers: &[String], row: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = after[..end].trim();
        match headers.iter().position(|h| h.eq_ignore_ascii_case(name)) {
            Some(index) => out.push_str(&row[index]),
            None => out.push_str(&rest[start..start + 2 + end + 1]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The design for one row. `${serial}` counts up from the design's serial number.
pub fn apply_row(doc: &LabelDocument, table: &Table, index: usize) -> LabelDocument {
    let mut label = doc.clone();
    label.serial_number = doc.serial_number.saturating_add(index as u64);
    let row = &table.rows[index];
    for object in &mut label.objects {
        if let Some(text) = contents_mut(&mut object.element) {
            *text = merge(text, &table.headers, row);
        }
    }
    label
}

#[derive(Debug, Default, PartialEq)]
pub struct Match {
    /// Placeholders in the design that have no column.
    pub missing: Vec<String>,
    /// Columns the design never uses.
    pub unused: Vec<String>,
    /// Placeholders that will be filled.
    pub used: usize,
}

pub fn compare(doc: &LabelDocument, table: &Table) -> Match {
    let wanted = variables(doc);
    let missing: Vec<String> = wanted
        .iter()
        .filter(|name| !table.headers.iter().any(|h| h.eq_ignore_ascii_case(name)))
        .cloned()
        .collect();
    let unused = table
        .headers
        .iter()
        .filter(|h| !wanted.iter().any(|name| name.eq_ignore_ascii_case(h)))
        .cloned()
        .collect();
    Match {
        used: wanted.len() - missing.len(),
        missing,
        unused,
    }
}

/// Render every row before anything is sent, so one bad row cannot waste a roll of labels.
/// Returns up to five problems, numbered by data row (1 is the first row after the header).
pub fn preflight(doc: &LabelDocument, table: &Table, dpi: u32) -> Result<(), Vec<String>> {
    preflight_with(crate::i18n::tr("Row"), table.rows.len(), dpi, |index| {
        apply_row(doc, table, index)
    })
}

/// The same check for any run of labels, such as a number range.
pub fn preflight_with(
    noun: &str,
    total: usize,
    dpi: u32,
    make: impl Fn(usize) -> LabelDocument,
) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for index in 0..total {
        if let Err(error) = crate::design_render::render_label(&make(index), dpi) {
            problems.push(format!("{noun} {}: {error:#}", index + 1));
            if problems.len() == 5 {
                break;
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// A number range: label `index` of the run gets serial `start + index * step`.
pub const MAX_RANGE: u32 = 10_000;

pub fn apply_range(doc: &LabelDocument, start: u64, step: u64, index: usize) -> LabelDocument {
    let mut label = doc.clone();
    label.serial_number = start.saturating_add(step.saturating_mul(index as u64));
    label
}

/// The first and last serial of a run, for showing what will print.
pub fn range_ends(start: u64, step: u64, count: u32) -> (u64, u64) {
    let last = start.saturating_add(step.saturating_mul(count.saturating_sub(1) as u64));
    (start, last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::BarcodeKind;

    fn design() -> LabelDocument {
        let mut doc = LabelDocument::blank(101.6, 152.4);
        doc.add(
            Element::Text {
                text: "Ship to ${Name}\n${City} ${date}".into(),
                font_pt: 12.,
                bold: false,
                align: crate::design::TextAlign::Left,
            },
            5.,
            5.,
            80.,
            20.,
        );
        doc.add(
            Element::Barcode {
                kind: BarcodeKind::Code128,
                data: "${sku}".into(),
                show_text: true,
            },
            5.,
            40.,
            80.,
            20.,
        );
        doc.add(
            Element::Qr {
                data: "id=${SKU}&n=${serial}".into(),
            },
            5.,
            70.,
            20.,
            20.,
        );
        doc
    }

    #[test]
    fn parses_commas_semicolons_tabs_quotes_and_a_byte_order_mark() {
        let comma = parse_table(b"\xEF\xBB\xBFName,City\n\"Smith, Jo\",Austin\n").unwrap();
        assert_eq!(comma.headers, ["Name", "City"]);
        assert_eq!(comma.rows[0], ["Smith, Jo", "Austin"]);
        assert_eq!(parse_table(b"a;b\n1;2\n").unwrap().rows[0], ["1", "2"]);
        assert_eq!(parse_table(b"a\tb\n1\t2\n").unwrap().rows[0], ["1", "2"]);
        let multiline = parse_table(b"a,b\n\"line1\nline2\",x\n").unwrap();
        assert_eq!(multiline.rows[0][0], "line1\nline2");
    }

    #[test]
    fn pads_short_rows_skips_blank_rows_and_trims() {
        let table = parse_table(b"a,b,c\n 1 ,2\n,,\n3,4,5\n").unwrap();
        assert_eq!(table.rows, [vec!["1", "2", ""], vec!["3", "4", "5"]]);
    }

    #[test]
    fn rejects_unusable_files_with_a_clear_reason() {
        let error = |bytes: &[u8]| parse_table(bytes).unwrap_err().to_string();
        assert!(error(b"a,b\n").contains("no data rows"));
        assert!(error(b"a,a\n1,2\n").contains("Two columns"));
        assert!(error(b"a,,c\n1,2,3\n").contains("no name"));
        assert!(error(&vec![b'x'; MAX_BYTES + 1]).contains("larger"));
        let many = format!("v\n{}", "1\n".repeat(MAX_ROWS + 1));
        assert!(error(many.as_bytes()).contains("More than"));
    }

    #[test]
    fn finds_variables_ignoring_built_ins_and_case() {
        assert_eq!(variables(&design()), ["Name", "City", "sku"]);
    }

    #[test]
    fn merging_is_case_insensitive_one_pass_and_keeps_unknown_placeholders() {
        let table = parse_table(b"Name,City,SKU\nAda,${City},A-1\nBo,Rome,B-2\n").unwrap();
        let first = apply_row(&design(), &table, 0);
        let text = |label: &LabelDocument, i: usize| match &label.objects[i].element {
            Element::Text { text, .. }
            | Element::Barcode { data: text, .. }
            | Element::Qr { data: text } => text.clone(),
            _ => unreachable!(),
        };
        // A value that looks like a placeholder is not expanded again.
        assert_eq!(text(&first, 0), "Ship to Ada\n${City} ${date}");
        assert_eq!(text(&first, 1), "A-1");
        assert_eq!(text(&first, 2), "id=A-1&n=${serial}");
        let second = apply_row(&design(), &table, 1);
        assert_eq!(second.serial_number, design().serial_number + 1);
        assert_eq!(text(&second, 0), "Ship to Bo\nRome ${date}");
    }

    #[test]
    fn formatted_date_and_serial_are_built_ins_not_columns() {
        let mut doc = LabelDocument::blank(50., 30.);
        doc.add(
            Element::Text {
                text: "${date:%d/%m/%Y} #${serial:4} ${Name}".into(),
                font_pt: 10.,
                bold: false,
                align: crate::design::TextAlign::Left,
            },
            1.,
            1.,
            40.,
            8.,
        );
        assert_eq!(variables(&doc), ["Name"]);
        let table = parse_table(b"Name\nAda\n").unwrap();
        assert!(compare(&doc, &table).missing.is_empty());
    }

    #[test]
    fn compare_reports_missing_and_unused_columns() {
        let table = parse_table(b"Name,sku,Notes\nAda,A-1,x\n").unwrap();
        let result = compare(&design(), &table);
        assert_eq!(result.missing, ["City"]);
        assert_eq!(result.unused, ["Notes"]);
        assert_eq!(result.used, 2);
    }

    #[test]
    fn preflight_names_the_bad_rows_before_anything_prints() {
        let table =
            parse_table("Name,City,sku\nAda,Rome,A-1\nBo,Rome,\u{1F600}\nCy,Rome,C-3\n".as_bytes())
                .unwrap();
        let problems = preflight(&design(), &table, 203).unwrap_err();
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("Row 2:"), "{problems:?}");
        let good = parse_table(b"Name,City,sku\nAda,Rome,A-1\n").unwrap();
        assert!(preflight(&design(), &good, 203).is_ok());
    }

    #[test]
    fn number_ranges_count_by_the_step_and_never_overflow() {
        let mut doc = LabelDocument::blank(50., 30.);
        doc.add(
            Element::Text {
                text: "No. ${serial:4}".into(),
                font_pt: 12.,
                bold: false,
                align: crate::design::TextAlign::Left,
            },
            2.,
            2.,
            40.,
            10.,
        );
        assert_eq!(apply_range(&doc, 7, 1, 0).serial_number, 7);
        assert_eq!(apply_range(&doc, 7, 5, 3).serial_number, 22);
        assert_eq!(range_ends(100, 10, 4), (100, 130));
        assert_eq!(range_ends(5, 3, 1), (5, 5));
        assert_eq!(
            apply_range(&doc, u64::MAX - 1, 10, 5).serial_number,
            u64::MAX
        );
        assert!(preflight_with("Label", 3, 203, |i| apply_range(&doc, 7, 1, i)).is_ok());
        let mut bad = doc.clone();
        bad.add(
            Element::Barcode {
                kind: BarcodeKind::Ean13,
                data: "abc".into(),
                show_text: true,
            },
            2.,
            14.,
            40.,
            10.,
        );
        let problems = preflight_with("Label", 2, 203, |i| apply_range(&bad, 1, 1, i)).unwrap_err();
        assert_eq!(problems.len(), 2);
        assert!(problems[0].starts_with("Label 1:"));
    }

    #[test]
    fn workbooks_list_visible_sheets_and_read_cells_as_labels_show_them() {
        let xlsx = include_bytes!("../tests/fixtures/orders.xlsx");
        assert_eq!(workbook_sheets(xlsx).unwrap(), ["Orders", "Returns"]);
        let table = parse_workbook(xlsx, "Orders").unwrap();
        assert_eq!(table.headers, ["Name", "Zip", "Price", "Shipped"]);
        assert_eq!(
            table.rows,
            [
                ["Ada Lovelace", "2345", "12.5", "2025-12-31"],
                ["Bo Diddley", "07001", "3", "2026-01-01"],
                ["Cy Twombly", "90210", "0.1", ""],
            ]
        );
        let returns = parse_workbook(xlsx, "Returns").unwrap();
        assert_eq!(returns.rows, [["A-1", "2"]]);
        let ods = include_bytes!("../tests/fixtures/labels.ods");
        assert_eq!(workbook_sheets(ods).unwrap(), ["Labels"]);
        let table = parse_workbook(ods, "Labels").unwrap();
        assert_eq!(table.headers, ["Name", "Code"]);
        assert_eq!(table.rows, [["Ada", "1001"], ["Bo", "1002"]]);
    }

    #[test]
    fn workbook_files_are_told_apart_and_bad_ones_explained() {
        assert!(is_workbook("Orders.XLSX"));
        assert!(is_workbook("list.ods"));
        assert!(!is_workbook("list.csv"));
        assert!(!is_workbook("xlsx"));
        assert!(workbook_sheets(b"Name\nAda\n").is_err());
        assert!(
            parse_workbook(include_bytes!("../tests/fixtures/orders.xlsx"), "Missing").is_err()
        );
    }

    #[test]
    fn empty_trailing_columns_are_dropped_but_unnamed_data_is_not() {
        let table = parse_table(b"Name,,\nAda,,\n").unwrap();
        assert_eq!(table.headers, ["Name"]);
        assert_eq!(table.rows, [["Ada"]]);
        assert!(parse_table(b"Name,\nAda,extra\n").is_err());
    }
}
